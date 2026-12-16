## Multi-project benchmark: Oximut (default flags) vs StrykerJS

Ratios are Oximut / Stryker, paired per round: below 1 means Oximut is faster or cheaper. `n` is the number of paired rounds behind the interval. K/S/NC is killed / survived / no-coverage (timeouts are appended when present). Each cell ran on its own GitHub runner, so compare ratios within a row, not walls across rows.

Scope: matched. `matched` limits Stryker to the operators that correspond to Oximut's families (every operator except `CallExpression`, which is not an operator Oximut mirrors); the tools still generate different mutants, so the mutant counts are shown.

Platform: Darwin arm64.

On macOS the memory target is summed RSS (there is no Pss): a page shared by forks counts once per process, so these memory ratios must not be compared with Linux Pss ratios. The footprint ratio (summed phys_footprint, which leaves out shared clean file-backed pages) is an additional figure, not the memory target. CPU is the `wait4` rusage of the root process and the descendants reaped within its tree, plus the last-sampled CPU of processes reparented to launchd or descended from one: a lower bound, since use after the last sample and processes never sampled are missed.

### Start-up dominated: small scopes (parity corpus)

| Project | Workers | CPU | Mutants Oximut / Stryker | Oximut wall s | Stryker wall s | Wall ratio [95% CI] | CPU ratio [95% CI] | RSS ratio [95% CI] | Pss ratio [95% CI] | Footprint ratio [95% CI] | Oximut outcome sha | Oximut K/S/NC | Stryker K/S/NC | Flags |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| hookable | 2 | Apple M1 (Virtual) | 339 / 336 | 4.7 | 17.7 | 0.270x [0.237, 0.274] (n=5) | 0.225x [0.207, 0.227] | 0.594x [0.588, 0.612] | n/a | 0.438x [0.428, 0.456] | `79e23ca9f7d0` | 210/100/28 (+1 timeout) | 209/99/27 (+1 timeout) | - |
| pathe | 2 | Apple M1 (Virtual) | 498 / 484 | 17.9 | 57.2 | 0.336x [0.296, 0.399] (n=5) | 0.293x [0.276, 0.333] | 0.533x [0.510, 0.547] | n/a | 0.435x [0.405, 0.458] | `6830e3d3c7a7` | 436/55/3 (+4 timeout) | 420/55/3 (+4 timeout, 2 invalid) | 1/388 shared mutants classified differently |
| std-env | 2 | Apple M1 (Virtual) | 99 / 100 | 4.3 | 9.6 | 0.453x [0.371, 0.573] (n=5) | 0.401x [0.315, 0.450] | 0.492x [0.487, 0.505] | n/a | 0.390x [0.385, 0.397] | `94b8c5639d5e` | 95/4/0 | 75/5/0 (+20 invalid) | 18/91 shared mutants classified differently; test selection fell back to the whole suite for 82/99 mutants (outside-test-execution) |
| tslog | 2 | Apple M1 (Virtual) | 848 / 846 | 45.5 | 105.2 | 0.457x [0.408, 0.488] (n=5) | 0.378x [0.343, 0.410] | 0.638x [0.624, 0.762] | n/a | 0.579x [0.532, 0.631] | `307ba421e2f3` | 562/225/42 (+19 timeout) | 558/225/41 (+22 timeout) | - |
| ufo | 2 | Apple M1 (Virtual) | 723 / 706 | 22.2 | 64.4 | 0.308x [0.288, 0.353] (n=5) | 0.265x [0.256, 0.295] | 0.741x [0.725, 0.754] | n/a | 0.612x [0.602, 0.616] | `e583f49132ea` | 607/74/42 | 590/74/42 | - |

### Per-mutant dominated: large scopes

