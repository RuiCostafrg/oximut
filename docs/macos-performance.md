# macOS performance: where time and memory go

Measured on 2026-12-04 on hosted `macos-15` arm64 runners (Apple M1 virtual, 3 CPUs, 7 GiB, 16 KiB pages) against
`ubuntu-24.04-arm`, with Node 26.3.1. This records what made Oximut slower and heavier on macOS than
on Linux, what changed, and what was tried and dropped.

## Results against StrykerJS

Multi-project benchmark, matched scope, 2 workers, ratios Oximut / Stryker (median, 95% interval),
5 paired rounds. "Published" is the 2026-12-03 campaign of the three-platform page (Vitest 5.1.1);
"`main` + #142" and "this change" ran on 2026-12-04 with Vitest 5.1.2, each cell on its own runner.
[#142](https://github.com/RuiCostafrg/oximut/pull/142), now on `main`, was merged into this change before
it was measured.

| project | wall: published / `main`+#142 / this change | CPU: this change | summed RSS: published / `main`+#142 / this change | footprint: `main`+#142 / this change |
|---|---|---|---|---|
| hookable | 0.423 / 0.303 / **0.319** [0.298, 0.353] | 0.263 | 0.953 / 0.944 / **0.779** [0.769, 0.787] | 0.586 / 0.506 |
| pathe | 0.747 / 0.550 / **0.557** [0.452, 0.744] | 0.491 | 0.845 / 0.837 / **0.740** [0.721, 0.760] | 0.566 / 0.501 |
| std-env | 0.691 / 0.640 / **0.568** [0.404, 0.607] | 0.505 | 0.943 / 0.920 / **0.929** [0.924, 0.935] | 0.643 / 0.640 |
| tslog | 0.634 / 0.547 / **0.563** [0.508, 0.657] | 0.473 | 1.237 / 1.216 / **0.944** [0.926, 0.965] | 0.792 / 0.732 |
| ufo | 0.541 / 0.401 / **0.333** [0.321, 0.415] | 0.297 | 1.148 / 1.175 / **0.942** [0.907, 0.999] | 0.694 / 0.670 |
| es-toolkit-no-globalthis (1 round) | did not finish / not run / **0.507** | 0.405 | did not finish / not run / **0.733** | not run / 0.445 |

Runs: [`main` + #142](https://github.com/RuiCostafrg/oximut/actions/runs/47267936249),
[this change](https://github.com/RuiCostafrg/oximut/actions/runs/47276397394),
[es-toolkit-no-globalthis](https://github.com/RuiCostafrg/oximut/actions/runs/47276403296).

* Goals: CPU <= 0.80x met everywhere. Wall <= 0.50x met on hookable and ufo; pathe's and std-env's
  intervals straddle it, tslog misses it. Summed RSS <= 0.80x met on hookable, pathe and
  es-toolkit-no-globalthis; std-env, tslog and ufo miss it.
* Most of the wall improvement over the published figures comes from #142. Ratios of separate
  campaigns carry runner variance, so the effect of each change is taken from paired runs on one
  runner, below.
* The code from before #142 can no longer be measured on macOS: the harness now counts an unreadable
  process as an accounting error, and that code keeps starting `ps`, which is setuid root.

## Paired effect of each change

Same runner, alternating order, Oximut alone, geometric mean of the paired ratios over ufo, pathe,
hookable and tslog, with identical per-mutant outcomes in every run.

| comparison | rounds per project | wall | CPU | system CPU |
|---|---|---|---|---|
| JIT fork on / off (`OXIMUT_JIT_FORK=0`) | 12 | 0.937 [0.912, 0.963] | 0.935 [0.911, 0.960] | 0.757 [0.734, 0.781] |
| this change / `main`+#142 (all of it) | 8 | 0.996 [0.961, 1.034] | 0.979 [0.947, 1.014] | 0.775 [0.745, 0.808] |

In that second comparison peak summed RSS was 0.78x (ufo), 0.81x (hookable, tslog) and 0.89x
(pathe) of `main`+#142. Its flat wall next to the JIT fork's gain suggests the two memory changes
cost a few percent; the paired measurement of the template change below did not resolve one.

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

Across whole runs that is the 6% of wall in the table above.

### What is left

The macOS runner is also noisy: involuntary context switches are 20 to 40 times those of the Linux
arm64 runner, and the same binary on the same runner varies by 20% or more between runs. System CPU
is a large share (about a fifth of Oximut's CPU), mostly process creation and teardown.

Levers not tried yet, in the order they look worth trying:

1. Fork the next mutant's worker while the current one runs. A lane still waits 6 to 8 ms from its
   fork request to its run.
2. Cheaper lane teardown: a worker takes 4 to 6 ms to exit.
3. Test selection: std-env runs the whole suite for 82 of 99 mutants and pathe for 64, on every
   platform (`outside-test-execution`).

## Memory

macOS has no Pss, and the target is summed RSS, which charges a page shared by forks once per
process. Two things made it high:

* **Freed memory kept resident in the Rust CLI.** libmalloc keeps large freed blocks resident
  (`MALLOC_LARGE_REUSABLE` in `vmmap`): the CLI held 147 MiB resident on tslog with 18 MiB dirty.
  It now drops a sent frame's buffer and calls `malloc_zone_pressure_relief` after planning and
  after each lane batch's scheduler response (single-job responses are small and skip it). An
  earlier version that also released after every single-job response measured 51 to 57 MiB at the
  same point.
* **Precollected templates.** Each is a live Node process of 75 to 95 MiB resident, mostly node's
  own code and shared libraries. Linux keeps the two most recent idle templates for a following
  batch; on macOS none are kept now. Paired over six rounds on one runner, peak summed RSS went to
  0.83x (ufo) and 0.855x (tslog) with wall ratios of 1.03 and 0.98 (CPU 1.01 and 0.985).

Footprint: the benchmark harness now also records summed `phys_footprint` (what Activity Monitor
shows), for both tools. It charges a process its dirty and compressed anonymous memory, IOKit and
non-volatile purgeable memory and its page tables, and leaves out clean file-backed pages that
processes share, which is most of what every forked Node process adds to summed RSS. It is a reference column only: the memory
goal is judged on summed RSS on every platform (see [benchmarks.md](benchmarks.md)).

Even with these, summed RSS is above the target on three of the six projects (std-env, tslog,
ufo), while by footprint every project is under it. Footprint is not Pss: a page a fork inherited
and touched counts in both processes.

At the peak on macOS (tslog, 2 workers) summed RSS is about: controller 260 to 320 MiB, two lanes
150 to 300 MiB (the tests' own memory), one or two templates 85 MiB each, the zygote 70 MiB, CLI and
scheduler 40 to 80 MiB each. Stryker runs three Node processes. The next candidates are the
general zygote when every remaining lane has a template (70 MiB, at the price of restarting it) and
the controller.

### The controller

Measured on 2026-12-07 (Node 26.5.0, 2 workers). The controller, one Node process holding Vitest,
Vite and the adapter, was 255 to 290 MiB on ufo and 270 to 336 MiB on tslog. By `vmmap`, resident MiB at
a sample near the peak:

| | ufo (~255) | tslog (~308) |
|---|---|---|
| V8 heap and V8 mappings (`Memory Tag 255`) | 108 | 146 |
| `node` binary: code / data and link tables | 40 / 17 | 40 / 17 |
| link tables of other libraries | 18 | 19 |
| rolldown's allocator (shown as `IOAccelerator`; 10 to 16 dirty) | 22 | 28 |
| `MALLOC_MEDIUM` (1 to 4 dirty) | 25 | 26 |
| `MALLOC_SMALL` | 15 | 19 |
| rolldown binding code, V8 code | 11 / 5 | 11 / 5 |
| other malloc and VM regions | 8 | 11 |

Only V8's share had much to give. Its heap was 80 to 140 MiB while a full collection left 31 to 42 MiB
live, and about 25 to 30 MiB of the process was the WebAssembly TypeScript stripper that Node loads
to run the adapter's `.ts` files and never unloads. The closed baseline Vitest keeps only 1 to
2 MiB. So:

* **The adapter is loaded already stripped.** The install step writes stripped copies
  (`strip-adapter.mjs`) and the controller preloads `prestrip.mjs`, which serves a copy only while it
  matches the source's bytes and the Node version. Stripping blanks the types, so stack traces keep
  their lines and columns.
* **The controller collects between lanes.** After a rolling lane's result, at most every 2 s and
  never for more than 1% of the time (0.25% after 1000 lanes), it runs a last-resort collection, the
  kind that compacts and returns pages. It takes about 20 to 30 ms on ufo and tslog while the other
  slot is busy. This applies on every platform.

Paired on one runner, alternating order, 8 rounds, against neither change
([run](https://github.com/RuiCostafrg/oximut/actions/runs/47843489289)), identical outcomes. The
measured build collected on a fixed 2 s interval. std-env's mutants do not run as rolling lanes,
so it never collects and its gain is the stripped adapter alone:

| project | summed RSS | wall | CPU | controller's median RSS |
|---|---|---|---|---|
| ufo | 0.912 [0.892, 0.943] | 1.011 [0.953, 1.068] | 1.014 [0.945, 1.093] | 246 → 184 MiB |
| tslog | 0.926 [0.855, 0.989] | 1.001 [0.898, 1.076] | 0.988 [0.884, 1.088] | 285 → 192 MiB |
| std-env | 0.912 [0.902, 0.927] | 1.015 [0.981, 1.130] | 1.013 [0.973, 1.110] | 163 → 138 MiB |

The peak moves less than the median: part of the controller's peak is V8's own scratch memory while
it creates the lane projects, before the first lane.

A large heap makes a collection dear. On es-toolkit-no-globalthis (4283 mutants), against no
collection, five paired rounds on Linux x64 with 4 workers
([run](https://github.com/RuiCostafrg/oximut/actions/runs/47882382124)):

| share of the time | collections | wall | CPU | summed RSS |
|---|---|---|---|---|
| 1% | 23 (1.7 s of 227 s) | 1.030 [0.998, 1.035] | 1.020 [1.006, 1.025] | 0.973 [0.927, 1.017] |
| 0.25% | 5 | 1.011 [1.003, 1.023] | 1.008 [0.995, 1.016] | 1.014 [0.979, 1.048] |

The collections gain no measurable peak there, because the lanes make it. On ufo and tslog a 0.25%
share throughout gave up most of the gain (summed RSS 0.98x and 0.96x against 0.94x and 0.89x at 1%),
so the share drops only after 1000 lanes.

Against StrykerJS, multi-project benchmark, matched scope, 2 workers
([run](https://github.com/RuiCostafrg/oximut/actions/runs/47856816730); the code before the 1000-lane
rule). "Before" is `main` from an earlier campaign on other runners:

| project | summed RSS before | with both changes | wall | CPU |
|---|---|---|---|---|
| hookable | 0.687 | **0.628** [0.592, 0.648] | 0.237 | 0.201 |
| pathe | 0.688 | **0.641** [0.596, 0.654] | 0.371 | 0.315 |
| tslog | 0.826 [0.748, 0.866] | 0.728 [0.699, 0.871] | 0.462 | 0.389 |
| ufo | 0.879 [0.852, 0.950] | 0.793 [0.792, 0.815] | 0.323 | 0.281 |
| std-env | 0.923 [0.919, 0.929] | 0.837 [0.830, 0.860] | 0.488 | 0.421 |
| es-toolkit-no-globalthis | 0.882 [0.870, 0.900] | 0.874 [0.777, 0.941] | 0.314 | 0.269 |
| es-toolkit | 0.819 [0.636, 0.843] | 0.893 [0.853, 0.912] | 0.323 | 0.281 |

In that run only hookable and pathe had their whole interval at or under 0.80.

Then `main` gained the fork-peak changes below (#151). With both on top of them:

* Against `main`, paired ([performance gate](https://github.com/RuiCostafrg/oximut/actions/runs/47904899062),
  8 rounds): summed RSS 0.910 [0.876, 0.942] on ufo and 0.832 [0.786, 0.925] on tslog, wall 1.006 and
  0.934, CPU 1.001 and 0.940.
* Against StrykerJS ([run](https://github.com/RuiCostafrg/oximut/actions/runs/47903977508), 5 rounds):
  summed RSS 0.736 [0.716, 0.747] on ufo and 0.666 [0.629, 0.697] on tslog, both now under 0.80 over
  the whole interval.
* es-toolkit-no-globalthis against `main`
  ([run](https://github.com/RuiCostafrg/oximut/actions/runs/47905689088), 3 rounds): summed RSS 0.919
  [0.902, 0.939], at wall 1.018 [1.011, 1.045] and CPU 1.025 [1.013, 1.037]; on Linux wall 1.007, CPU
  1.010 and no change in memory. This small cost of the collections remains.

Not changed: memory admission counts a running controller twice in shared code, which #142 works
around on macOS only. A Linux host short of memory could degrade the same way; nothing here
measured it.

### Fork peak (2026-12-07)

Sampled per process on `macos-15` at 2 workers, and measured with a C program on the same runner:

* **A forked child starts with almost no resident size** (0.9 MiB from a parent with 200 MiB).
  It is charged only for the pages it touches, so shrinking a template or the zygote before it
  forks does not make a lane smaller.
* **`madvise` does not lower the resident size.** `MADV_DONTNEED`, `MADV_FREE` and
  `MADV_FREE_REUSABLE` leave it unchanged (the last lowers only the footprint). Unmapping, or
  removing access, does.

Two causes were fixed.

* **Freed blocks in the CLI's two processes.** The release described above lowered their footprint
  but not their resident size: at the peak they held 40 to 100 MiB each with 2 to 21 MiB of
  footprint. On macOS every block of 32 KiB or more now has its own mapping, unmapped when it is
  freed. At the peak they hold about 15 MiB (CLI) and 25 MiB (scheduler) on ufo and tslog.
* **Lanes spelled out at `initialize`** (not macOS specific). A controller started for a lane
  batch was initialized with every lane, each carrying its own copy of the resident modules,
  before it could say that it reads the compact form. On es-toolkit the scheduler reached 1.0 to
  1.3 GiB and then the controller 1.6 to 1.9 GiB, for about ten seconds, which was the run's peak.
  `initialize` now carries the job without its lanes.

## Tried and rejected

| Idea | Result on `macos-15` |
|---|---|
| `--isolation fresh-thread` | 2 to 3.5x the wall of forks (tslog 205 s against 60 s), and more memory on pathe and tslog |
| No precollect templates at all (`--no-zygote-precollect`; not the adopted change, which still builds them and only keeps none idle) | summed RSS 0.67 to 0.68x, but wall 1.42 to 1.44x |
| `OXIMUT_PRECOLLECT_MIN_LANES=24` | summed RSS 0.81 to 0.86x, wall 1.11x |
| Shorter template lookahead (1 lane per slot) | little more memory than none idle; wall up to 1.07x |
| Three workers on the 3-CPU runner | faster (pathe 29 s against 37 s), but not the matched two workers of the comparison; `--workers auto` already picks three |
| `OXIMUT_MAX_SEMI_SPACE_MIB=4` | no clear gain; Linux already rejected it |
| V8 flags for the code range (`--no-short-builtin-calls`, `--no-opt --no-sparkplug --no-maglev`) | `fork()` cost unchanged; there is no flag for the range's size |
| `MallocNanoZone=0`, `MallocSpaceEfficient=1` for Node | `fork()` cost unchanged |
| `malloc_zone_pressure_relief` in the controller | released 0 bytes |
| `MIMALLOC_PURGE_DELAY=0` for rolldown | no change |
| 2 MiB semi-space for the controller | no gain or slightly worse |
| `--optimize-for-size`, `--heap-growing-percent=50` for the controller | smaller effect than the collection |
| A regular full collection instead of a last-resort one | keeps most pages: summed RSS 0.98x (ufo, tslog) |
| A Node compile cache for the adapter's TypeScript, without prestripping | lower at start, then the V8 heap grew into the room |
