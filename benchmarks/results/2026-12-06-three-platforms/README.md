# Oximut against StrykerJS on three platforms (2026-12-06)

Superseded by [2026-12-08](../2026-12-08-three-platforms/README.md).

Oximut with its default flags against StrykerJS 10.1.1 (`coverageAnalysis: perTest`) with Vitest 5.1.2
and Node 26.3.1, on hosted GitHub runners. The product code measured is `main` at `8eb2958`. Since the
[2026-12-03 campaign](../2026-12-03-three-platforms/README.md) it gained #142 (macOS lane width), #143
(macOS fork and memory), #145 (test selection precision), #146 (hit limit for looping mutants), #147
(fewer resident helper processes) and #148 (worker fast exit).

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
| Multi-project, Linux x64 | <https://github.com/RuiCostafrg/oximut/actions/runs/47658590056> |
| Multi-project, Linux arm64 | <https://github.com/RuiCostafrg/oximut/actions/runs/47658594210> |
| Multi-project, macOS arm64 | <https://github.com/RuiCostafrg/oximut/actions/runs/47658598773> (tool limit raised to 3,600 s) |
| colord-scale, Linux x64, 2 workers | <https://github.com/RuiCostafrg/oximut/actions/runs/47670958127> |
| colord-scale, Linux x64, 4 workers | <https://github.com/RuiCostafrg/oximut/actions/runs/47658692843> |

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
| hookable | 2 | 339 / 336 | 219 (219) | 4.6 / 21.2 | 0.216 [0.214, 0.224] | 0.186 [0.181, 0.190] | 0.575 [0.549, 0.597] | 0.680 [0.676, 0.699] | 5 | Intel(R) Xeon(R) 6975P-C |
| hookable | 4 | 339 / 336 | 219 (219) | 4.9 / 20.2 | 0.237 [0.234, 0.248] | 0.214 [0.213, 0.220] | 0.442 [0.433, 0.454] | 0.553 [0.547, 0.563] | 5 | AMD EPYC 9V45 96-Core Processor |
| pathe | 2 | 498 / 484 | 388 (387) | 14.6 / 44.9 | 0.330 [0.324, 0.334] | 0.310 [0.308, 0.319] | 0.538 [0.521, 0.582] | 0.605 [0.590, 0.664] | 5 | AMD EPYC 9V45 96-Core Processor |
| pathe | 4 | 498 / 484 | 388 (387) | 11.1 / 38.5 | 0.288 [0.285, 0.288] | 0.281 [0.278, 0.283] | 0.436 [0.418, 0.438] | 0.532 [0.527, 0.538] | 5 | Intel(R) Xeon(R) 6975P-C |
| std-env | 2 | 99 / 100 | 91 (73) | 3.9 / 7.8 | 0.498 [0.469, 0.509] ? | 0.443 [0.439, 0.453] | 0.668 [0.660, 0.697] | **0.920 [0.912, 0.938]** | 5 | Intel(R) Xeon(R) 6975P-C |
| std-env | 4 | 99 / 100 | 91 (73) | 4.2 / 7.6 | **0.558 [0.551, 0.562]** | 0.522 [0.518, 0.524] | 0.771 [0.755, 0.777] | **1.128 [1.115, 1.134]** | 5 | Intel(R) Xeon(R) 6975P-C |
| tslog | 2 | 848 / 846 | 658 (658) | 38.4 / 97.7 | 0.392 [0.391, 0.397] | 0.329 [0.327, 0.332] | 0.655 [0.622, 0.660] | 0.699 [0.671, 0.704] | 5 | Intel(R) Xeon(R) 6975P-C |
| tslog | 4 | 848 / 846 | 658 (658) | 45.8 / 110.8 | 0.413 [0.410, 0.435] | 0.395 [0.390, 0.403] | 0.585 [0.568, 0.594] | 0.647 [0.608, 0.661] | 5 | AMD EPYC 7763 64-Core Processor |
| ufo | 2 | 723 / 706 | 519 (519) | 18.4 / 64.1 | 0.288 [0.282, 0.294] | 0.255 [0.251, 0.257] | 0.677 [0.636, 0.699] | 0.810 [0.776, 0.828] ? | 5 | INTEL(R) XEON(R) PLATINUM 8573C |
| ufo | 4 | 723 / 706 | 519 (519) | 23.2 / 78.9 | 0.294 [0.293, 0.314] | 0.284 [0.281, 0.300] | 0.510 [0.498, 0.523] | 0.616 [0.594, 0.634] | 5 | AMD EPYC 7763 64-Core Processor |
| es-toolkit | 2 | 4320 / 4287 | 3167 (3164) | 255.8 / 948.9 | 0.270 [0.267, 0.277] | 0.223 [0.220, 0.230] | 0.422 [0.420, 0.427] | 0.447 [0.444, 0.457] | 3 | Intel(R) Xeon(R) 6973P-C |
| es-toolkit | 4 | 4320 / 4287 | 3167 (3156) | 243.4 / 776.9 | 0.313 [0.310, 0.318] | 0.280 [0.276, 0.283] | 0.123 [0.114, 0.127] | 0.156 [0.149, 0.158] | 3 | AMD EPYC 9V74 80-Core Processor |
| es-toolkit-no-globalthis | 2 | 4283 / 4250 | 3137 (3133) | 252.5 / 980.5 | 0.258 [0.253, 0.259] | 0.213 [0.209, 0.213] | 0.469 [0.468, 0.469] | 0.487 [0.486, 0.490] | 3 | Intel(R) Xeon(R) 6975P-C |
| es-toolkit-no-globalthis | 4 | 4283 / 4250 | 3137 (3128) | 197.7 / 664.0 | 0.298 [0.289, 0.303] | 0.266 [0.257, 0.272] | 0.129 [0.129, 0.137] | 0.163 [0.160, 0.171] | 3 | AMD EPYC 9V45 96-Core Processor |

