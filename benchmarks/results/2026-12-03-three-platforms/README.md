# Oximut against StrykerJS on three platforms (2026-12-03)

Oximut with its default flags against StrykerJS 10.1.1 (`coverageAnalysis: perTest`) with Vitest 5.1.1
and Node 26.3.1, on hosted GitHub runners. The product code measured is `main` at `96afdef`, whose
`crates/` and `packages/` are unchanged since `v1.1.0`; the multi-project runs use the harness commit
`c0f9ad2`, which changes only the benchmark scripts.

Goal: Oximut / Stryker ratios of wall time <= 0.50, CPU time <= 0.80 and memory <= 0.80.

How to read the tables: a ratio below 1 means Oximut is faster or cheaper. The interval is the paired
percentile bootstrap of `benchmarks/targets.py`; with 5 rounds (3 for es-toolkit) it is close to the
min-max range. **Bold**: the whole interval is above the target (missed). A trailing `?`: the interval
straddles the target (inconclusive). Otherwise the target is met.

## Runs

| Evidence | Run |
| --- | --- |
| Multi-project, Linux x64 | <https://github.com/RuiCostafrg/oximut/actions/runs/47154909137> |
| Multi-project, Linux arm64 | <https://github.com/RuiCostafrg/oximut/actions/runs/47154920311> |
| Multi-project, macOS arm64 | <https://github.com/RuiCostafrg/oximut/actions/runs/47154930064>; pathe 2w: <https://github.com/RuiCostafrg/oximut/actions/runs/47187857489> |
| colord-scale, Linux x64, 2 workers | <https://github.com/RuiCostafrg/oximut/actions/runs/47155065823> |
| colord-scale, Linux x64, 4 workers | <https://github.com/RuiCostafrg/oximut/actions/runs/47155055238> |

Multi-project settings are the workflow defaults: matched operator scope, 2 and 4 workers, 1 warmup,
5 measured rounds (3 for es-toolkit). Each cell is the full mutation run of one project at one worker
count, with no cache, on its own runner. Method: [multi-project benchmark](../../../docs/multi-project-benchmark.md).

## Memory metrics

* **Pss** (Linux only) divides each shared page among the processes that map it.
* **Summed RSS** counts a page shared by forked workers once per process. It is the only figure on
  macOS, and the metric [docs/benchmarks.md](../../../docs/benchmarks.md) names for the memory target.

A macOS RSS ratio must not be compared with a Linux Pss ratio. Both Linux figures are shown; the
memory verdict differs between them.

## Linux x64 (`ubuntu-24.04`, 4 vCPUs)

