# Oximut against StrykerJS on three platforms (2026-12-10)

Superseded by [2026-12-13](../2026-12-13-three-platforms/README.md).

Oximut with its default flags against StrykerJS 10.1.1 (`coverageAnalysis: perTest`) with Vitest 5.1.2
and Node 26.3.1, on hosted GitHub runners. The product code measured is `main` at `938562b`. Since the
[2026-12-08 campaign](../2026-12-08-three-platforms/README.md) it gained #160: a module that binds its
own `process`, such as std-env's `import { env, process } from "./env.ts"`, no longer forces fresh static
mutants; the mutant selector reads `globalThis.process`, and std-env now uses shared lanes. The rest of
the range is release and documentation work (#157 changes the benchmark report, #158 is the 1.1.1
release, #159 npm trusted publishing) with no other product runtime change.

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
| Multi-project, Linux x64 | <https://github.com/RuiCostafrg/oximut/actions/runs/48437639836> |
| Multi-project, Linux arm64 | <https://github.com/RuiCostafrg/oximut/actions/runs/48437646998> |
| Multi-project, macOS arm64 | <https://github.com/RuiCostafrg/oximut/actions/runs/48437653877> (2 workers, tool limit raised to 3,600 s) |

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
| hookable | 2 | 339 / 336 | 219 (219) | 5.4 / 22.5 | 0.236 [0.228, 0.245] | 0.215 [0.211, 0.221] | 0.506 [0.489, 0.519] | 0.639 [0.630, 0.651] | 5 | AMD EPYC 9V45 96-Core Processor |
| hookable | 4 | 339 / 336 | 219 (219) | 6.3 / 25.9 | 0.241 [0.230, 0.244] | 0.215 [0.212, 0.217] | 0.423 [0.406, 0.433] | 0.539 [0.525, 0.550] | 5 | AMD EPYC 9V74 80-Core Processor |
| pathe | 2 | 498 / 484 | 388 (387) | 13.4 / 43.3 | 0.312 [0.303, 0.315] | 0.265 [0.259, 0.269] | 0.472 [0.454, 0.513] | 0.577 [0.532, 0.622] | 5 | Intel(R) Xeon(R) 6975P-C |
| pathe | 4 | 498 / 484 | 388 (387) | 11.6 / 38.9 | 0.300 [0.293, 0.308] | 0.293 [0.286, 0.300] | 0.388 [0.383, 0.444] | 0.489 [0.456, 0.531] | 5 | Intel(R) Xeon(R) 6975P-C |
| std-env | 2 | 99 / 100 | 91 (73) | 2.9 / 7.2 | 0.400 [0.384, 0.466] | 0.359 [0.343, 0.370] | 0.456 [0.440, 0.464] | 0.547 [0.541, 0.564] | 5 | AMD EPYC 9V45 96-Core Processor |
| std-env | 4 | 99 / 100 | 91 (73) | 2.3 / 6.3 | 0.367 [0.325, 0.376] | 0.351 [0.347, 0.359] | 0.344 [0.342, 0.358] | 0.437 [0.427, 0.451] | 5 | AMD EPYC 9V45 96-Core Processor |
| tslog | 2 | 848 / 846 | 658 (658) | 38.8 / 97.7 | 0.396 [0.393, 0.402] | 0.334 [0.330, 0.339] | 0.563 [0.508, 0.565] | 0.619 [0.596, 0.621] | 5 | Intel(R) Xeon(R) 6975P-C |
| tslog | 4 | 848 / 846 | 658 (658) | 30.8 / 78.8 | 0.390 [0.384, 0.398] | 0.356 [0.350, 0.361] | 0.546 [0.531, 0.566] | 0.589 [0.578, 0.605] | 5 | Intel(R) Xeon(R) 6975P-C |
| ufo | 2 | 723 / 706 | 519 (519) | 26.9 / 85.0 | 0.314 [0.303, 0.316] | 0.291 [0.283, 0.296] | 0.631 [0.595, 0.661] | 0.761 [0.713, 0.780] | 5 | AMD EPYC 9V74 80-Core Processor |
| ufo | 4 | 723 / 706 | 519 (519) | 16.9 / 56.5 | 0.300 [0.297, 0.307] | 0.289 [0.286, 0.295] | 0.460 [0.423, 0.471] | 0.561 [0.526, 0.583] | 5 | AMD EPYC 9V74 80-Core Processor |
| es-toolkit | 2 | 4320 / 4287 | 3167 (3164) | 259.6 / 963.1 | 0.272 [0.270, 0.273] | 0.226 [0.226, 0.229] | 0.156 [0.155, 0.161] | 0.181 [0.180, 0.186] | 3 | Intel(R) Xeon(R) 6975P-C |
| es-toolkit | 4 | 4320 / 4287 | 3167 (3157) | 245.9 / 751.8 | 0.326 [0.318, 0.335] | 0.297 [0.291, 0.301] | 0.110 [0.110, 0.110] | 0.143 [0.141, 0.145] | 3 | AMD EPYC 9V74 80-Core Processor |
| es-toolkit-no-globalthis | 2 | 4283 / 4250 | 3137 (3134) | 270.6 / 982.3 | 0.274 [0.273, 0.275] | 0.243 [0.243, 0.247] | 0.145 [0.145, 0.146] | 0.156 [0.156, 0.157] | 3 | AMD EPYC 9V45 96-Core Processor |
| es-toolkit-no-globalthis | 4 | 4283 / 4250 | 3137 (3128) | 180.7 / 593.5 | 0.308 [0.303, 0.314] | 0.274 [0.273, 0.274] | 0.115 [0.115, 0.116] | 0.125 [0.125, 0.125] | 3 | AMD EPYC 9V45 96-Core Processor |

- Wall <= 0.50x: met in 14 of 14 cells.
- CPU <= 0.80x: met in 14 of 14 cells.
- Memory (summed RSS) <= 0.80x: met in 14 of 14 cells.

## Linux arm64 (`ubuntu-24.04-arm`, 4 vCPUs)

| Project | Workers | Mutants O / S | Shared (same verdict) | Wall s O / S | Wall [95% CI] | CPU [95% CI] | Memory (Pss) [95% CI] | Memory (summed RSS) [95% CI] | n | CPU model |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| hookable | 2 | 339 / 336 | 219 (219) | 3.9 / 15.2 | 0.262 [0.248, 0.280] | 0.228 [0.221, 0.242] | 0.515 [0.498, 0.521] | 0.645 [0.627, 0.649] | 5 | Neoverse-V3 |
| hookable | 4 | 339 / 336 | 219 (219) | 3.5 / 12.8 | 0.271 [0.246, 0.277] | 0.237 [0.223, 0.243] | 0.420 [0.411, 0.430] | 0.541 [0.533, 0.548] | 5 | Neoverse-V3 |
| pathe | 2 | 498 / 484 | 388 (387) | 16.9 / 46.4 | 0.366 [0.363, 0.368] | 0.323 [0.322, 0.325] | 0.495 [0.458, 0.566] | 0.572 [0.556, 0.643] | 5 | Neoverse-N2 |
| pathe | 4 | 498 / 484 | 388 (387) | 12.9 / 37.5 | 0.344 [0.338, 0.347] | 0.335 [0.330, 0.336] | 0.390 [0.379, 0.456] | 0.487 [0.463, 0.519] | 5 | Neoverse-N2 |
| std-env | 2 | 99 / 100 | 91 (73) | 4.1 / 9.3 | 0.440 [0.403, 0.441] | 0.396 [0.394, 0.397] | 0.466 [0.456, 0.472] | 0.548 [0.546, 0.557] | 5 | Neoverse-N2 |
| std-env | 4 | 99 / 100 | 91 (73) | 2.9 / 7.8 | 0.380 [0.350, 0.383] | 0.358 [0.358, 0.361] | 0.351 [0.342, 0.363] | 0.445 [0.437, 0.446] | 5 | Neoverse-N2 |
| tslog | 2 | 848 / 846 | 658 (658) | 31.8 / 68.8 | 0.459 [0.458, 0.470] | 0.389 [0.388, 0.397] | 0.535 [0.494, 0.542] | 0.591 [0.561, 0.597] | 5 | Neoverse-V3 |
| tslog | 4 | 848 / 846 | 658 (658) | 25.5 / 53.5 | 0.478 [0.452, 0.498] | 0.425 [0.418, 0.445] | 0.551 [0.532, 0.573] | 0.595 [0.577, 0.612] | 5 | Neoverse-V3 |
| ufo | 2 | 723 / 706 | 519 (519) | 22.6 / 66.9 | 0.335 [0.332, 0.348] | 0.305 [0.304, 0.315] | 0.638 [0.633, 0.684] | 0.779 [0.723, 0.803] ? | 5 | Neoverse-N2 |
| ufo | 4 | 723 / 706 | 519 (517) | 16.0 / 51.3 | 0.314 [0.302, 0.946] ? | 0.293 [0.287, 1.003] ? | 0.477 [0.456, 0.490] | 0.586 [0.574, 0.610] | 5 | Neoverse-N2 |
| es-toolkit | 2 | 4320 / 4287 | 3167 (3164) | 212.7 / 737.8 | 0.289 [0.282, 0.292] | 0.233 [0.230, 0.240] | 0.169 [0.166, 0.178] | 0.192 [0.189, 0.201] | 3 | Neoverse-V3 |
| es-toolkit | 4 | 4320 / 4287 | 3167 (3159) | 239.7 / 728.3 | 0.330 [0.324, 0.331] | 0.290 [0.285, 0.291] | 0.146 [0.144, 0.151] | 0.179 [0.175, 0.182] | 3 | Neoverse-N2 |
| es-toolkit-no-globalthis | 2 | 4283 / 4250 | 3137 (3133) | 197.6 / 717.5 | 0.275 [0.267, 0.280] | 0.223 [0.218, 0.229] | 0.153 [0.152, 0.153] | 0.163 [0.162, 0.169] | 3 | Neoverse-V3 |
| es-toolkit-no-globalthis | 4 | 4283 / 4250 | 3137 (3129) | 225.6 / 753.9 | 0.300 [0.293, 0.312] | 0.269 [0.259, 0.278] | 0.111 [0.103, 0.118] | 0.120 [0.113, 0.128] | 3 | Neoverse-N2 |

- Wall <= 0.50x: met in 13 of 14 cells; inconclusive: ufo 4w.
- CPU <= 0.80x: met in 13 of 14 cells; inconclusive: ufo 4w.
- Memory (summed RSS) <= 0.80x: met in 13 of 14 cells; inconclusive: ufo 2w.

## macOS arm64 (`macos-15`, 3 CPUs)

| Project | Workers | Mutants O / S | Shared (same verdict) | Wall s O / S | Wall [95% CI] | CPU [95% CI] | Memory (summed RSS) [95% CI] | n | CPU model |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| hookable | 2 | 339 / 336 | 219 (219) | 4.7 / 17.7 | 0.270 [0.237, 0.274] | 0.225 [0.207, 0.227] | 0.594 [0.588, 0.612] | 5 | Apple M1 (Virtual) |
| pathe | 2 | 498 / 484 | 388 (387) | 17.9 / 57.2 | 0.336 [0.296, 0.399] | 0.293 [0.276, 0.333] | 0.533 [0.510, 0.547] | 5 | Apple M1 (Virtual) |
| std-env | 2 | 99 / 100 | 91 (73) | 4.3 / 9.6 | 0.453 [0.371, 0.573] ? | 0.401 [0.315, 0.450] | 0.492 [0.487, 0.505] | 5 | Apple M1 (Virtual) |
| tslog | 2 | 848 / 846 | 658 (658) | 45.5 / 105.2 | 0.457 [0.408, 0.488] | 0.378 [0.343, 0.410] | 0.638 [0.624, 0.762] | 5 | Apple M1 (Virtual) |
| ufo | 2 | 723 / 706 | 519 (519) | 22.2 / 64.4 | 0.308 [0.288, 0.353] | 0.265 [0.256, 0.295] | 0.741 [0.725, 0.754] | 5 | Apple M1 (Virtual) |
| es-toolkit | 2 | 4320 / 4287 | 3167 (3164) | 437.4 / 1163.1 | 0.348 [0.328, 0.403] | 0.307 [0.290, 0.360] | 0.426 [0.408, 0.480] | 3 | Apple M1 (Virtual) |
| es-toolkit-no-globalthis | 2 | 4283 / 4250 | 3137 (3128) | 386.0 / 1162.8 | 0.336 [0.332, 0.340] | 0.297 [0.294, 0.298] | 0.382 [0.309, 0.452] | 3 | Apple M1 (Virtual) |

- Wall <= 0.50x: met in 6 of 7 cells; inconclusive: std-env 2w.
- CPU <= 0.80x: met in 7 of 7 cells.
- Memory (summed RSS) <= 0.80x: met in 7 of 7 cells.

macOS has no Pss: its memory figure is summed RSS.

## colord-scale (Linux x64 only)

colord-scale was not rerun: this change does not touch it. Its numbers remain those of the
[2026-12-08 campaign](../2026-12-08-three-platforms/README.md#colord-scale-linux-x64-only): 206 mutants
from 20 declared production mutation files, with identical outcomes for both tools, 0.285/0.244 wall,
0.256/0.211 CPU and 0.700/0.548 summed RSS at 2 and 4 workers.

## Against 2026-12-08

| Platform | Wall met | CPU met | Summed RSS met |
| --- | --- | --- | --- |
| Linux x64 | 12/14 → 14/14 | 14/14 → 14/14 | 12/14 → 14/14 |
| Linux arm64 | 12/14 → 13/14 | 14/14 → 13/14 | 12/14 → 13/14 |
| macOS arm64 | 5/7 → 6/7 | 7/7 → 7/7 | 6/7 → 7/7 |

std-env now meets every goal on Linux: on Linux x64 its wall ratio fell from 0.569/0.643
(2 and 4 workers) to 0.400/0.367 and its summed RSS ratio from 0.877/1.068 to 0.547/0.437; on Linux
arm64 wall went from 0.528/0.543 to 0.440/0.380 and RSS from 0.867/1.060 to 0.548/0.445. On macOS its
2-worker RSS went from 0.839 to 0.492, while wall went from 0.507 to 0.453 and still straddles 0.50. The
arm64 CPU count lost one met cell to ufo at 4 workers, whose interval one outlier round widened to 0.293
[0.287, 1.003]: its point estimate is well below 0.80. ufo at 2 workers on arm64 also has a summed RSS
interval that just crosses 0.80 (0.779 [0.723, 0.803], up from 0.773 [0.755, 0.798]).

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
  used 0.30 to 0.63 of one core on linux-x64, 0.24 to 0.54 of one core on linux-arm64 and 0.07 to 0.14 of one core on macos-arm64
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
maps). colord-scale was not rerun, so this page has no colord-scale raw files; the
[2026-12-08 page](../2026-12-08-three-platforms/README.md) keeps them. `python3 summarize.py` regenerates
the tables above and `python3 charts.py` the charts.
