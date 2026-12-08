## Multi-project benchmark: Oximut (default flags) vs StrykerJS

Ratios are Oximut / Stryker, paired per round: below 1 means Oximut is faster or cheaper. `n` is the number of paired rounds behind the interval. K/S/NC is killed / survived / no-coverage (timeouts are appended when present). Each cell ran on its own GitHub runner, so compare ratios within a row, not walls across rows.

Scope: matched. `matched` limits Stryker to the operators that correspond to Oximut's families (every operator except `CallExpression`, which is not an operator Oximut mirrors); the tools still generate different mutants, so the mutant counts are shown.

Platform: Darwin arm64.

On macOS the memory target is summed RSS (there is no Pss): a page shared by forks counts once per process, so these memory ratios must not be compared with Linux Pss ratios. The footprint ratio (summed phys_footprint, which leaves out shared clean file-backed pages) is an additional figure, not the memory target. CPU is the `wait4` rusage of the root process and the descendants reaped within its tree; CPU of orphaned processes is not counted.

### Start-up dominated: small scopes (parity corpus)

| Project | Workers | CPU | Mutants Oximut / Stryker | Oximut wall s | Stryker wall s | Wall ratio [95% CI] | CPU ratio [95% CI] | RSS ratio [95% CI] | Pss ratio [95% CI] | Footprint ratio [95% CI] | Oximut outcome sha | Oximut K/S/NC | Stryker K/S/NC | Flags |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| hookable | 2 | Apple M1 (Virtual) | 339 / 336 | 5.1 | 19.7 | 0.266x [0.248, 0.278] (n=5) | 0.226x [0.204, 0.231] | 0.600x [0.569, 0.603] | n/a | 0.435x [0.404, 0.454] | `79e23ca9f7d0` | 210/100/28 (+1 timeout) | 209/99/27 (+1 timeout) | - |
| pathe | 2 | Apple M1 (Virtual) | 498 / 484 | 17.4 | 50.2 | 0.346x [0.285, 0.441] (n=5) | 0.313x [0.251, 0.375] | 0.538x [0.530, 0.545] | n/a | 0.451x [0.438, 0.457] | `6830e3d3c7a7` | 436/55/3 (+4 timeout) | 420/55/3 (+4 timeout, 2 invalid) | 1/388 shared mutants classified differently |
| std-env | 2 | Apple M1 (Virtual) | 99 / 100 | 4.5 | 8.9 | 0.507x [0.418, 0.701] (n=5) | 0.438x [0.391, 0.644] | 0.839x [0.837, 0.852] | n/a | 0.628x [0.615, 0.638] | `94b8c5639d5e` | 95/4/0 | 75/5/0 (+20 invalid) | wall ratio above the 0.5x target; 18/91 shared mutants classified differently; test selection fell back to the whole suite for 82/99 mutants (outside-test-execution) |
| tslog | 2 | Apple M1 (Virtual) | 848 / 846 | 51.5 | 106.6 | 0.490x [0.431, 0.510] (n=5) | 0.407x [0.365, 0.416] | 0.642x [0.635, 0.718] | n/a | 0.577x [0.569, 0.679] | `307ba421e2f3` | 562/225/42 (+19 timeout) | 558/225/41 (+22 timeout) | - |
| ufo | 2 | Apple M1 (Virtual) | 723 / 706 | 20.5 | 71.0 | 0.308x [0.261, 0.334] (n=5) | 0.264x [0.232, 0.293] | 0.716x [0.703, 0.769] | n/a | 0.579x [0.575, 0.633] | `e583f49132ea` | 607/74/42 | 590/74/42 | - |

### Per-mutant dominated: large scopes