| Project | Workers | Mutants O / S | Shared (same verdict) | Wall s O / S | Wall [95% CI] | CPU [95% CI] | Memory (Pss) [95% CI] | Memory (summed RSS) [95% CI] | n | CPU model |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| hookable | 2 | 339 / 336 | 219 (219) | 5.1 / 19.9 | 0.256 [0.253, 0.257] | 0.219 [0.218, 0.221] | 0.698 [0.639, 0.702] | **0.964 [0.859, 0.969]** | 5 | Intel(R) Xeon(R) 6975P-C |
| hookable | 4 | 339 / 336 | 219 (219) | 4.6 / 18.4 | 0.252 [0.249, 0.253] | 0.207 [0.206, 0.207] | 0.501 [0.492, 0.520] | 0.687 [0.648, 0.705] | 5 | Intel(R) Xeon(R) 6975P-C |
| pathe | 2 | 498 / 484 | 388 (387) | 24.2 / 46.0 | **0.525 [0.520, 0.540]** | 0.458 [0.447, 0.467] | 0.641 [0.629, 0.642] | 0.780 [0.759, 0.787] | 5 | Intel(R) Xeon(R) 6975P-C |
| pathe | 4 | 498 / 484 | 388 (387) | 20.0 / 39.9 | 0.501 [0.484, 0.509] ? | 0.498 [0.480, 0.507] | 0.450 [0.445, 0.476] | 0.568 [0.564, 0.585] | 5 | Intel(R) Xeon(R) 6975P-C |
| std-env | 2 | 99 / 100 | 91 (73) | 4.0 / 7.9 | 0.515 [0.484, 0.523] ? | 0.456 [0.439, 0.460] | 0.690 [0.679, 0.695] | **0.931 [0.921, 0.935]** | 5 | Intel(R) Xeon(R) 6975P-C |
| std-env | 4 | 99 / 100 | 91 (73) | 3.7 / 7.0 | 0.521 [0.493, 0.535] ? | 0.506 [0.502, 0.511] | 0.786 [0.778, 0.807] ? | **1.122 [1.114, 1.138]** | 5 | Intel(R) Xeon(R) 6975P-C |
| tslog | 2 | 848 / 846 | 658 (658) | 47.0 / 95.4 | 0.487 [0.473, 0.507] ? | 0.431 [0.418, 0.451] | 0.718 [0.706, 0.742] | **0.916 [0.894, 0.925]** | 5 | AMD EPYC 9V45 96-Core Processor |
| tslog | 4 | 848 / 846 | 658 (658) | 42.1 / 77.0 | **0.544 [0.533, 0.579]** | 0.474 [0.467, 0.506] | 0.704 [0.698, 0.727] | **0.830 [0.808, 0.845]** | 5 | AMD EPYC 9V45 96-Core Processor |
| ufo | 2 | 723 / 706 | 519 (519) | 25.8 / 78.7 | 0.328 [0.326, 0.336] | 0.292 [0.290, 0.300] | 0.759 [0.745, 0.791] | **1.041 [1.032, 1.064]** | 5 | INTEL(R) XEON(R) PLATINUM 8573C |
| ufo | 4 | 723 / 706 | 519 (519) | 16.8 / 50.8 | 0.326 [0.319, 0.345] | 0.304 [0.299, 0.322] | 0.556 [0.555, 0.587] | 0.760 [0.691, 0.780] | 5 | AMD EPYC 9V45 96-Core Processor |
| es-toolkit | 2 | 4320 / 4287 | 3167 (3164) | 481.3 / 963.3 | 0.500 [0.498, 0.500] ? | 0.394 [0.391, 0.395] | 0.444 [0.439, 0.458] | 0.468 [0.464, 0.482] | 3 | Intel(R) Xeon(R) 6975P-C |
| es-toolkit | 4 | 4320 / 4287 | 3167 (3158) | 596.0 / 1006.5 | **0.578 [0.572, 0.597]** | 0.495 [0.495, 0.518] | 0.280 [0.261, 0.295] | 0.316 [0.295, 0.332] | 3 | AMD EPYC 7763 64-Core Processor |
| es-toolkit-no-globalthis | 2 | 4283 / 4250 | 3137 (3134) | 459.0 / 920.8 | 0.496 [0.495, 0.503] ? | 0.404 [0.400, 0.412] | 0.413 [0.412, 0.424] | 0.438 [0.437, 0.448] | 3 | AMD EPYC 9V45 96-Core Processor |
| es-toolkit-no-globalthis | 4 | 4283 / 4250 | 3137 (3128) | 365.5 / 666.9 | **0.551 [0.536, 0.552]** | 0.448 [0.441, 0.452] | 0.250 [0.246, 0.250] | 0.284 [0.280, 0.285] | 3 | Intel(R) Xeon(R) 6975P-C |

- Wall <= 0.50x: met in 4 of 14 cells; missed: pathe 2w, tslog 4w, es-toolkit 4w, es-toolkit-no-globalthis 4w; inconclusive: pathe 4w, std-env 2w, std-env 4w, tslog 2w, es-toolkit 2w, es-toolkit-no-globalthis 2w.
- CPU <= 0.80x: met in 14 of 14 cells.
- Memory (Pss) <= 0.80x: met in 13 of 14 cells; inconclusive: std-env 4w.
- Memory (summed RSS) <= 0.80x: met in 8 of 14 cells; missed: hookable 2w, std-env 2w, std-env 4w, tslog 2w, tslog 4w, ufo 2w.

