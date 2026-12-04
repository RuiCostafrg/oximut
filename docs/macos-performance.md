# macOS performance: where time and memory go

Measured on hosted `macos-15` arm64 runners (Apple M1 virtual, 3 CPUs, 7 GiB, 16 KiB pages) against
`ubuntu-24.04-arm`, with Node 26.3.1. This records what made Oximut slower and heavier on macOS than
on Linux, what changed, and what was tried and dropped.

## Wall time

### `fork()` was 5 to 9 ms instead of 0.8 ms

Every mutant lane is forked from the zygote or a precollected template. In the traced timeline the
`fork()` call itself took 5.1 to 8.7 ms on macOS (0.8 ms on Linux arm64), and the time from fork
request to the test run was 9 to 17 ms (3 ms on Linux).

The cause is V8's JIT code range. On Apple Silicon it is a 256 MiB `MAP_JIT` region, with under 1 MiB
of it in use, and XNU does not copy-on-write `MAP_JIT` memory: `fork()` walks the whole region.

| measurement on `macos-15` | `fork()` |
|---|---|
| C process, no JIT region | 0.05 ms |
| C process, untouched `MAP_JIT` region of 16 / 64 / 256 MiB | 0.7 / 2.5 / 4.5 ms |
| C process, 32 MiB dirty plain memory / 32 MiB dirty `MAP_JIT` | 0.7 / 5.0 ms |
| Node `--single-threaded` | 4 to 5 ms |
| Node `--jitless` (no code range) | 0.2 ms |
| Node with the range left out and rebuilt | 0.35 ms (`fork()` alone) |

Node offers no flag to shrink the range, and `--jitless` would slow the tests and remove WebAssembly.
So the zygote addon leaves the range out of the child (`minherit(VM_INHERIT_NONE)`), and the child
maps a new `MAP_JIT` region at the same address and copies in the pages that hold code, which the
parent saved first ([zygote.md](zygote.md#macos)). In real runs that was 20 to 46 pages (320 to
740 KiB) per fork, with no fallback in 681 forks on ufo. Per mutant, in the same traced runs:

| ms, median | `fork()` call (parent) | fork request to run | worker exit |
|---|---|---|---|
| before (ufo / pathe / tslog) | 5.1 / 8.7 / 6.9 | 8.6 / 16.9 / 13.0 | 6.7 / 11.1 / 9.2 |
| after (ufo / pathe / tslog) | 2.2 / 3.0 / 2.8 | 6.2 / 7.8 / 8.3 | 4.4 / 5.5 / 5.8 |

The `fork()` call now includes finding and saving the pages in use (about 1 ms): `mincore` costs time
in proportion to its span, so the addon asks the kernel for the region's page count and looks only
at chunks until it has found them all.

### Already fixed by [#142](https://github.com/RuiCostafrg/oximut/pull/142)

A synchronous `ps` per CPU-time reading on the controller's event loop, and rolling lanes collapsing
to one lane when memory admission counted the running controller twice.

### What is left

The macOS runner is also noisy: involuntary context switches are 20 to 40 times those of the Linux
arm64 runner, and the same binary on the same runner varies by 20% or more between runs. System CPU
is a large share (about a fifth of Oximut's CPU), mostly process creation and teardown.

## Memory

macOS has no Pss, and the target is summed RSS, which charges a page shared by forks once per
process. Two things made it high:

* **Freed memory kept resident in the Rust CLI.** libmalloc keeps large freed blocks resident
  (`MALLOC_LARGE_REUSABLE` in `vmmap`): the CLI held 147 MiB resident on tslog with 18 MiB dirty.
  It now drops a sent frame's buffer and calls `malloc_zone_pressure_relief` after planning, after
  each lane batch and after each scheduler response; 51 to 57 MiB at the same point.
* **Precollected templates.** Each is a live Node process of 75 to 95 MiB resident, mostly node's
  own code and shared libraries. Linux keeps the two most recent idle templates for a following
  batch; on macOS none are kept now. Paired over six rounds on one runner, peak summed RSS went to
  0.83x (ufo) and 0.855x (tslog) with wall ratios of 1.03 and 0.98 (CPU 1.01 and 0.985).

Footprint: the benchmark harness now also records summed `phys_footprint` (what Activity Monitor
shows), for both tools. It leaves out clean file-backed pages that processes share, which is most
of what every forked Node process adds to summed RSS. It is an additional column; the target and
its metric are unchanged.

At the peak on macOS (tslog, 2 workers) summed RSS is about: controller 260 to 320 MiB, two lanes
150 to 300 MiB (the tests' own memory), one or two templates 85 MiB each, the zygote 70 MiB, CLI and
scheduler 40 to 80 MiB each. Stryker runs three Node processes.

## Tried and rejected

| Idea | Result on `macos-15` |
|---|---|
| `--isolation fresh-thread` | 2 to 3.5x the wall of forks (tslog 205 s against 60 s), and more memory on pathe and tslog |
| No precollected templates | summed RSS 0.67 to 0.68x, but wall 1.42 to 1.44x |
| `OXIMUT_PRECOLLECT_MIN_LANES=24` | summed RSS 0.81 to 0.86x, wall 1.11x |
| Shorter template lookahead (1 lane per slot) | little more memory than none idle; wall up to 1.07x |
| Three workers on the 3-CPU runner | faster (pathe 29 s against 37 s), but not the matched two workers of the comparison; `--workers auto` already picks three |
| `OXIMUT_MAX_SEMI_SPACE_MIB=4` | no clear gain; Linux already rejected it |
| V8 flags for the code range (`--no-short-builtin-calls`, `--no-opt --no-sparkplug --no-maglev`) | `fork()` cost unchanged; there is no flag for the range's size |
| `MallocNanoZone=0`, `MallocSpaceEfficient=1` for Node | `fork()` cost unchanged |
