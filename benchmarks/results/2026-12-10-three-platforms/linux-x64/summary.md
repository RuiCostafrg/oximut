## Multi-project benchmark: Oximut (default flags) vs StrykerJS

Ratios are Oximut / Stryker, paired per round: below 1 means Oximut is faster or cheaper. `n` is the number of paired rounds behind the interval. K/S/NC is killed / survived / no-coverage (timeouts are appended when present). Each cell ran on its own GitHub runner, so compare ratios within a row, not walls across rows.

Scope: matched. `matched` limits Stryker to the operators that correspond to Oximut's families (every operator except `CallExpression`, which is not an operator Oximut mirrors); the tools still generate different mutants, so the mutant counts are shown.

Platform: Linux x86_64.

### Start-up dominated: small scopes (parity corpus)

| Project | Workers | CPU | Mutants Oximut / Stryker | Oximut wall s | Stryker wall s | Wall ratio [95% CI] | CPU ratio [95% CI] | RSS ratio [95% CI] | Pss ratio [95% CI] | Footprint ratio [95% CI] | Oximut outcome sha | Oximut K/S/NC | Stryker K/S/NC | Flags |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| hookable | 2 | AMD EPYC 9V45 96-Core Processor | 339 / 336 | 5.4 | 22.5 | 0.236x [0.228, 0.245] (n=5) | 0.215x [0.211, 0.221] | 0.639x [0.630, 0.651] | 0.506x [0.489, 0.519] | n/a | `79e23ca9f7d0` | 210/100/28 (+1 timeout) | 209/99/27 (+1 timeout) | - |
| hookable | 4 | AMD EPYC 9V74 80-Core Processor | 339 / 336 | 6.3 | 25.9 | 0.241x [0.230, 0.244] (n=5) | 0.215x [0.212, 0.217] | 0.539x [0.525, 0.550] | 0.423x [0.406, 0.433] | n/a | `79e23ca9f7d0` | 210/100/28 (+1 timeout) | 209/99/27 (+1 timeout) | - |
| pathe | 2 | Intel(R) Xeon(R) 6975P-C | 498 / 484 | 13.4 | 43.3 | 0.312x [0.303, 0.315] (n=5) | 0.265x [0.259, 0.269] | 0.577x [0.532, 0.622] | 0.472x [0.454, 0.513] | n/a | `6830e3d3c7a7` | 436/55/3 (+4 timeout) | 420/55/3 (+4 timeout, 2 invalid) | 1/388 shared mutants classified differently |
| pathe | 4 | Intel(R) Xeon(R) 6975P-C | 498 / 484 | 11.6 | 38.9 | 0.300x [0.293, 0.308] (n=5) | 0.293x [0.286, 0.300] | 0.489x [0.456, 0.531] | 0.388x [0.383, 0.444] | n/a | `6830e3d3c7a7` | 436/55/3 (+4 timeout) | 420/55/3 (+4 timeout, 2 invalid) | 1/388 shared mutants classified differently |
| std-env | 2 | AMD EPYC 9V45 96-Core Processor | 99 / 100 | 2.9 | 7.2 | 0.400x [0.384, 0.466] (n=5) | 0.359x [0.343, 0.370] | 0.547x [0.541, 0.564] | 0.456x [0.440, 0.464] | n/a | `94b8c5639d5e` | 95/4/0 | 75/5/0 (+20 invalid) | 18/91 shared mutants classified differently; test selection fell back to the whole suite for 82/99 mutants (outside-test-execution) |
| std-env | 4 | AMD EPYC 9V45 96-Core Processor | 99 / 100 | 2.3 | 6.3 | 0.367x [0.325, 0.376] (n=5) | 0.351x [0.347, 0.359] | 0.437x [0.427, 0.451] | 0.344x [0.342, 0.358] | n/a | `94b8c5639d5e` | 95/4/0 | 75/5/0 (+20 invalid) | 18/91 shared mutants classified differently; test selection fell back to the whole suite for 82/99 mutants (outside-test-execution) |
| tslog | 2 | Intel(R) Xeon(R) 6975P-C | 848 / 846 | 38.8 | 97.7 | 0.396x [0.393, 0.402] (n=5) | 0.334x [0.330, 0.339] | 0.619x [0.596, 0.621] | 0.563x [0.508, 0.565] | n/a | `307ba421e2f3` | 562/225/42 (+19 timeout) | 558/225/41 (+22 timeout) | - |
| tslog | 4 | Intel(R) Xeon(R) 6975P-C | 848 / 846 | 30.8 | 78.8 | 0.390x [0.384, 0.398] (n=5) | 0.356x [0.350, 0.361] | 0.589x [0.578, 0.605] | 0.546x [0.531, 0.566] | n/a | `307ba421e2f3` | 562/225/42 (+19 timeout) | 558/225/41 (+22 timeout) | - |
| ufo | 2 | AMD EPYC 9V74 80-Core Processor | 723 / 706 | 26.9 | 85.0 | 0.314x [0.303, 0.316] (n=5) | 0.291x [0.283, 0.296] | 0.761x [0.713, 0.780] | 0.631x [0.595, 0.661] | n/a | `e583f49132ea` | 607/74/42 | 590/74/42 | - |
| ufo | 4 | AMD EPYC 9V74 80-Core Processor | 723 / 706 | 16.9 | 56.5 | 0.300x [0.297, 0.307] (n=5) | 0.289x [0.286, 0.295] | 0.561x [0.526, 0.583] | 0.460x [0.423, 0.471] | n/a | `e583f49132ea` | 607/74/42 | 590/74/42 | - |

