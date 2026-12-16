# Oximut against StrykerJS on three platforms (2026-12-08)

Superseded by [2026-12-10](../2026-12-10-three-platforms/README.md).

Oximut with its default flags against StrykerJS 10.1.1 (`coverageAnalysis: perTest`) with Vitest 5.1.2
and Node 26.3.1, on hosted GitHub runners. The product code measured is `main` at `16156bc`. Since the
[2026-12-06 campaign](../2026-12-06-three-platforms/README.md) it gained #150 (CI gate for macOS, and
summed RSS gated on Linux; no runtime change), #151 (macOS CLI and scheduler unmap large freed blocks; a
new controller is not sent every lane at initialize) and #155 (the controller loads a pre-stripped adapter,
so Node's TypeScript stripper is not loaded; garbage collection between rolling lanes, capped at 1% of time).

Goal ([docs/benchmarks.md](../../../docs/benchmarks.md)): Oximut / Stryker ratios of wall time <= 0.50,
CPU time <= 0.80 and peak summed RSS <= 0.80. A target is met only when the whole 95% interval is at or
below it.

How to read the tables: a ratio below 1 means Oximut is faster or cheaper. The interval is the paired
percentile bootstrap of `benchmarks/targets.py`; with 5 rounds (3 for es-toolkit) it is close to the
min-max range. **Bold**: the whole interval is above the target (missed). A trailing `?`: the interval
straddles the target (inconclusive). Otherwise the target is met.

## Runs

| Evidence | Run |
| --- | --- |
| Multi-project, Linux x64 | <https://github.com/RuiCostafrg/oximut/actions/runs/47950936155> |
| Multi-project, Linux arm64 | <https://github.com/RuiCostafrg/oximut/actions/runs/47950943482> |
| Multi-project, macOS arm64 | <https://github.com/RuiCostafrg/oximut/actions/runs/47950951663> (2 workers, tool limit raised to 3,600 s) |
| colord-scale, Linux x64, 2 workers | <https://github.com/RuiCostafrg/oximut/actions/runs/47950959307> |
| colord-scale, Linux x64, 4 workers | <https://github.com/RuiCostafrg/oximut/actions/runs/47953211209> |

Multi-project settings are the workflow defaults: matched operator scope, 2 and 4 workers (2 on macOS),
1 warmup, 5 measured rounds (3 for es-toolkit). Each cell is the full mutation run of one project at one
worker count, with no cache, on its own runner. Method: [multi-project benchmark](../../../docs/multi-project-benchmark.md).

## Memory metrics

* **Summed RSS** counts a page shared by forked workers once per process. It is the goal's memory metric
  on every platform, and the only memory figure in the macOS tables (the detailed macOS `summary.md` also
  reports a `phys_footprint` ratio, for reference: it charges dirty and compressed anonymous memory, IOKit
  mappings, non-volatile purgeable memory and page tables, and leaves out clean file-backed pages, so it is
  neither RSS nor Pss).
* **Pss** (Linux only) divides each shared page among the processes that map it. It is shown for
  reference.

## Linux x64 (`ubuntu-24.04`, 4 vCPUs)