| Project | Workers | CPU | Mutants Oximut / Stryker | Oximut wall s | Stryker wall s | Wall ratio [95% CI] | CPU ratio [95% CI] | RSS ratio [95% CI] | Pss ratio [95% CI] | Footprint ratio [95% CI] | Oximut outcome sha | Oximut K/S/NC | Stryker K/S/NC | Flags |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| es-toolkit | 2 | Apple M1 (Virtual) | 4320 / 4287 | 437.4 | 1163.1 | 0.348x [0.328, 0.403] (n=3) | 0.307x [0.290, 0.360] | 0.426x [0.408, 0.480] | n/a | 0.274x [0.249, 0.309] | `730c90541ee0` | 3682/443/63 (+132 timeout) | 3639/440/63 (+142 timeout, 3 invalid) | 3/3167 shared mutants classified differently; Oximut outcomes differ between rounds; Stryker outcomes differ between rounds |
| es-toolkit-no-globalthis | 2 | Apple M1 (Virtual) | 4283 / 4250 | 386.0 | 1162.8 | 0.336x [0.332, 0.340] (n=3) | 0.297x [0.294, 0.298] | 0.382x [0.309, 0.452] | n/a | 0.258x [0.200, 0.312] | `31e4cc9d1b87` | 3647/441/63 (+132 timeout) | 3603/433/63 (+150 timeout, 1 invalid) | 9/3137 shared mutants classified differently; Oximut outcomes differ between rounds; Stryker outcomes differ between rounds |

### Where the time goes

| Project | Workers | Vitest suite s | Oximut mutation-phase share of wall | Oximut mutants on the whole suite | Oximut timeouts | Oximut ms/mutant (wall) | Stryker ms/mutant (wall) | Stryker initial run s | Stryker mutation-phase share of wall |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| hookable | 2 | 0.6 | 84% | 8 | 1 | 14 | 53 | 0.0 | 95% |
| pathe | 2 | 0.8 | 91% | 30 | 4 | 36 | 118 | 0.0 | 98% |
| std-env | 2 | 0.6 | 78% | 82 | 0 | 43 | 96 | 0.0 | 84% |
| tslog | 2 | 1.7 | 94% | 0 | 19 | 54 | 124 | 0.0 | 57% |
| ufo | 2 | 2.2 | 87% | 0 | 0 | 31 | 91 | 1.0 | 93% |
| es-toolkit | 2 | 46.1 | 73% | 7 | 132 | 101 | 271 | 29.0 | 97% |
| es-toolkit-no-globalthis | 2 | 31.2 | 69% | 0 | 132 | 90 | 274 | 24.0 | 97% |

### Mutant overlap and agreement

| Project | Workers | Oximut mutants | Stryker mutants | Same edit in both | Oximut only | Stryker only | Shared: same verdict | Oximut detected | Stryker detected |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| hookable | 2 | 339 | 336 | 219 | 120 | 117 | 219/219 | 62.2% | 62.5% |
| pathe | 2 | 498 | 484 | 388 | 110 | 96 | 387/388 | 88.4% | 88.0% |
| std-env | 2 | 99 | 100 | 91 | 8 | 9 | 73/91 | 96.0% | 93.8% |
| tslog | 2 | 848 | 846 | 658 | 190 | 188 | 658/658 | 68.5% | 68.6% |
| ufo | 2 | 723 | 706 | 519 | 204 | 187 | 519/519 | 84.0% | 83.6% |
| es-toolkit | 2 | 4320 | 4287 | 3167 | 1153 | 1120 | 3164/3167 | 88.3% | 88.3% |
| es-toolkit-no-globalthis | 2 | 4283 | 4250 | 3137 | 1146 | 1113 | 3128/3137 | 88.2% | 88.3% |

### Flags

- **pathe x2**: 1/388 shared mutants classified differently
- **std-env x2**: 18/91 shared mutants classified differently; test selection fell back to the whole suite for 82/99 mutants (outside-test-execution)
- **es-toolkit x2**: 3/3167 shared mutants classified differently; Oximut outcomes differ between rounds; Stryker outcomes differ between rounds
- **es-toolkit-no-globalthis x2**: 9/3137 shared mutants classified differently; Oximut outcomes differ between rounds; Stryker outcomes differ between rounds
