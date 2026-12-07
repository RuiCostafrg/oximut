//! Keeping freed heap memory out of the resident size on macOS.
//!
//! libmalloc keeps the pages of freed blocks mapped and resident for reuse. Marking them
//! reusable (`malloc_zone_pressure_relief`) takes them out of the footprint but not out of the
//! resident size, which is what the memory goal sums over the process tree. The CLI's two
//! processes build plans and lane batches of tens of MiB and then wait for the workers: on a
//! 3-CPU runner they held 40 to 100 MiB resident each with under 20 MiB in use. So on macOS
//! every large block aligned to at most 4 KiB (every block the CLI allocates in practice) gets
//! its own mapping, and freeing it unmaps it; [`release_freed`] covers what stays in libmalloc's
//! zones for the smaller and the over-aligned ones. glibc is left alone.

/// Asks libmalloc to give free memory back. Cheap enough to call between batches, not per mutant.
#[cfg(target_os = "macos")]
pub fn release_freed() {
    unsafe extern "C" {
        fn malloc_zone_pressure_relief(zone: *mut libc::c_void, goal: usize) -> usize;
    }
    // SAFETY: a null zone means every zone and a zero goal as much as possible; it frees only
    // blocks the allocator already holds as free.
    unsafe {
        malloc_zone_pressure_relief(std::ptr::null_mut(), 0);
    }
}

#[cfg(not(target_os = "macos"))]
pub fn release_freed() {}

#[cfg(any(target_os = "macos", test))]
mod mapped {
    use std::alloc::{GlobalAlloc, Layout, System};
    use std::ptr;

    /// Blocks from this size get their own mapping: libmalloc's zones for smaller ones hold
    /// only a few MiB here.
    pub const MAPPED_FROM: usize = 32 * 1024;

    pub struct MapLarge;

    /// Whether a block of this layout has its own mapping. `dealloc` and `realloc` get the
    /// layout the block was allocated with, so they decide as `alloc` did. A mapping is
    /// aligned to the page, which is at least 4 KiB.
    fn is_mapped(size: usize, align: usize) -> bool {
        size >= MAPPED_FROM && align <= 4096
    }

    fn pages(size: usize) -> usize {
        // SAFETY: sysconf only reads a system value.
        let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) } as usize;
        size.div_ceil(page) * page
    }

    fn map(size: usize) -> *mut u8 {
        // SAFETY: a new anonymous private mapping at an address the kernel chooses.
        let block = unsafe {
            libc::mmap(
                ptr::null_mut(),
                size,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_PRIVATE | libc::MAP_ANON,
                -1,
                0,
            )
        };
        if block == libc::MAP_FAILED {
            ptr::null_mut()
        } else {
            block.cast()
        }
    }

    // SAFETY: every block comes from `System` or from `map`, by its layout, and goes back to
    // the same one. Mappings are page aligned and hold at least the requested size.
    unsafe impl GlobalAlloc for MapLarge {
        unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
            if is_mapped(layout.size(), layout.align()) {
                map(layout.size())
            } else {
                // SAFETY: the caller's contract is `System`'s.
                unsafe { System.alloc(layout) }
            }
        }

        unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
            if is_mapped(layout.size(), layout.align()) {
                map(layout.size()) // a new mapping reads as zeros
            } else {
                // SAFETY: the caller's contract is `System`'s.
                unsafe { System.alloc_zeroed(layout) }
            }
        }

        unsafe fn dealloc(&self, block: *mut u8, layout: Layout) {
            if is_mapped(layout.size(), layout.align()) {
                // SAFETY: `map` returned this block for this size.
                unsafe { libc::munmap(block.cast(), layout.size()) };
            } else {
                // SAFETY: `System` returned this block for this layout.
                unsafe { System.dealloc(block, layout) }
            }
        }

        unsafe fn realloc(&self, block: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
            let was = is_mapped(layout.size(), layout.align());
            let now = is_mapped(new_size, layout.align());
            if !was && !now {
                // SAFETY: `System` returned this block for this layout.
                return unsafe { System.realloc(block, layout, new_size) };
            }
            if was && now && pages(new_size) <= pages(layout.size()) {
                if pages(new_size) < pages(layout.size()) {
                    // SAFETY: whole pages at the end of this block's mapping, past `new_size`.
                    unsafe {
                        libc::munmap(
                            block.add(pages(new_size)).cast(),
                            pages(layout.size()) - pages(new_size),
                        )
                    };
                }
                return block;
            }
            // SAFETY: the caller guarantees `new_size` is valid for this alignment.
            let new_layout = unsafe { Layout::from_size_align_unchecked(new_size, layout.align()) };
            // SAFETY: `new_size` is not zero.
            let new = unsafe { self.alloc(new_layout) };
            if !new.is_null() {
                // SAFETY: two distinct blocks, each at least this long.
                unsafe { ptr::copy_nonoverlapping(block, new, layout.size().min(new_size)) };
                // SAFETY: the old block, with the layout it was allocated with.
                unsafe { self.dealloc(block, layout) };
            }
            new
        }
    }
}

#[cfg(target_os = "macos")]
#[global_allocator]
static ALLOCATOR: mapped::MapLarge = mapped::MapLarge;

#[cfg(test)]
mod tests {
    use super::mapped::{MAPPED_FROM, MapLarge};
    use std::alloc::{GlobalAlloc, Layout};

    fn filled(block: *mut u8, from: usize, to: usize) {
        for index in from..to {
            // SAFETY: the caller's block holds at least `to` bytes.
            unsafe { block.add(index).write((index % 251) as u8) };
        }
    }

    fn holds(block: *mut u8, length: usize) -> bool {
        // SAFETY: the caller's block holds at least `length` initialized bytes.
        (0..length).all(|index| unsafe { block.add(index).read() } == (index % 251) as u8)
    }

    #[test]
    fn keeps_the_contents_across_every_kind_of_reallocation() {
        // Small to large, grow, grow within a page, shrink by pages, back to small, small.
        let sizes = [
            100,
            MAPPED_FROM,
            MAPPED_FROM * 9,
            MAPPED_FROM * 9 + 1,
            MAPPED_FROM * 2 + 7,
            200,
            300,
        ];
        let allocator = MapLarge;
        let mut layout = Layout::from_size_align(sizes[0], 8).unwrap();
        // SAFETY: every call below passes the layout the block currently has.
        unsafe {
            let mut block = allocator.alloc(layout);
            assert!(!block.is_null());
            filled(block, 0, layout.size());
            for size in &sizes[1..] {
                block = allocator.realloc(block, layout, *size);
                assert!(!block.is_null());
                assert!(holds(block, layout.size().min(*size)), "{size}");
                filled(block, layout.size().min(*size), *size);
                layout = Layout::from_size_align(*size, 8).unwrap();
            }
            allocator.dealloc(block, layout);
        }
    }

    #[test]
    fn zeroed_blocks_are_zero_and_wide_alignments_hold() {
        let allocator = MapLarge;
        for (size, align) in [(MAPPED_FROM * 3, 64), (MAPPED_FROM * 3, 1 << 16), (64, 16)] {
            let layout = Layout::from_size_align(size, align).unwrap();
            // SAFETY: a nonzero size, and the same layout to free.
            unsafe {
                let block = allocator.alloc_zeroed(layout);
                assert_eq!(block as usize % align, 0);
                assert!((0..size).all(|index| block.add(index).read() == 0));
                allocator.dealloc(block, layout);
            }
        }
    }
}