| Project | Workers | Mutants O / S | Shared (same verdict) | Wall s O / S | Wall [95% CI] | CPU [95% CI] | Memory (Pss) [95% CI] | Memory (summed RSS) [95% CI] | n | CPU model |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| hookable | 2 | 339 / 336 | 219 (219) | 8.4 / 33.7 | 0.248 [0.236, 0.255] | 0.225 [0.219, 0.233] | 0.471 [0.459, 0.499] | 0.625 [0.604, 0.652] | 5 | AMD EPYC 9V74 80-Core Processor |
| hookable | 4 | 339 / 336 | 219 (219) | 4.0 / 19.2 | 0.211 [0.201, 0.212] | 0.182 [0.178, 0.184] | 0.414 [0.404, 0.428] | 0.534 [0.523, 0.545] | 5 | Intel(R) Xeon(R) 6975P-C |
| pathe | 2 | 498 / 484 | 388 (387) | 13.7 / 43.5 | 0.315 [0.310, 0.321] | 0.270 [0.267, 0.276] | 0.474 [0.446, 0.489] | 0.598 [0.560, 0.622] | 5 | Intel(R) Xeon(R) 6975P-C |
| pathe | 4 | 498 / 484 | 388 (387) | 11.2 / 38.4 | 0.293 [0.291, 0.299] | 0.286 [0.285, 0.293] | 0.397 [0.382, 0.430] | 0.493 [0.488, 0.515] | 5 | Intel(R) Xeon(R) 6975P-C |
| std-env | 2 | 99 / 100 | 91 (73) | 6.8 / 12.0 | **0.569 [0.560, 0.615]** | 0.527 [0.524, 0.535] | 0.632 [0.608, 0.635] | **0.877 [0.857, 0.881]** | 5 | AMD EPYC 7763 64-Core Processor |
| std-env | 4 | 99 / 100 | 91 (73) | 7.2 / 11.2 | **0.643 [0.618, 0.652]** | 0.578 [0.573, 0.585] | 0.698 [0.686, 0.728] | **1.068 [1.030, 1.082]** | 5 | AMD EPYC 7763 64-Core Processor |
| tslog | 2 | 848 / 846 | 658 (658) | 55.5 / 138.7 | 0.401 [0.399, 0.407] | 0.358 [0.356, 0.365] | 0.582 [0.580, 0.597] | 0.645 [0.638, 0.653] | 5 | AMD EPYC 7763 64-Core Processor |
| tslog | 4 | 848 / 846 | 658 (658) | 30.7 / 78.7 | 0.391 [0.385, 0.398] | 0.355 [0.352, 0.362] | 0.541 [0.518, 0.555] | 0.592 [0.579, 0.597] | 5 | Intel(R) Xeon(R) 6975P-C |
| ufo | 2 | 723 / 706 | 519 (519) | 20.9 / 67.7 | 0.308 [0.300, 0.319] | 0.287 [0.283, 0.299] | 0.616 [0.599, 0.630] | 0.738 [0.717, 0.757] | 5 | AMD EPYC 9V74 80-Core Processor |
| ufo | 4 | 723 / 706 | 519 (519) | 21.3 / 72.9 | 0.296 [0.291, 0.304] | 0.285 [0.278, 0.291] | 0.464 [0.456, 0.488] | 0.574 [0.561, 0.609] | 5 | AMD EPYC 9V74 80-Core Processor |
| es-toolkit | 2 | 4320 / 4287 | 3167 (3163) | 379.4 / 1439.3 | 0.267 [0.263, 0.270] | 0.247 [0.245, 0.250] | 0.125 [0.118, 0.129] | 0.151 [0.142, 0.154] | 3 | AMD EPYC 7763 64-Core Processor |
| es-toolkit | 4 | 4320 / 4287 | 3167 (3158) | 248.9 / 816.5 | 0.321 [0.227, 0.326] | 0.291 [0.196, 0.303] | 0.114 [0.113, 0.117] | 0.148 [0.141, 0.151] | 3 | AMD EPYC 9V74 80-Core Processor |
| es-toolkit-no-globalthis | 2 | 4283 / 4250 | 3137 (3134) | 238.6 / 972.6 | 0.248 [0.245, 0.249] | 0.206 [0.205, 0.209] | 0.149 [0.146, 0.149] | 0.174 [0.171, 0.179] | 3 | Intel(R) Xeon(R) 6975P-C |
| es-toolkit-no-globalthis | 4 | 4283 / 4250 | 3137 (3128) | 296.4 / 1001.4 | 0.299 [0.293, 0.303] | 0.274 [0.273, 0.280] | 0.101 [0.091, 0.110] | 0.138 [0.127, 0.141] | 3 | AMD EPYC 7763 64-Core Processor |

- Wall <= 0.50x: met in 12 of 14 cells; missed: std-env 2w, std-env 4w.
- CPU <= 0.80x: met in 14 of 14 cells.
- Memory (summed RSS) <= 0.80x: met in 12 of 14 cells; missed: std-env 2w, std-env 4w.

## Linux arm64 (`ubuntu-24.04-arm`, 4 vCPUs)

