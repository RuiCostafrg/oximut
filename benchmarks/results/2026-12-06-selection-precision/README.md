# Test-selection precision: paired A/B (2026-12-06)

The raw per-round rows (wall, CPU, RSS, PSS and outcome digest per run) are committed in `raw/`; `python3 paired_stats.py raw` reproduces the table (the bootstrap is seeded).

Run 47367532672 on `diag/selection-precision` (head 1273882, base `main` 5ad0aba), one ubuntu-24.04 runner
(Xeon 6975P-C, 4 CPUs). Base and head alternate in each round; the first round of each cell is a warmup and is
dropped. Ratios are head / base per paired round, median with a 95% bootstrap CI of the median
(`paired_stats.py`, 5000 resamples). Lower is better.

| cell | rounds | wall base -> head | wall | CPU | summed RSS | outcomes |
|---|---|---|---|---|---|---|
| pathe 2w | 8 | 21.7 s -> 15.1 s | 0.697 [0.695, 0.700] | 0.696 [0.692, 0.699] | 0.998 [0.963, 1.016] | identical every round |
| pathe 4w | 8 | 17.2 s -> 11.8 s | 0.687 [0.681, 0.690] | 0.647 [0.646, 0.650] | 0.990 [0.983, 1.012] | identical every round |
| es-toolkit 4w | 3 | 452 s -> 317 s | 0.702 [0.701, 0.709] | 0.738 [0.735, 0.739] | 0.688 [0.639, 0.770] | see below |
| std-env 2w | 6 | 3.7 s -> 3.7 s | 1.000 [0.983, 1.011] | 1.001 [0.987, 1.008] | 1.011 [0.997, 1.016] | identical every round |
| tslog 2w | 6 | 40.8 s -> 40.9 s | 1.000 [0.989, 1.009] | 1.001 [0.989, 1.007] | 0.972 [0.948, 1.020] | identical every round |
| tslog 4w | 6 | 33.3 s -> 33.2 s | 0.995 [0.991, 1.004] | 0.997 [0.989, 1.002] | 0.993 [0.976, 1.014] | identical every round |

The es-toolkit cell ran three rounds and no warmup (it is far slower than the others), so all three are
included. They agree: wall ratios 0.701, 0.709, 0.702 and CPU ratios 0.738, 0.739, 0.735, so a cold first round does
not move the result, and the round order alternates between base and head.

## Reading

- pathe and es-toolkit get about 30% faster wall and 26-35% less CPU. Nothing else moves: std-env (one test file,
  Oximut already plans exactly StrykerJS's tests) and tslog (no duplicate names, no load-time mutants worth
  narrowing) are flat, so the change costs nothing there. Memory is unchanged within noise (the es-toolkit RSS
  ratio rests on three rounds and is not a claim).
- Applied to the last Linux x64 ratios against StrykerJS (pathe 0.50-0.62), a 0.69 factor puts pathe near 0.35-0.43.
  es-toolkit 4w (0.55-0.59) would move to about 0.39-0.41. This is arithmetic on two separate runs, not a measured
  ratio.

## Outcome stability on es-toolkit

The per-round outcome digest differs between rounds, within base alone as well as within head (base round 0 differs from base rounds 1 and 2): three random-dependent mutants
(`shuffle.ts:16`, `sampleSize.ts:32`, `sampleSize.ts:33`) kill or survive from run to run because their tests use
`Math.random`. Base killed `sampleSize.ts:33` in two of the three rounds and the head in none, but the head's round-0
selection for it is identical to the base's (the same two tests); in round 1 the head's baseline coverage run
happened to record one test for it instead of two, which is the same randomness one step earlier. The final
outcome maps of base and head are equal. This is the known unstable-run behaviour of es-toolkit
(`es-toolkit-no-globalthis` on the nightly gate) and not caused by the selection change, but it means es-toolkit's
`outcome_sha256` cannot be a pass criterion for this PR.