## Linux arm64 (`ubuntu-24.04-arm`, 4 vCPUs)

| Project | Workers | Mutants O / S | Shared (same verdict) | Wall s O / S | Wall [95% CI] | CPU [95% CI] | Memory (Pss) [95% CI] | Memory (summed RSS) [95% CI] | n | CPU model |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| hookable | 2 | 339 / 336 | 219 (219) | 6.7 / 23.9 | 0.278 [0.274, 0.279] | 0.251 [0.249, 0.252] | 0.666 [0.658, 0.683] | **0.943 [0.881, 0.961]** | 5 | Neoverse-N2 |
| hookable | 4 | 339 / 336 | 219 (219) | 5.6 / 19.5 | 0.292 [0.281, 0.293] | 0.252 [0.248, 0.253] | 0.509 [0.493, 0.519] | 0.697 [0.657, 0.706] | 5 | Neoverse-N2 |
| pathe | 2 | 498 / 484 | 388 (387) | 32.2 / 51.6 | **0.623 [0.611, 0.633]** | 0.562 [0.548, 0.570] | 0.666 [0.649, 0.682] | **0.815 [0.800, 0.831]** | 5 | Neoverse-N2 |
| pathe | 4 | 498 / 484 | 388 (387) | 22.9 / 40.8 | **0.561 [0.551, 0.571]** | 0.559 [0.545, 0.568] | 0.447 [0.428, 0.458] | 0.562 [0.547, 0.569] | 5 | Neoverse-N2 |
| std-env | 2 | 99 / 100 | 91 (73) | 6.0 / 9.5 | **0.628 [0.617, 0.758]** | 0.569 [0.564, 0.596] | 0.710 [0.705, 0.714] | **0.946 [0.939, 0.950]** | 5 | Neoverse-N2 |
| std-env | 4 | 99 / 100 | 91 (73) | 4.9 / 7.5 | **0.670 [0.599, 0.673]** | 0.617 [0.581, 0.633] | 0.801 [0.790, 0.818] ? | **1.131 [1.119, 1.145]** | 5 | Neoverse-N2 |
| tslog | 2 | 848 / 846 | 658 (658) | 55.2 / 109.5 | 0.506 [0.494, 0.526] ? | 0.444 [0.434, 0.464] | 0.755 [0.731, 0.763] | **0.960 [0.944, 0.977]** | 5 | Neoverse-N2 |
| tslog | 4 | 848 / 846 | 658 (658) | 42.0 / 78.4 | **0.533 [0.519, 0.580]** | 0.465 [0.454, 0.502] | 0.731 [0.665, 0.748] | 0.848 [0.796, 0.857] ? | 5 | Neoverse-N2 |
| ufo | 2 | 723 / 706 | 519 (519) | 25.1 / 68.8 | 0.366 [0.363, 0.369] | 0.335 [0.331, 0.340] | 0.813 [0.753, 0.815] ? | **1.041 [1.006, 1.067]** | 5 | Neoverse-N2 |
| ufo | 4 | 723 / 706 | 519 (519) | 17.2 / 51.4 | 0.341 [0.334, 0.345] | 0.314 [0.308, 0.319] | 0.562 [0.553, 0.597] | 0.753 [0.735, 0.779] | 5 | Neoverse-N2 |
| es-toolkit | 2 | 4320 / 4287 | 3167 (3164) | 573.4 / 1086.7 | **0.528 [0.522, 0.537]** | 0.434 [0.432, 0.443] | 0.511 [0.449, 0.529] | 0.536 [0.472, 0.551] | 3 | Neoverse-N2 |
| es-toolkit | 4 | 4320 / 4287 | 3167 (3159) | 444.4 / 753.9 | **0.590 [0.588, 0.598]** | 0.491 [0.489, 0.493] | 0.230 [0.223, 0.243] | 0.261 [0.261, 0.283] | 3 | Neoverse-N2 |
| es-toolkit-no-globalthis | 2 | 4283 / 4250 | 3137 (3134) | 567.9 / 1091.1 | **0.510 [0.508, 0.520]** | 0.423 [0.421, 0.429] | 0.406 [0.402, 0.406] | 0.431 [0.426, 0.436] | 3 | Neoverse-N2 |
| es-toolkit-no-globalthis | 4 | 4283 / 4250 | 3137 (3133) | 415.0 / 719.3 | **0.577 [0.568, 0.589]** | 0.480 [0.474, 0.485] | 0.212 [0.211, 0.212] | 0.252 [0.243, 0.253] | 3 | Neoverse-N2 |