| Project | Workers | Mutants O / S | Shared (same verdict) | Wall s O / S | Wall [95% CI] | CPU [95% CI] | Memory (Pss) [95% CI] | Memory (summed RSS) [95% CI] | n | CPU model |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| hookable | 2 | 339 / 336 | 219 (219) | 6.5 / 25.1 | 0.260 [0.253, 0.264] | 0.235 [0.226, 0.236] | 0.532 [0.507, 0.546] | 0.658 [0.649, 0.668] | 5 | Neoverse-N2 |
| hookable | 4 | 339 / 336 | 219 (219) | 5.1 / 19.8 | 0.259 [0.250, 0.263] | 0.221 [0.216, 0.231] | 0.427 [0.423, 0.432] | 0.547 [0.542, 0.550] | 5 | Neoverse-N2 |
| pathe | 2 | 498 / 484 | 388 (387) | 18.7 / 47.9 | 0.388 [0.372, 0.403] | 0.347 [0.332, 0.358] | 0.484 [0.474, 0.522] | 0.588 [0.555, 0.613] | 5 | Neoverse-N2 |
| pathe | 4 | 498 / 484 | 388 (387) | 7.9 / 23.4 | 0.334 [0.332, 0.342] | 0.325 [0.322, 0.332] | 0.394 [0.369, 0.415] | 0.485 [0.481, 0.517] | 5 | Neoverse-V3 |
| std-env | 2 | 99 / 100 | 91 (73) | 2.8 / 5.3 | 0.528 [0.495, 0.605] ? | 0.462 [0.456, 0.462] | 0.626 [0.602, 0.637] | **0.867 [0.856, 0.871]** | 5 | Neoverse-V3 |
| std-env | 4 | 99 / 100 | 91 (73) | 4.0 / 7.3 | 0.543 [0.490, 0.556] ? | 0.533 [0.523, 0.542] | 0.695 [0.681, 0.703] | **1.060 [1.055, 1.065]** | 5 | Neoverse-N2 |
| tslog | 2 | 848 / 846 | 658 (658) | 47.9 / 101.5 | 0.462 [0.435, 0.480] | 0.410 [0.379, 0.420] | 0.562 [0.521, 0.588] | 0.621 [0.583, 0.642] | 5 | Neoverse-N2 |
| tslog | 4 | 848 / 846 | 658 (658) | 35.8 / 79.4 | 0.454 [0.449, 0.479] | 0.417 [0.416, 0.433] | 0.557 [0.546, 0.583] | 0.599 [0.593, 0.623] | 5 | Neoverse-N2 |
| ufo | 2 | 723 / 706 | 519 (519) | 21.9 / 65.2 | 0.334 [0.330, 0.359] | 0.306 [0.302, 0.325] | 0.626 [0.613, 0.655] | 0.773 [0.755, 0.798] | 5 | Neoverse-N2 |
| ufo | 4 | 723 / 706 | 519 (519) | 14.3 / 49.1 | 0.296 [0.292, 0.310] | 0.276 [0.275, 0.289] | 0.475 [0.468, 0.484] | 0.580 [0.578, 0.588] | 5 | Neoverse-N2 |
| es-toolkit | 2 | 4320 / 4287 | 3167 (3163) | 196.9 / 730.2 | 0.270 [0.268, 0.277] | 0.218 [0.217, 0.224] | 0.170 [0.158, 0.176] | 0.193 [0.181, 0.204] | 3 | Neoverse-V3 |
| es-toolkit | 4 | 4320 / 4287 | 3167 (3158) | 233.9 / 770.6 | 0.313 [0.291, 0.313] | 0.270 [0.251, 0.274] | 0.144 [0.129, 0.145] | 0.175 [0.160, 0.178] | 3 | Neoverse-N2 |
| es-toolkit-no-globalthis | 2 | 4283 / 4250 | 3137 (3134) | 187.4 / 712.8 | 0.263 [0.259, 0.263] | 0.212 [0.209, 0.214] | 0.162 [0.160, 0.173] | 0.185 [0.183, 0.196] | 3 | Neoverse-V3 |
| es-toolkit-no-globalthis | 4 | 4283 / 4250 | 3137 (3129) | 134.4 / 496.3 | 0.270 [0.264, 0.278] | 0.224 [0.219, 0.229] | 0.155 [0.145, 0.161] | 0.187 [0.175, 0.192] | 3 | Neoverse-V3 |

- Wall <= 0.50x: met in 12 of 14 cells; inconclusive: std-env 2w, std-env 4w.
- CPU <= 0.80x: met in 14 of 14 cells.
- Memory (summed RSS) <= 0.80x: met in 12 of 14 cells; missed: std-env 2w, std-env 4w.

## macOS arm64 (`macos-15`, 3 CPUs)

| Project | Workers | Mutants O / S | Shared (same verdict) | Wall s O / S | Wall [95% CI] | CPU [95% CI] | Memory (summed RSS) [95% CI] | n | CPU model |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| hookable | 2 | 339 / 336 | 219 (219) | 5.1 / 19.7 | 0.266 [0.248, 0.278] | 0.226 [0.204, 0.231] | 0.600 [0.569, 0.603] | 5 | Apple M1 (Virtual) |
| pathe | 2 | 498 / 484 | 388 (387) | 17.4 / 50.2 | 0.346 [0.285, 0.441] | 0.313 [0.251, 0.375] | 0.538 [0.530, 0.545] | 5 | Apple M1 (Virtual) |
| std-env | 2 | 99 / 100 | 91 (73) | 4.5 / 8.9 | 0.507 [0.418, 0.701] ? | 0.438 [0.391, 0.644] | **0.839 [0.837, 0.852]** | 5 | Apple M1 (Virtual) |
| tslog | 2 | 848 / 846 | 658 (658) | 51.5 / 106.6 | 0.490 [0.431, 0.510] ? | 0.407 [0.365, 0.416] | 0.642 [0.635, 0.718] | 5 | Apple M1 (Virtual) |
| ufo | 2 | 723 / 706 | 519 (519) | 20.5 / 71.0 | 0.308 [0.261, 0.334] | 0.264 [0.232, 0.293] | 0.716 [0.703, 0.769] | 5 | Apple M1 (Virtual) |
| es-toolkit | 2 | 4320 / 4287 | 3167 (3164) | 315.9 / 1064.2 | 0.290 [0.285, 0.331] | 0.248 [0.245, 0.287] | 0.465 [0.459, 0.481] | 3 | Apple M1 (Virtual) |
| es-toolkit-no-globalthis | 2 | 4283 / 4250 | 3137 (3127) | 336.8 / 1228.6 | 0.275 [0.254, 0.295] | 0.238 [0.225, 0.260] | 0.430 [0.400, 0.454] | 3 | Apple M1 (Virtual) |

