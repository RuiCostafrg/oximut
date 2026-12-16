# Oximut against StrykerJS on three platforms (2026-12-13)

Oximut with its default flags against StrykerJS 10.1.1 (`coverageAnalysis: perTest`) with Vitest 5.1.2
and Node 26.3.1, on hosted GitHub runners. The product code measured is `main` at `4afecc9`: release
2.0.0 plus two unreleased changes. Since the
[2026-12-10 campaign](../2026-12-10-three-platforms/README.md) it gained:

* #164 (in 2.0.0): the original suite no longer runs before the instrumented one by default.
* #166: after a mutant's first failing test, a lane stops importing the mutant's remaining test files.
* #167: the coverage run also validates the module groups it contains, so large projects need fewer
  baseline runs.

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
| Multi-project, Linux x64 | <https://github.com/RuiCostafrg/oximut/actions/runs/49130829889> |
| Multi-project, Linux arm64 | <https://github.com/RuiCostafrg/oximut/actions/runs/49130836580> |
| Multi-project, macOS arm64 | <https://github.com/RuiCostafrg/oximut/actions/runs/49130842673> (2 workers, tool limit raised to 3,600 s) |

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
| hookable | 2 | 339 / 336 | 219 (219) | 7.6 / 32.6 | 0.233 [0.228, 0.235] | 0.213 [0.210, 0.214] | 0.489 [0.472, 0.502] | 0.644 [0.608, 0.653] | 5 | AMD EPYC 7763 64-Core Processor |
| hookable | 4 | 339 / 336 | 219 (219) | 6.3 / 28.3 | 0.224 [0.221, 0.235] | 0.208 [0.207, 0.213] | 0.421 [0.405, 0.428] | 0.539 [0.525, 0.545] | 5 | AMD EPYC 7763 64-Core Processor |
| pathe | 2 | 498 / 484 | 388 (387) | 12.8 / 42.4 | 0.301 [0.299, 0.302] | 0.257 [0.255, 0.258] | 0.474 [0.448, 0.525] | 0.551 [0.542, 0.598] | 5 | Intel(R) Xeon(R) 6975P-C |
| pathe | 4 | 498 / 484 | 388 (387) | 10.8 / 38.3 | 0.282 [0.278, 0.289] | 0.277 [0.273, 0.283] | 0.441 [0.412, 0.445] | 0.515 [0.482, 0.537] | 5 | Intel(R) Xeon(R) 6975P-C |
| std-env | 2 | 99 / 100 | 91 (73) | 2.7 / 7.4 | 0.355 [0.347, 0.363] | 0.305 [0.303, 0.308] | 0.453 [0.448, 0.458] | 0.546 [0.541, 0.561] | 5 | Intel(R) Xeon(R) 6975P-C |
| std-env | 4 | 99 / 100 | 91 (73) | 2.3 / 7.0 | 0.322 [0.318, 0.332] | 0.304 [0.302, 0.308] | 0.342 [0.338, 0.353] | 0.433 [0.431, 0.446] | 5 | Intel(R) Xeon(R) 6975P-C |
| tslog | 2 | 848 / 846 | 658 (658) | 54.8 / 144.3 | 0.380 [0.377, 0.387] | 0.340 [0.334, 0.346] | 0.596 [0.562, 0.618] | 0.667 [0.651, 0.734] | 5 | AMD EPYC 7763 64-Core Processor |
| tslog | 4 | 848 / 846 | 658 (658) | 28.7 / 75.0 | 0.379 [0.372, 0.386] | 0.336 [0.331, 0.340] | 0.561 [0.527, 0.572] | 0.601 [0.577, 0.610] | 5 | Intel(R) Xeon(R) 6975P-C |
| ufo | 2 | 723 / 706 | 519 (519) | 13.8 / 56.8 | 0.243 [0.242, 0.247] | 0.209 [0.208, 0.214] | 0.590 [0.574, 0.600] | 0.729 [0.695, 0.742] | 5 | Intel(R) Xeon(R) 6975P-C |
| ufo | 4 | 723 / 706 | 519 (519) | 11.5 / 51.4 | 0.222 [0.220, 0.227] | 0.202 [0.200, 0.205] | 0.412 [0.407, 0.451] | 0.523 [0.495, 0.577] | 5 | Intel(R) Xeon(R) 6975P-C |
| es-toolkit | 2 | 4320 / 4287 | 3167 (3164) | 200.2 / 963.1 | 0.206 [0.199, 0.208] | 0.163 [0.155, 0.164] | 0.162 [0.159, 0.162] | 0.187 [0.184, 0.187] | 3 | Intel(R) Xeon(R) 6975P-C |
| es-toolkit | 4 | 4320 / 4287 | 3167 (3158) | 197.8 / 790.7 | 0.250 [0.245, 0.255] | 0.210 [0.206, 0.216] | 0.109 [0.107, 0.111] | 0.142 [0.141, 0.145] | 3 | AMD EPYC 9V74 80-Core Processor |
| es-toolkit-no-globalthis | 2 | 4283 / 4250 | 3137 (3134) | 184.2 / 955.2 | 0.191 [0.186, 0.197] | 0.151 [0.146, 0.155] | 0.144 [0.139, 0.148] | 0.155 [0.150, 0.160] | 3 | Intel(R) Xeon(R) 6975P-C |
| es-toolkit-no-globalthis | 4 | 4283 / 4250 | 3137 (3128) | 132.4 / 632.1 | 0.210 [0.209, 0.210] | 0.168 [0.168, 0.169] | 0.102 [0.095, 0.111] | 0.116 [0.106, 0.121] | 3 | Intel(R) Xeon(R) 6975P-C |