- Wall <= 0.50x: met in 4 of 14 cells; missed: pathe 2w, pathe 4w, std-env 2w, std-env 4w, tslog 4w, es-toolkit 2w, es-toolkit 4w, es-toolkit-no-globalthis 2w, es-toolkit-no-globalthis 4w; inconclusive: tslog 2w.
- CPU <= 0.80x: met in 14 of 14 cells.
- Memory (Pss) <= 0.80x: met in 12 of 14 cells; inconclusive: std-env 4w, ufo 2w.
- Memory (summed RSS) <= 0.80x: met in 7 of 14 cells; missed: hookable 2w, pathe 2w, std-env 2w, std-env 4w, tslog 2w, ufo 2w; inconclusive: tslog 4w.

## macOS arm64 (`macos-15`, 3 CPUs)

| Project | Workers | Mutants O / S | Shared (same verdict) | Wall s O / S | Wall [95% CI] | CPU [95% CI] | Memory (summed RSS) [95% CI] | n | CPU model |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| hookable | 2 | 339 / 336 | 219 (219) | 13.3 / 30.0 | 0.423 [0.375, 0.559] ? | 0.314 [0.309, 0.340] | **0.953 [0.950, 0.968]** | 5 | Apple M1 (Virtual) |
| pathe | 2 | 498 / 484 | 388 (387) | 49.2 / 65.8 | **0.747 [0.644, 0.845]** | 0.580 [0.532, 0.662] | **0.845 [0.838, 0.911]** | 5 | Apple M1 (Virtual) |
| std-env | 2 | 99 / 100 | 91 (73) | 6.4 / 9.2 | **0.691 [0.612, 0.843]** | 0.577 [0.542, 0.736] | **0.943 [0.922, 0.948]** | 5 | Apple M1 (Virtual) |
| tslog | 2 | 848 / 846 | 658 (658) | 65.9 / 114.1 | **0.634 [0.545, 0.682]** | 0.506 [0.454, 0.574] | **1.237 [1.151, 1.265]** | 5 | Apple M1 (Virtual) |
| ufo | 2 | 723 / 706 | 519 (519) | 25.7 / 47.6 | **0.541 [0.514, 0.626]** | 0.372 [0.366, 0.427] | **1.148 [1.139, 1.176]** | 5 | Apple M1 (Virtual) |

- Wall <= 0.50x: met in 0 of 5 cells; missed: pathe 2w, std-env 2w, tslog 2w, ufo 2w; inconclusive: hookable 2w.
- CPU <= 0.80x: met in 5 of 5 cells.
- Memory (summed RSS) <= 0.80x: met in 0 of 5 cells; missed: hookable 2w, pathe 2w, std-env 2w, tslog 2w, ufo 2w.