| Project | Workers | CPU | Mutants Oximut / Stryker | Oximut wall s | Stryker wall s | Wall ratio [95% CI] | CPU ratio [95% CI] | RSS ratio [95% CI] | Pss ratio [95% CI] | Footprint ratio [95% CI] | Oximut outcome sha | Oximut K/S/NC | Stryker K/S/NC | Flags |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| es-toolkit | 2 | Apple M1 (Virtual) | 4320 / 4287 | 315.9 | 1064.2 | 0.290x [0.285, 0.331] (n=3) | 0.248x [0.245, 0.287] | 0.465x [0.459, 0.481] | n/a | 0.305x [0.295, 0.309] | `730c90541ee0` | 3682/443/63 (+132 timeout) | 3639/436/63 (+147 timeout, 2 invalid) | 3/3167 shared mutants classified differently; Oximut outcomes differ between rounds; Stryker outcomes differ between rounds |
| es-toolkit-no-globalthis | 2 | Apple M1 (Virtual) | 4283 / 4250 | 336.8 | 1228.6 | 0.275x [0.254, 0.295] (n=3) | 0.238x [0.225, 0.260] | 0.430x [0.400, 0.454] | n/a | 0.272x [0.235, 0.292] | `31e4cc9d1b87` | 3647/441/63 (+132 timeout) | 3604/438/63 (+141 timeout, 4 invalid) | 10/3137 shared mutants classified differently; Stryker outcomes differ between rounds |

### Where the time goes

| Project | Workers | Vitest suite s | Oximut mutation-phase share of wall | Oximut mutants on the whole suite | Oximut timeouts | Oximut ms/mutant (wall) | Stryker ms/mutant (wall) | Stryker initial run s | Stryker mutation-phase share of wall |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| hookable | 2 | 0.6 | 84% | 8 | 1 | 15 | 59 | 0.0 | 96% |
| pathe | 2 | 0.7 | 93% | 30 | 4 | 35 | 104 | 0.0 | 107% |
| std-env | 2 | 0.5 | 80% | 82 | 0 | 45 | 89 | 0.0 | 89% |
| tslog | 2 | 2.1 | 94% | 0 | 19 | 61 | 126 | 1.0 | 56% |
| ufo | 2 | 2.3 | 85% | 0 | 0 | 28 | 101 | 1.0 | 85% |
| es-toolkit | 2 | 31.1 | 76% | 7 | 132 | 73 | 248 | 28.0 | 96% |
| es-toolkit-no-globalthis | 2 | 34.9 | 75% | 0 | 132 | 79 | 289 | 53.0 | 107% |

### Mutant overlap and agreement

| Project | Workers | Oximut mutants | Stryker mutants | Same edit in both | Oximut only | Stryker only | Shared: same verdict | Oximut detected | Stryker detected |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| hookable | 2 | 339 | 336 | 219 | 120 | 117 | 219/219 | 62.2% | 62.5% |
| pathe | 2 | 498 | 484 | 388 | 110 | 96 | 387/388 | 88.4% | 88.0% |
| std-env | 2 | 99 | 100 | 91 | 8 | 9 | 73/91 | 96.0% | 93.8% |
| tslog | 2 | 848 | 846 | 658 | 190 | 188 | 658/658 | 68.5% | 68.6% |
| ufo | 2 | 723 | 706 | 519 | 204 | 187 | 519/519 | 84.0% | 83.6% |
| es-toolkit | 2 | 4320 | 4287 | 3167 | 1153 | 1120 | 3164/3167 | 88.3% | 88.4% |
| es-toolkit-no-globalthis | 2 | 4283 | 4250 | 3137 | 1146 | 1113 | 3127/3137 | 88.2% | 88.2% |

### Flags

- **pathe x2**: 1/388 shared mutants classified differently
- **std-env x2**: wall ratio above the 0.5x target; 18/91 shared mutants classified differently; test selection fell back to the whole suite for 82/99 mutants (outside-test-execution)
- **es-toolkit x2**: 3/3167 shared mutants classified differently; Oximut outcomes differ between rounds; Stryker outcomes differ between rounds
- **es-toolkit-no-globalthis x2**: 10/3137 shared mutants classified differently; Stryker outcomes differ between rounds