- Wall <= 0.50x: met in 14 of 14 cells.
- CPU <= 0.80x: met in 14 of 14 cells.
- Memory (summed RSS) <= 0.80x: met in 14 of 14 cells.

## Linux arm64 (`ubuntu-24.04-arm`, 4 vCPUs)

| Project | Workers | Mutants O / S | Shared (same verdict) | Wall s O / S | Wall [95% CI] | CPU [95% CI] | Memory (Pss) [95% CI] | Memory (summed RSS) [95% CI] | n | CPU model |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| hookable | 2 | 339 / 336 | 219 (219) | 6.1 / 24.8 | 0.253 [0.235, 0.258] | 0.225 [0.209, 0.230] | 0.525 [0.505, 0.541] | 0.652 [0.640, 0.663] | 5 | Neoverse-N2 |
| hookable | 4 | 339 / 336 | 219 (219) | 4.4 / 18.9 | 0.239 [0.229, 0.247] | 0.209 [0.207, 0.217] | 0.417 [0.409, 0.426] | 0.536 [0.532, 0.545] | 5 | Neoverse-N2 |
| pathe | 2 | 498 / 484 | 388 (387) | 19.1 / 51.9 | 0.370 [0.368, 0.376] | 0.332 [0.328, 0.340] | 0.479 [0.451, 0.491] | 0.566 [0.531, 0.582] | 5 | Neoverse-N2 |
| pathe | 4 | 498 / 484 | 388 (387) | 9.4 / 25.6 | 0.373 [0.359, 0.388] | 0.369 [0.360, 0.379] | 0.421 [0.417, 0.423] | 0.518 [0.514, 0.524] | 5 | Neoverse-V3 |
| std-env | 2 | 99 / 100 | 91 (73) | 2.3 / 5.9 | 0.388 [0.365, 0.409] | 0.349 [0.341, 0.358] | 0.450 [0.436, 0.460] | 0.531 [0.523, 0.538] | 5 | Neoverse-V3 |
| std-env | 4 | 99 / 100 | 91 (73) | 2.9 / 7.9 | 0.365 [0.339, 0.377] | 0.352 [0.349, 0.370] | 0.361 [0.340, 0.362] | 0.444 [0.435, 0.452] | 5 | Neoverse-N2 |
| tslog | 2 | 848 / 846 | 658 (658) | 44.4 / 104.4 | 0.425 [0.416, 0.442] | 0.374 [0.366, 0.386] | 0.591 [0.576, 0.592] | 0.645 [0.631, 0.646] | 5 | Neoverse-N2 |
| tslog | 4 | 848 / 846 | 658 (658) | 32.9 / 75.9 | 0.433 [0.428, 0.434] | 0.387 [0.384, 0.398] | 0.582 [0.554, 0.589] | 0.620 [0.599, 0.627] | 5 | Neoverse-N2 |
| ufo | 2 | 723 / 706 | 519 (519) | 11.7 / 41.5 | 0.284 [0.268, 0.287] | 0.248 [0.235, 0.250] | 0.601 [0.573, 0.618] | 0.728 [0.713, 0.739] | 5 | Neoverse-V3 |
| ufo | 4 | 723 / 706 | 519 (519) | 13.6 / 51.2 | 0.269 [0.262, 0.277] | 0.249 [0.242, 0.255] | 0.409 [0.406, 0.427] | 0.540 [0.533, 0.545] | 5 | Neoverse-N2 |
| es-toolkit | 2 | 4320 / 4287 | 3167 (3163) | 162.3 / 743.7 | 0.218 [0.211, 0.221] | 0.168 [0.161, 0.170] | 0.170 [0.167, 0.175] | 0.193 [0.190, 0.198] | 3 | Neoverse-V3 |
| es-toolkit | 4 | 4320 / 4287 | 3167 (3159) | 194.0 / 800.8 | 0.248 [0.241, 0.249] | 0.203 [0.192, 0.203] | 0.143 [0.139, 0.149] | 0.174 [0.172, 0.177] | 3 | Neoverse-N2 |
| es-toolkit-no-globalthis | 2 | 4283 / 4250 | 3137 (3134) | 224.1 / 1137.8 | 0.200 [0.196, 0.209] | 0.169 [0.165, 0.178] | 0.128 [0.126, 0.129] | 0.139 [0.136, 0.139] | 3 | Neoverse-N2 |
| es-toolkit-no-globalthis | 4 | 4283 / 4250 | 3137 (3129) | 103.9 / 500.7 | 0.208 [0.206, 0.220] | 0.162 [0.161, 0.171] | 0.136 [0.099, 0.141] | 0.146 [0.109, 0.150] | 3 | Neoverse-V3 |

