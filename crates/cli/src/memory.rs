//! Returning freed heap memory to the system.
//!
//! macOS keeps large freed blocks resident (libmalloc marks them reusable), so they stay in the
//! process's resident size until the machine runs short. The CLI's two processes build lane batches
//! and plans of tens of MiB and then wait for the workers: on a 3-CPU runner the CLI held 90 to
//! 150 MiB resident with under 20 MiB in use. glibc is left alone.

/// Asks the allocator to give free memory back. Cheap enough to call between batches, not per mutant.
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
