## Multi-project benchmark: Oximut (default flags) vs StrykerJS

Ratios are Oximut / Stryker, paired per round: below 1 means Oximut is faster or cheaper. `n` is the number of paired rounds behind the interval. K/S/NC is killed / survived / no-coverage (timeouts are appended when present). Each cell ran on its own GitHub runner, so compare ratios within a row, not walls across rows.

Scope: matched. `matched` limits Stryker to the operators that correspond to Oximut's families (every operator except `CallExpression`, which is not an operator Oximut mirrors); the tools still generate different mutants, so the mutant counts are shown.

Platform: Darwin arm64.

On macOS the memory target is summed RSS (there is no Pss): a page shared by forks counts once per process, so these memory ratios must not be compared with Linux Pss ratios. The footprint ratio (summed phys_footprint, which leaves out shared clean file-backed pages) is an additional figure, not the memory target. CPU is the `wait4` rusage of the root process and the descendants reaped within its tree, plus the last-sampled CPU of processes reparented to launchd or descended from one: a lower bound, since use after the last sample and processes never sampled are missed.

### Start-up dominated: small scopes (parity corpus)

| Project | Workers | CPU | Mutants Oximut / Stryker | Oximut wall s | Stryker wall s | Wall ratio [95% CI] | CPU ratio [95% CI] | RSS ratio [95% CI] | Pss ratio [95% CI] | Footprint ratio [95% CI] | Oximut outcome sha | Oximut K/S/NC | Stryker K/S/NC | Flags |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| hookable | 2 | Apple M1 (Virtual) | 339 / 336 | 6.2 | 25.1 | 0.244x [0.238, 0.269] (n=5) | 0.208x [0.205, 0.224] | 0.600x [0.566, 0.614] | n/a | 0.438x [0.403, 0.460] | `79e23ca9f7d0` | 210/100/28 (+1 timeout) | 209/99/27 (+1 timeout) | - |
| pathe | 2 | Apple M1 (Virtual) | 498 / 484 | 15.9 | 48.7 | 0.341x [0.319, 0.369] (n=5) | 0.295x [0.273, 0.310] | 0.538x [0.517, 0.602] | n/a | 0.452x [0.422, 0.523] | `6830e3d3c7a7` | 436/55/3 (+4 timeout) | 420/55/3 (+4 timeout, 2 invalid) | 1/388 shared mutants classified differently |
| std-env | 2 | Apple M1 (Virtual) | 99 / 100 | 3.4 | 8.3 | 0.420x [0.299, 0.515] (n=5) | 0.380x [0.296, 0.451] | 0.483x [0.477, 0.499] | n/a | 0.375x [0.361, 0.386] | `94b8c5639d5e` | 95/4/0 | 75/5/0 (+20 invalid) | 18/91 shared mutants classified differently; test selection fell back to the whole suite for 82/99 mutants (outside-test-execution) |
| tslog | 2 | Apple M1 (Virtual) | 848 / 846 | 48.7 | 111.4 | 0.452x [0.405, 0.482] (n=5) | 0.383x [0.339, 0.397] | 0.693x [0.661, 0.736] | n/a | 0.656x [0.612, 0.706] | `307ba421e2f3` | 562/225/42 (+19 timeout) | 558/225/41 (+22 timeout) | - |
| ufo | 2 | Apple M1 (Virtual) | 723 / 706 | 16.8 | 71.8 | 0.269x [0.214, 0.306] (n=5) | 0.223x [0.184, 0.253] | 0.716x [0.694, 0.718] | n/a | 0.588x [0.555, 0.598] | `e583f49132ea` | 607/74/42 | 590/74/42 | - |

### Per-mutant dominated: large scopes