- Wall <= 0.50x: met in 12 of 14 cells; missed: std-env 4w; inconclusive: std-env 2w.
- CPU <= 0.80x: met in 14 of 14 cells.
- Memory (summed RSS) <= 0.80x: met in 11 of 14 cells; missed: std-env 2w, std-env 4w; inconclusive: ufo 2w.

## Linux arm64 (`ubuntu-24.04-arm`, 4 vCPUs)

| Project | Workers | Mutants O / S | Shared (same verdict) | Wall s O / S | Wall [95% CI] | CPU [95% CI] | Memory (Pss) [95% CI] | Memory (summed RSS) [95% CI] | n | CPU model |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| hookable | 2 | 339 / 336 | 219 (219) | 6.4 / 25.1 | 0.261 [0.246, 0.265] | 0.234 [0.225, 0.235] | 0.560 [0.543, 0.600] | 0.686 [0.673, 0.716] | 5 | Neoverse-N2 |
| hookable | 4 | 339 / 336 | 219 (219) | 4.7 / 18.7 | 0.253 [0.246, 0.273] | 0.216 [0.214, 0.218] | 0.463 [0.433, 0.467] | 0.572 [0.549, 0.576] | 5 | Neoverse-N2 |
| pathe | 2 | 498 / 484 | 388 (387) | 19.4 / 50.4 | 0.378 [0.372, 0.390] | 0.338 [0.329, 0.349] | 0.547 [0.539, 0.564] | 0.633 [0.625, 0.657] | 5 | Neoverse-N2 |
| pathe | 4 | 498 / 484 | 388 (387) | 12.7 / 37.0 | 0.341 [0.333, 0.350] | 0.333 [0.325, 0.339] | 0.439 [0.405, 0.503] | 0.539 [0.487, 0.564] | 5 | Neoverse-N2 |
| std-env | 2 | 99 / 100 | 91 (73) | 5.5 / 9.3 | **0.567 [0.554, 0.603]** | 0.548 [0.519, 0.553] | 0.689 [0.682, 0.705] | **0.921 [0.915, 0.931]** | 5 | Neoverse-N2 |
| std-env | 4 | 99 / 100 | 91 (73) | 4.5 / 7.7 | **0.577 [0.571, 0.641]** | 0.571 [0.548, 0.599] | 0.792 [0.785, 0.806] | **1.146 [1.137, 1.153]** | 5 | Neoverse-N2 |
| tslog | 2 | 848 / 846 | 658 (658) | 48.0 / 107.7 | 0.445 [0.426, 0.471] | 0.392 [0.376, 0.412] | 0.657 [0.607, 0.695] | 0.714 [0.665, 0.737] | 5 | Neoverse-N2 |
| tslog | 4 | 848 / 846 | 658 (658) | 23.5 / 51.5 | 0.456 [0.441, 0.464] | 0.403 [0.398, 0.407] | 0.627 [0.615, 0.655] | 0.655 [0.646, 0.680] | 5 | Neoverse-V3 |
| ufo | 2 | 723 / 706 | 519 (519) | 19.7 / 61.0 | 0.318 [0.318, 0.323] | 0.289 [0.282, 0.292] | 0.688 [0.672, 0.709] | **0.825 [0.810, 0.840]** | 5 | Neoverse-N2 |
| ufo | 4 | 723 / 706 | 519 (519) | 13.5 / 46.4 | 0.291 [0.285, 0.295] | 0.271 [0.268, 0.272] | 0.488 [0.481, 0.522] | 0.623 [0.596, 0.667] | 5 | Neoverse-N2 |
| es-toolkit | 2 | 4320 / 4287 | 3167 (3163) | 322.7 / 1132.3 | 0.286 [0.282, 0.287] | 0.250 [0.249, 0.252] | 0.457 [0.398, 0.459] | 0.471 [0.422, 0.474] | 3 | Neoverse-N2 |
| es-toolkit | 4 | 4320 / 4287 | 3167 (3158) | 139.7 / 477.1 | 0.293 [0.286, 0.408] | 0.237 [0.231, 0.332] | 0.168 [0.135, 0.228] | 0.201 [0.168, 0.247] | 3 | Neoverse-V3 |
| es-toolkit-no-globalthis | 2 | 4283 / 4250 | 3137 (3134) | 313.5 / 1124.2 | 0.278 [0.272, 0.330] | 0.241 [0.236, 0.290] | 0.454 [0.449, 0.457] | 0.469 [0.468, 0.488] | 3 | Neoverse-N2 |
| es-toolkit-no-globalthis | 4 | 4283 / 4250 | 3137 (3128) | 211.2 / 731.9 | 0.286 [0.284, 0.290] | 0.249 [0.248, 0.255] | 0.136 [0.129, 0.137] | 0.169 [0.160, 0.170] | 3 | Neoverse-N2 |