Not measured: es-toolkit 2w and es-toolkit-no-globalthis 2w. Oximut's first round hit the harness's 1,800 s
tool limit in both and was killed. For es-toolkit-no-globalthis it had already written its report for all 4,283
mutants (6 infrastructure errors in `src/util/serialize.ts`), so the process did not exit after finishing;
for es-toolkit no report was written. The cause is under investigation.

## colord-scale (Linux x64 only)

206 mutants. Both tools ran the identical mutant set with identical outcomes (202 killed, 4 survived)
and the correctness and build-integrity gates passed; 5 measured rounds after 1 warmup. Memory is
summed RSS (this harness has no Pss figure).

| Workers | Wall [95% CI] | CPU [95% CI] | Memory (summed RSS) [95% CI] | CPU model |
| --- | --- | --- | --- | --- |
| 2 | 0.325 [0.322, 0.332] | 0.290 [0.286, 0.294] | 0.812 [0.795, 0.822] ? | AMD EPYC 9V74 |
| 4 | 0.326 [0.324, 0.335] | 0.283 [0.281, 0.288] | 0.639 [0.628, 0.641] | Intel Xeon Platinum 8573C |

## Validation

* Every cell listed has status `ok`: no failed, timed-out or discarded measured run. Skipped, cancelled
  and missing cells are named under their platform.
* Every Oximut run reports `zygote=on` with precollected templates and rolling lanes, with no admission
  pause, on all three platforms.
* The tools do **not** generate the same mutants. Counts differ by at most 3% per project, and only the
  "shared" column is the same edit in both; wall and CPU ratios compare each tool's full run of its own set.
* `std-env`: Stryker reports 20 of 100 mutants as `RuntimeError` (an error outside a test run), 18 of
  which Oximut kills. Oximut's test selection falls back to the whole suite for 82 of its 99 mutants.
* A few shared mutants are classified differently elsewhere (see the "shared" column), and es-toolkit
  moves 1 or 2 mutants between killed, survived and no-coverage from round to round in both tools.
* `es-toolkit-no-globalthis` is the es-toolkit scope minus two sources, so the two rows are not
  independent evidence.

## Measurement caveats

* **The harness is not free.** The harness scans the process tree every 20 ms; its harness overhead
  (`harness_cpu_seconds`: the measuring Python process, including sampling, pipe handling and cleanup)
  used 0.29 to 0.68 of one core on linux-x64, 0.36 to 0.63 of one core on linux-arm64, 0.06 to 0.11 of
  one core on macos-arm64 while a tool ran (both tools, same sampler). On Linux that competes with the
  measured run for the 4 vCPUs. Its effect on the ratios was not measured.
* **CPU accounting.** CPU is `wait4` rusage of the whole tree. On Linux the harness is a subreaper and
  the CPU that reached it through adopted orphans was 0 in every Oximut and Stryker run recorded with this
  harness (some plain Vitest reference runs, which enter no ratio, had up to 3%). macOS
  has no subreaper, so an orphan's CPU would be lost; the two timed-out macOS es-toolkit Oximut runs
  (killed by the harness timeout) recorded `orphaned_process_count` 1, while every completed macOS cell
  recorded 0. A detached process that lives and loses its parent between two samples would not be seen.
* **macOS** has 3 CPUs, so 4 workers is recorded as skipped and only 2 workers are measured. Its
  intervals are much wider than Linux ones, and 2 of 3 CPUs busy plus the harness is a tighter machine.
* **Runners differ.** GitHub assigns different CPU models to different x64 cells; compare ratios within
  a row, not seconds across rows.
* One campaign per platform, on one day. This is evidence about these projects on these runners.

## Raw files

`linux-x64/`, `linux-arm64/`, `macos-arm64/`: `summary.json` and `summary.md` (the workflow's report,
rebuilt from the downloaded cells) and `rounds.json` (every run of every cell, without per-mutant outcome
maps). `colord-scale/2w`, `colord-scale/4w`: the campaign `summary.json` and `build-metadata.json`.
`python3 summarize.py` regenerates the tables above.