| Project | Workers | CPU | Mutants Oximut / Stryker | Oximut wall s | Stryker wall s | Wall ratio [95% CI] | CPU ratio [95% CI] | RSS ratio [95% CI] | Pss ratio [95% CI] | Footprint ratio [95% CI] | Oximut outcome sha | Oximut K/S/NC | Stryker K/S/NC | Flags |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| es-toolkit | 2 | Apple M1 (Virtual) | 4320 / 4287 | 212.8 | 832.3 | 0.230x [0.217, 0.256] (n=3) | 0.186x [0.166, 0.206] | 0.482x [0.469, 0.489] | n/a | 0.308x [0.303, 0.322] | `730c90541ee0` | 3682/443/63 (+132 timeout) | 3639/438/63 (+144 timeout, 3 invalid) | 4/3167 shared mutants classified differently; Stryker outcomes differ between rounds |
| es-toolkit-no-globalthis | 2 | Apple M1 (Virtual) | 4283 / 4250 | 242.1 | 942.7 | 0.221x [0.197, 0.273] (n=3) | 0.183x [0.157, 0.231] | 0.431x [0.371, 0.483] | n/a | 0.280x [0.236, 0.376] | `9dc7eac7d914` | 3646/442/63 (+132 timeout) | 3604/438/63 (+141 timeout, 4 invalid) | 4/3137 shared mutants classified differently; Oximut outcomes differ between rounds; Stryker outcomes differ between rounds |

### Where the time goes

| Project | Workers | Vitest suite s | Oximut mutation-phase share of wall | Oximut mutants on the whole suite | Oximut timeouts | Oximut ms/mutant (wall) | Stryker ms/mutant (wall) | Stryker initial run s | Stryker mutation-phase share of wall |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| hookable | 2 | 0.6 | 88% | 8 | 1 | 18 | 75 | 0.0 | 96% |
| pathe | 2 | 0.7 | 95% | 30 | 4 | 32 | 101 | 0.0 | 97% |
| std-env | 2 | 0.5 | 81% | 82 | 0 | 35 | 83 | 0.0 | 86% |
| tslog | 2 | 2.2 | 95% | 0 | 19 | 57 | 132 | 1.0 | 54% |
| ufo | 2 | 1.9 | 90% | 0 | 0 | 23 | 102 | 2.0 | 84% |
| es-toolkit | 2 | 28.3 | 90% | 7 | 132 | 49 | 194 | 30.0 | 94% |
| es-toolkit-no-globalthis | 2 | 26.7 | 91% | 0 | 132 | 57 | 222 | 37.0 | 95% |

### Mutant overlap and agreement

| Project | Workers | Oximut mutants | Stryker mutants | Same edit in both | Oximut only | Stryker only | Shared: same verdict | Oximut detected | Stryker detected |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| hookable | 2 | 339 | 336 | 219 | 120 | 117 | 219/219 | 62.2% | 62.5% |
| pathe | 2 | 498 | 484 | 388 | 110 | 96 | 387/388 | 88.4% | 88.0% |
| std-env | 2 | 99 | 100 | 91 | 8 | 9 | 73/91 | 96.0% | 93.8% |
| tslog | 2 | 848 | 846 | 658 | 190 | 188 | 658/658 | 68.5% | 68.6% |
| ufo | 2 | 723 | 706 | 519 | 204 | 187 | 519/519 | 84.0% | 83.6% |
| es-toolkit | 2 | 4320 | 4287 | 3167 | 1153 | 1120 | 3163/3167 | 88.3% | 88.3% |
| es-toolkit-no-globalthis | 2 | 4283 | 4250 | 3137 | 1146 | 1113 | 3133/3137 | 88.2% | 88.2% |

### Flags

- **pathe x2**: 1/388 shared mutants classified differently
- **std-env x2**: 18/91 shared mutants classified differently; test selection fell back to the whole suite for 82/99 mutants (outside-test-execution)
- **es-toolkit x2**: 4/3167 shared mutants classified differently; Stryker outcomes differ between rounds
- **es-toolkit-no-globalthis x2**: 4/3137 shared mutants classified differently; Oximut outcomes differ between rounds; Stryker outcomes differ between rounds