- Wall <= 0.50x: met in 12 of 14 cells; missed: std-env 2w, std-env 4w.
- CPU <= 0.80x: met in 14 of 14 cells.
- Memory (summed RSS) <= 0.80x: met in 11 of 14 cells; missed: std-env 2w, std-env 4w, ufo 2w.

## macOS arm64 (`macos-15`, 3 CPUs)

| Project | Workers | Mutants O / S | Shared (same verdict) | Wall s O / S | Wall [95% CI] | CPU [95% CI] | Memory (summed RSS) [95% CI] | n | CPU model |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| hookable | 2 | 339 / 336 | 219 (219) | 7.7 / 26.7 | 0.299 [0.233, 0.381] | 0.223 [0.204, 0.278] | 0.687 [0.684, 0.711] | 5 | Apple M1 (Virtual) |
| pathe | 2 | 498 / 484 | 388 (387) | 13.9 / 37.1 | 0.357 [0.338, 0.384] | 0.307 [0.295, 0.328] | 0.688 [0.684, 0.743] | 5 | Apple M1 (Virtual) |
| std-env | 2 | 99 / 100 | 91 (73) | 4.3 / 8.6 | 0.667 [0.437, 0.670] ? | 0.553 [0.411, 0.598] | **0.923 [0.919, 0.929]** | 5 | Apple M1 (Virtual) |
| tslog | 2 | 848 / 846 | 658 (658) | 40.3 / 90.7 | 0.441 [0.400, 0.510] ? | 0.365 [0.341, 0.420] | 0.826 [0.748, 0.866] ? | 5 | Apple M1 (Virtual) |
| ufo | 2 | 723 / 706 | 519 (519) | 22.0 / 70.6 | 0.304 [0.294, 0.364] | 0.269 [0.261, 0.307] | **0.879 [0.852, 0.950]** | 5 | Apple M1 (Virtual) |
| es-toolkit | 2 | 4320 / 4287 | 3167 (3164) | 382.1 / 1205.2 | 0.331 [0.317, 0.337] | 0.286 [0.279, 0.300] | 0.819 [0.636, 0.843] ? | 3 | Apple M1 (Virtual) |
| es-toolkit-no-globalthis | 2 | 4283 / 4250 | 3137 (3134) | 424.3 / 1296.7 | 0.329 [0.327, 0.390] | 0.285 [0.284, 0.337] | **0.882 [0.870, 0.900]** | 3 | Apple M1 (Virtual) |