- Wall <= 0.50x: met in 5 of 7 cells; inconclusive: std-env 2w, tslog 2w.
- CPU <= 0.80x: met in 7 of 7 cells.
- Memory (summed RSS) <= 0.80x: met in 6 of 7 cells; missed: std-env 2w.

macOS has no Pss: its memory figure is summed RSS.

## colord-scale (Linux x64 only)

206 mutants from 20 declared production mutation files (arithmetic families), with all 41 source files and
all 102 upstream tests available; this is not the full colord mutation scope. Both tools ran the identical
mutant set with identical outcomes, and the correctness and
build-integrity gates passed; 5 measured rounds after 1 warmup. Memory is summed RSS (this harness has no
Pss figure).

| Workers | Wall [95% CI] | CPU [95% CI] | Memory (summed RSS) [95% CI] |
| --- | --- | --- | --- |
| 2 | 0.285 [0.278, 0.293] | 0.256 [0.249, 0.264] | 0.700 [0.657, 0.720] |
| 4 | 0.244 [0.237, 0.244] | 0.211 [0.207, 0.213] | 0.548 [0.539, 0.550] |

## Against 2026-12-06

| Platform | Wall met | CPU met | Summed RSS met |
| --- | --- | --- | --- |
| Linux x64 | 12/14 → 12/14 | 14/14 → 14/14 | 11/14 → 12/14 |
| Linux arm64 | 12/14 → 12/14 | 14/14 → 14/14 | 11/14 → 12/14 |
| macOS arm64 | 5/7 → 5/7 | 7/7 → 7/7 | 2/7 → 6/7 |

The cell counts hide three std-env wall verdicts that moved: Linux x64 2w from inconclusive to missed
(0.569 [0.560, 0.615]), and Linux arm64 2w and 4w from missed to inconclusive.

The two campaigns ran on different days and runners, so cell-to-cell differences carry runner variance;
the per-change effects are the paired measurements in each PR.

## Validation

* Every cell listed has status `ok`: no failed, timed-out or discarded measured run.
* The tools do **not** generate the same mutants. Counts differ by at most 3% per project, and only the
  "shared" column is the same edit in both; wall and CPU ratios compare each tool's full run of its own set.
* `std-env`: Stryker reports 20 of 100 mutants as `RuntimeError` (an error outside a test run) and runs no
  test for them; Oximut runs 82 of its 99 mutants at module load, which makes it fall back to the whole
  suite. It has one test file. So std-env compares unequal amounts of work.
* es-toolkit moves 1 to 4 mutants between killed, survived and no-coverage from round to round in both
  tools: `src/array/sampleSize.ts` and `shuffle.ts` use `Math.random`.
* `es-toolkit-no-globalthis` is the es-toolkit scope minus two sources, so the two rows are not
  independent evidence.

## Measurement caveats

* **The harness is not free.** It scans the process tree every 20 ms; its own CPU (`harness_cpu_seconds`)
  used 0.31 to 0.67 of one core on linux-x64, 0.23 to 0.55 of one core on linux-arm64 and 0.07 to 0.14 of one core on macos-arm64
  while a tool ran (both tools, same sampler). On Linux that competes with the measured run for the 4 vCPUs.
* **CPU accounting.** CPU is `wait4` rusage of the whole tree. Linux adopts orphans as a subreaper; macOS
  cannot, so a detached process's CPU would be lost there.
* **macOS** has 3 CPUs, so only 2 workers are measured, and its intervals are much wider than Linux ones.
* **Runners differ.** GitHub assigns different CPU models to different cells; compare ratios within a row,
  not seconds across rows.
* One campaign per platform, on one day. This is evidence about these projects on these runners.

## Raw files

`linux-x64/`, `linux-arm64/`, `macos-arm64/`: `summary.json` and `summary.md` (the workflow's report,
rebuilt from the downloaded cells) and `rounds.json` (every run of every cell, without per-mutant outcome
maps). `colord-scale/2w`, `colord-scale/4w`: the campaign `summary.json` and `build-metadata.json`.
`python3 summarize.py` regenerates the tables above and `python3 charts.py` the charts.