- Wall <= 0.50x: met in 14 of 14 cells.
- CPU <= 0.80x: met in 14 of 14 cells.
- Memory (summed RSS) <= 0.80x: met in 14 of 14 cells.

## macOS arm64 (`macos-15`, 3 CPUs)

| Project | Workers | Mutants O / S | Shared (same verdict) | Wall s O / S | Wall [95% CI] | CPU [95% CI] | Memory (summed RSS) [95% CI] | n | CPU model |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| hookable | 2 | 339 / 336 | 219 (219) | 6.2 / 25.1 | 0.244 [0.238, 0.269] | 0.208 [0.205, 0.224] | 0.600 [0.566, 0.614] | 5 | Apple M1 (Virtual) |
| pathe | 2 | 498 / 484 | 388 (387) | 15.9 / 48.7 | 0.341 [0.319, 0.369] | 0.295 [0.273, 0.310] | 0.538 [0.517, 0.602] | 5 | Apple M1 (Virtual) |
| std-env | 2 | 99 / 100 | 91 (73) | 3.4 / 8.3 | 0.420 [0.299, 0.515] ? | 0.380 [0.296, 0.451] | 0.483 [0.477, 0.499] | 5 | Apple M1 (Virtual) |
| tslog | 2 | 848 / 846 | 658 (658) | 48.7 / 111.4 | 0.452 [0.405, 0.482] | 0.383 [0.339, 0.397] | 0.693 [0.661, 0.736] | 5 | Apple M1 (Virtual) |
| ufo | 2 | 723 / 706 | 519 (519) | 16.8 / 71.8 | 0.269 [0.214, 0.306] | 0.223 [0.184, 0.253] | 0.716 [0.694, 0.718] | 5 | Apple M1 (Virtual) |
| es-toolkit | 2 | 4320 / 4287 | 3167 (3163) | 212.8 / 832.3 | 0.230 [0.217, 0.256] | 0.186 [0.166, 0.206] | 0.482 [0.469, 0.489] | 3 | Apple M1 (Virtual) |
| es-toolkit-no-globalthis | 2 | 4283 / 4250 | 3137 (3133) | 242.1 / 942.7 | 0.221 [0.197, 0.273] | 0.183 [0.157, 0.231] | 0.431 [0.371, 0.483] | 3 | Apple M1 (Virtual) |