### Per-mutant dominated: large scopes

| Project | Workers | CPU | Mutants Oximut / Stryker | Oximut wall s | Stryker wall s | Wall ratio [95% CI] | CPU ratio [95% CI] | RSS ratio [95% CI] | Pss ratio [95% CI] | Footprint ratio [95% CI] | Oximut outcome sha | Oximut K/S/NC | Stryker K/S/NC | Flags |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| es-toolkit | 2 | Intel(R) Xeon(R) 6975P-C | 4320 / 4287 | 259.6 | 963.1 | 0.272x [0.270, 0.273] (n=3) | 0.226x [0.226, 0.229] | 0.181x [0.180, 0.186] | 0.156x [0.155, 0.161] | n/a | `1b64fb9bce96` | 3680/445/63 (+132 timeout) | 3639/440/63 (+142 timeout, 3 invalid) | 3/3167 shared mutants classified differently; Oximut outcomes differ between rounds |
| es-toolkit | 4 | AMD EPYC 9V74 80-Core Processor | 4320 / 4287 | 245.9 | 751.8 | 0.326x [0.318, 0.335] (n=3) | 0.297x [0.291, 0.301] | 0.143x [0.141, 0.145] | 0.110x [0.110, 0.110] | n/a | `c4a760a3bd41` | 3681/444/63 (+132 timeout) | 3638/431/63 (+155 timeout) | 10/3167 shared mutants classified differently; Oximut outcomes differ between rounds |
| es-toolkit-no-globalthis | 2 | AMD EPYC 9V45 96-Core Processor | 4283 / 4250 | 270.6 | 982.3 | 0.274x [0.273, 0.275] (n=3) | 0.243x [0.243, 0.247] | 0.156x [0.156, 0.157] | 0.145x [0.145, 0.146] | n/a | `668090e66535` | 3646/441/64 (+132 timeout) | 3603/438/64 (+142 timeout, 3 invalid) | 3/3137 shared mutants classified differently; Oximut outcomes differ between rounds; Stryker outcomes differ between rounds |
| es-toolkit-no-globalthis | 4 | AMD EPYC 9V45 96-Core Processor | 4283 / 4250 | 180.7 | 593.5 | 0.308x [0.303, 0.314] (n=3) | 0.274x [0.273, 0.274] | 0.125x [0.125, 0.125] | 0.115x [0.115, 0.116] | n/a | `31e4cc9d1b87` | 3647/441/63 (+132 timeout) | 3604/428/63 (+155 timeout) | 9/3137 shared mutants classified differently; Oximut outcomes differ between rounds; Stryker outcomes differ between rounds |

### Where the time goes