- Wall <= 0.50x: met in 5 of 7 cells; inconclusive: std-env 2w, tslog 2w.
- CPU <= 0.80x: met in 7 of 7 cells.
- Memory (summed RSS) <= 0.80x: met in 2 of 7 cells; missed: std-env 2w, ufo 2w, es-toolkit-no-globalthis 2w; inconclusive: tslog 2w, es-toolkit 2w.

macOS has no Pss: its memory figure is summed RSS. es-toolkit and es-toolkit-no-globalthis, which did not finish within the tool limit on 2026-12-03, completed every round.

## colord-scale (Linux x64 only)

206 mutants. Both tools ran the identical mutant set with identical outcomes, and the correctness and
build-integrity gates passed; 5 measured rounds after 1 warmup. Memory is summed RSS (this harness has no
Pss figure).

| Workers | Wall [95% CI] | CPU [95% CI] | Memory (summed RSS) [95% CI] |
| --- | --- | --- | --- |
| 2 | 0.277 [0.268, 0.280] | 0.251 [0.242, 0.252] | 0.709 [0.700, 0.713] |
| 4 | 0.246 [0.242, 0.252] | 0.214 [0.212, 0.217] | 0.612 [0.577, 0.635] |

## Against 2026-12-03

| Platform | Wall met | CPU met | Summed RSS met |
| --- | --- | --- | --- |
| Linux x64 | 4/14 → 12/14 | 14/14 → 14/14 | 8/14 → 11/14 |
| Linux arm64 | 4/14 → 12/14 | 14/14 → 14/14 | 7/14 → 11/14 |
| macOS arm64 | 0/5 → 5/7 | 5/5 → 7/7 | 0/5 → 2/7 |

The two campaigns ran on different days and runners, so cell-to-cell differences carry runner variance;
the per-change effects are the paired measurements in each PR.

## Validation

* Every cell listed has status `ok`: no failed, timed-out or discarded measured run.
* The tools do **not** generate the same mutants. Counts differ by at most 3% per project, and only the
  "shared" column is the same edit in both; wall and CPU ratios compare each tool's full run of its own set.
* `std-env`: Stryker reports 20 of 100 mutants as `RuntimeError` (an error outside a test run) and runs no
  test for them; Oximut kills 18 of those. It has one test file, and 82 of Oximut's 99 mutants need the whole
  suite because they are evaluated at module load. So std-env compares unequal amounts of work.
* es-toolkit moves 1 to 4 mutants between killed, survived and no-coverage from round to round in both
  tools: `src/array/sampleSize.ts` and `shuffle.ts` use `Math.random`.
* `es-toolkit-no-globalthis` is the es-toolkit scope minus two sources, so the two rows are not
  independent evidence.

## Measurement caveats

* **The harness is not free.** It scans the process tree every 20 ms; its own CPU (`harness_cpu_seconds`)
  used 0.28 to 0.61 of one core on linux-x64, 0.30 to 0.58 of one core on linux-arm64 and 0.06 to 0.15 of one core on macos-arm64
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