- Wall <= 0.50x: met in 6 of 7 cells; inconclusive: std-env 2w.
- CPU <= 0.80x: met in 7 of 7 cells.
- Memory (summed RSS) <= 0.80x: met in 7 of 7 cells.

macOS has no Pss: its memory figure is summed RSS.

## colord-scale

colord-scale was not part of this campaign. Its last campaign numbers are in the
[2026-12-08 page](../2026-12-08-three-platforms/README.md#colord-scale-linux-x64-only) and predate the
three changes above.

## Against 2026-12-10

| Platform | Wall met | CPU met | Summed RSS met |
| --- | --- | --- | --- |
| Linux x64 | 14/14 → 14/14 | 14/14 → 14/14 | 14/14 → 14/14 |
| Linux arm64 | 13/14 → 14/14 | 13/14 → 14/14 | 13/14 → 14/14 |
| macOS arm64 | 6/7 → 6/7 | 7/7 → 7/7 | 7/7 → 7/7 |

* **Faster.** The wall ratio of es-toolkit fell from 0.272/0.326 to 0.206/0.250 on Linux x64 (2 and 4
  workers), from 0.289/0.330 to 0.218/0.248 on Linux arm64 and from 0.348 to 0.230 on macOS. ufo went
  from 0.314/0.300 to 0.243/0.222, from 0.335/0.314 to 0.284/0.269 and from 0.308 to 0.269.
* **Not faster:** pathe on arm64. On Linux its wall ratio went from 0.366/0.344 to 0.370/0.373 and its CPU
  ratio from 0.323/0.335 to 0.332/0.369; the 4-worker cell ran on a different CPU model this time
  (Neoverse-V3 instead of N2). On macOS its wall ratio went from 0.336 to 0.341.
* **Higher memory in some cells,** all within the goal. tslog's summed RSS ratio rose from 0.619 to 0.667
  on Linux x64, from 0.591 to 0.645 on Linux arm64 and from 0.638 to 0.693 on macOS, at 2 workers.
  es-toolkit on macOS rose from 0.426 to 0.482. In its paired measurement on Linux
  (es-toolkit-no-globalthis), #166 raised peak summed RSS by 5% and Pss by 8%; the cause was not traced.
* **Still inconclusive:** std-env's wall time on macOS, 0.420 [0.299, 0.515].

The two campaigns ran on different days and runners, so cell-to-cell differences carry runner variance;
the per-change effects are the paired measurements in each PR.

## Validation

* Every cell listed has status `ok`: no failed, timed-out or discarded measured run.
* The tools do **not** generate the same mutants. Counts differ by at most 3% per project, and only the
  "shared" column is the same edit in both; wall and CPU ratios compare each tool's full run of its own set.
* `std-env`: Stryker reports 20 of 100 mutants as `RuntimeError` (an error outside a test run) and runs no
  test for them; Oximut runs 82 of its 99 mutants at module load, which makes it fall back to the whole
  suite. It has one test file. So std-env compares unequal amounts of work.
* Oximut's outcomes match the 2026-12-10 campaign. They are identical in every round for hookable, pathe,
  std-env, tslog and ufo. In es-toolkit a few mutants in `src/array/sampleSize.ts`, which uses
  `Math.random`, change outcome from round to round; every combination seen here also occurred on 2026-12-10.
* `es-toolkit-no-globalthis` is the es-toolkit scope minus two sources, so the two rows are not
  independent evidence.

## Measurement caveats

* **The harness is not free.** It scans the process tree every 20 ms; its own CPU (`harness_cpu_seconds`)
  used 0.27 to 0.63 of one core on linux-x64, 0.24 to 0.57 of one core on linux-arm64 and 0.07 to 0.12 of one core on macos-arm64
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
maps). `python3 summarize.py` regenerates the tables above and `python3 charts.py` the charts.