| Project | Workers | Vitest suite s | Oximut mutation-phase share of wall | Oximut mutants on the whole suite | Oximut timeouts | Oximut ms/mutant (wall) | Stryker ms/mutant (wall) | Stryker initial run s | Stryker mutation-phase share of wall |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| hookable | 2 | 0.5 | 86% | 8 | 1 | 16 | 67 | 0.0 | 95% |
| hookable | 4 | 0.7 | 83% | 8 | 1 | 18 | 77 | 0.0 | 96% |
| pathe | 2 | 0.6 | 93% | 30 | 4 | 27 | 89 | 0.0 | 98% |
| pathe | 4 | 0.6 | 92% | 30 | 4 | 23 | 80 | 0.0 | 98% |
| std-env | 2 | 0.4 | 81% | 82 | 0 | 30 | 72 | 0.0 | 84% |
| std-env | 4 | 0.4 | 77% | 82 | 0 | 24 | 63 | 0.0 | 79% |
| tslog | 2 | 1.2 | 95% | 0 | 19 | 46 | 116 | 1.0 | 61% |
| tslog | 4 | 1.2 | 94% | 0 | 19 | 36 | 93 | 1.0 | 76% |
| ufo | 2 | 2.4 | 88% | 0 | 0 | 37 | 120 | 2.0 | 71% |
| ufo | 4 | 1.9 | 87% | 0 | 0 | 23 | 80 | 2.0 | 98% |
| es-toolkit | 2 | 25.5 | 75% | 7 | 132 | 60 | 225 | 26.0 | 99% |
| es-toolkit | 4 | 29.1 | 76% | 7 | 132 | 57 | 175 | 30.0 | 96% |
| es-toolkit-no-globalthis | 2 | 27.1 | 73% | 0 | 132 | 63 | 231 | 28.0 | 98% |
| es-toolkit-no-globalthis | 4 | 22.9 | 73% | 0 | 132 | 42 | 140 | 23.0 | 91% |

### Mutant overlap and agreement

| Project | Workers | Oximut mutants | Stryker mutants | Same edit in both | Oximut only | Stryker only | Shared: same verdict | Oximut detected | Stryker detected |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| hookable | 2 | 339 | 336 | 219 | 120 | 117 | 219/219 | 62.2% | 62.5% |
| hookable | 4 | 339 | 336 | 219 | 120 | 117 | 219/219 | 62.2% | 62.5% |
| pathe | 2 | 498 | 484 | 388 | 110 | 96 | 387/388 | 88.4% | 88.0% |
| pathe | 4 | 498 | 484 | 388 | 110 | 96 | 387/388 | 88.4% | 88.0% |
| std-env | 2 | 99 | 100 | 91 | 8 | 9 | 73/91 | 96.0% | 93.8% |
| std-env | 4 | 99 | 100 | 91 | 8 | 9 | 73/91 | 96.0% | 93.8% |
| tslog | 2 | 848 | 846 | 658 | 190 | 188 | 658/658 | 68.5% | 68.6% |
| tslog | 4 | 848 | 846 | 658 | 190 | 188 | 658/658 | 68.5% | 68.6% |
| ufo | 2 | 723 | 706 | 519 | 204 | 187 | 519/519 | 84.0% | 83.6% |
| ufo | 4 | 723 | 706 | 519 | 204 | 187 | 519/519 | 84.0% | 83.6% |
| es-toolkit | 2 | 4320 | 4287 | 3167 | 1153 | 1120 | 3164/3167 | 88.2% | 88.3% |
| es-toolkit | 4 | 4320 | 4287 | 3167 | 1153 | 1120 | 3157/3167 | 88.3% | 88.5% |
| es-toolkit-no-globalthis | 2 | 4283 | 4250 | 3137 | 1146 | 1113 | 3134/3137 | 88.2% | 88.2% |
| es-toolkit-no-globalthis | 4 | 4283 | 4250 | 3137 | 1146 | 1113 | 3128/3137 | 88.2% | 88.4% |

### Flags

- **pathe x2**: 1/388 shared mutants classified differently
- **pathe x4**: 1/388 shared mutants classified differently
- **std-env x2**: 18/91 shared mutants classified differently; test selection fell back to the whole suite for 82/99 mutants (outside-test-execution)
- **std-env x4**: 18/91 shared mutants classified differently; test selection fell back to the whole suite for 82/99 mutants (outside-test-execution)
- **es-toolkit x2**: 3/3167 shared mutants classified differently; Oximut outcomes differ between rounds
- **es-toolkit x4**: 10/3167 shared mutants classified differently; Oximut outcomes differ between rounds
- **es-toolkit-no-globalthis x2**: 3/3137 shared mutants classified differently; Oximut outcomes differ between rounds; Stryker outcomes differ between rounds
- **es-toolkit-no-globalthis x4**: 9/3137 shared mutants classified differently; Oximut outcomes differ between rounds; Stryker outcomes differ between rounds
