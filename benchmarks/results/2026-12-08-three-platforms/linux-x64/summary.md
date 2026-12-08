## Multi-project benchmark: Oximut (default flags) vs StrykerJS

Ratios are Oximut / Stryker, paired per round: below 1 means Oximut is faster or cheaper. `n` is the number of paired rounds behind the interval. K/S/NC is killed / survived / no-coverage (timeouts are appended when present). Each cell ran on its own GitHub runner, so compare ratios within a row, not walls across rows.

Scope: matched. `matched` limits Stryker to the operators that correspond to Oximut's families (every operator except `CallExpression`, which is not an operator Oximut mirrors); the tools still generate different mutants, so the mutant counts are shown.

Platform: Linux x86_64.

### Start-up dominated: small scopes (parity corpus)

| Project | Workers | CPU | Mutants Oximut / Stryker | Oximut wall s | Stryker wall s | Wall ratio [95% CI] | CPU ratio [95% CI] | RSS ratio [95% CI] | Pss ratio [95% CI] | Footprint ratio [95% CI] | Oximut outcome sha | Oximut K/S/NC | Stryker K/S/NC | Flags |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| hookable | 2 | AMD EPYC 9V74 80-Core Processor | 339 / 336 | 8.4 | 33.7 | 0.248x [0.236, 0.255] (n=5) | 0.225x [0.219, 0.233] | 0.625x [0.604, 0.652] | 0.471x [0.459, 0.499] | n/a | `79e23ca9f7d0` | 210/100/28 (+1 timeout) | 209/99/27 (+1 timeout) | - |
| hookable | 4 | Intel(R) Xeon(R) 6975P-C | 339 / 336 | 4.0 | 19.2 | 0.211x [0.201, 0.212] (n=5) | 0.182x [0.178, 0.184] | 0.534x [0.523, 0.545] | 0.414x [0.404, 0.428] | n/a | `79e23ca9f7d0` | 210/100/28 (+1 timeout) | 209/99/27 (+1 timeout) | - |
| pathe | 2 | Intel(R) Xeon(R) 6975P-C | 498 / 484 | 13.7 | 43.5 | 0.315x [0.310, 0.321] (n=5) | 0.270x [0.267, 0.276] | 0.598x [0.560, 0.622] | 0.474x [0.446, 0.489] | n/a | `6830e3d3c7a7` | 436/55/3 (+4 timeout) | 420/55/3 (+4 timeout, 2 invalid) | 1/388 shared mutants classified differently |
| pathe | 4 | Intel(R) Xeon(R) 6975P-C | 498 / 484 | 11.2 | 38.4 | 0.293x [0.291, 0.299] (n=5) | 0.286x [0.285, 0.293] | 0.493x [0.488, 0.515] | 0.397x [0.382, 0.430] | n/a | `6830e3d3c7a7` | 436/55/3 (+4 timeout) | 420/55/3 (+4 timeout, 2 invalid) | 1/388 shared mutants classified differently |
| std-env | 2 | AMD EPYC 7763 64-Core Processor | 99 / 100 | 6.8 | 12.0 | 0.569x [0.560, 0.615] (n=5) | 0.527x [0.524, 0.535] | 0.877x [0.857, 0.881] | 0.632x [0.608, 0.635] | n/a | `94b8c5639d5e` | 95/4/0 | 75/5/0 (+20 invalid) | wall ratio above the 0.5x target; 18/91 shared mutants classified differently; test selection fell back to the whole suite for 82/99 mutants (outside-test-execution) |
| std-env | 4 | AMD EPYC 7763 64-Core Processor | 99 / 100 | 7.2 | 11.2 | 0.643x [0.618, 0.652] (n=5) | 0.578x [0.573, 0.585] | 1.068x [1.030, 1.082] | 0.698x [0.686, 0.728] | n/a | `94b8c5639d5e` | 95/4/0 | 75/5/0 (+20 invalid) | wall ratio above the 0.5x target; 18/91 shared mutants classified differently; test selection fell back to the whole suite for 82/99 mutants (outside-test-execution) |
| tslog | 2 | AMD EPYC 7763 64-Core Processor | 848 / 846 | 55.5 | 138.7 | 0.401x [0.399, 0.407] (n=5) | 0.358x [0.356, 0.365] | 0.645x [0.638, 0.653] | 0.582x [0.580, 0.597] | n/a | `307ba421e2f3` | 562/225/42 (+19 timeout) | 558/225/41 (+22 timeout) | - |
| tslog | 4 | Intel(R) Xeon(R) 6975P-C | 848 / 846 | 30.7 | 78.7 | 0.391x [0.385, 0.398] (n=5) | 0.355x [0.352, 0.362] | 0.592x [0.579, 0.597] | 0.541x [0.518, 0.555] | n/a | `307ba421e2f3` | 562/225/42 (+19 timeout) | 558/225/41 (+22 timeout) | - |
| ufo | 2 | AMD EPYC 9V74 80-Core Processor | 723 / 706 | 20.9 | 67.7 | 0.308x [0.300, 0.319] (n=5) | 0.287x [0.283, 0.299] | 0.738x [0.717, 0.757] | 0.616x [0.599, 0.630] | n/a | `e583f49132ea` | 607/74/42 | 590/74/42 | - |
| ufo | 4 | AMD EPYC 9V74 80-Core Processor | 723 / 706 | 21.3 | 72.9 | 0.296x [0.291, 0.304] (n=5) | 0.285x [0.278, 0.291] | 0.574x [0.561, 0.609] | 0.464x [0.456, 0.488] | n/a | `e583f49132ea` | 607/74/42 | 590/74/42 | - |

### Per-mutant dominated: large scopes

| Project | Workers | CPU | Mutants Oximut / Stryker | Oximut wall s | Stryker wall s | Wall ratio [95% CI] | CPU ratio [95% CI] | RSS ratio [95% CI] | Pss ratio [95% CI] | Footprint ratio [95% CI] | Oximut outcome sha | Oximut K/S/NC | Stryker K/S/NC | Flags |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| es-toolkit | 2 | AMD EPYC 7763 64-Core Processor | 4320 / 4287 | 379.4 | 1439.3 | 0.267x [0.263, 0.270] (n=3) | 0.247x [0.245, 0.250] | 0.151x [0.142, 0.154] | 0.125x [0.118, 0.129] | n/a | `730c90541ee0` | 3682/443/63 (+132 timeout) | 3638/436/64 (+148 timeout, 1 invalid) | 4/3167 shared mutants classified differently; Oximut outcomes differ between rounds; Stryker outcomes differ between rounds |
| es-toolkit | 4 | AMD EPYC 9V74 80-Core Processor | 4320 / 4287 | 248.9 | 816.5 | 0.321x [0.227, 0.326] (n=3) | 0.291x [0.196, 0.303] | 0.148x [0.141, 0.151] | 0.114x [0.113, 0.117] | n/a | `730c90541ee0` | 3682/443/63 (+132 timeout) | 3639/430/63 (+155 timeout) | 9/3167 shared mutants classified differently; Oximut outcomes differ between rounds; Stryker outcomes differ between rounds |
| es-toolkit-no-globalthis | 2 | Intel(R) Xeon(R) 6975P-C | 4283 / 4250 | 238.6 | 972.6 | 0.248x [0.245, 0.249] (n=3) | 0.206x [0.205, 0.209] | 0.174x [0.171, 0.179] | 0.149x [0.146, 0.149] | n/a | `9dc7eac7d914` | 3646/442/63 (+132 timeout) | 3603/439/63 (+142 timeout, 3 invalid) | 3/3137 shared mutants classified differently; Oximut outcomes differ between rounds; Stryker outcomes differ between rounds |
| es-toolkit-no-globalthis | 4 | AMD EPYC 7763 64-Core Processor | 4283 / 4250 | 296.4 | 1001.4 | 0.299x [0.293, 0.303] (n=3) | 0.274x [0.273, 0.280] | 0.138x [0.127, 0.141] | 0.101x [0.091, 0.110] | n/a | `31e4cc9d1b87` | 3647/441/63 (+132 timeout) | 3603/429/63 (+155 timeout) | 9/3137 shared mutants classified differently; Oximut outcomes differ between rounds; Stryker outcomes differ between rounds |

### Where the time goes

| Project | Workers | Vitest suite s | Oximut mutation-phase share of wall | Oximut mutants on the whole suite | Oximut timeouts | Oximut ms/mutant (wall) | Stryker ms/mutant (wall) | Stryker initial run s | Stryker mutation-phase share of wall |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| hookable | 2 | 0.8 | 86% | 8 | 1 | 25 | 100 | 0.0 | 98% |
| hookable | 4 | 0.5 | 82% | 8 | 1 | 12 | 57 | 0.0 | 94% |
| pathe | 2 | 0.6 | 93% | 30 | 4 | 28 | 90 | 0.0 | 99% |
| pathe | 4 | 0.6 | 92% | 30 | 4 | 23 | 79 | 0.0 | 96% |
| std-env | 2 | 0.6 | 87% | 82 | 0 | 69 | 120 | 0.0 | 91% |
| std-env | 4 | 0.6 | 86% | 82 | 0 | 73 | 112 | 0.0 | 89% |
| tslog | 2 | 1.7 | 95% | 0 | 19 | 65 | 164 | 1.0 | 87% |
| tslog | 4 | 1.2 | 94% | 0 | 19 | 36 | 93 | 1.0 | 76% |
| ufo | 2 | 1.9 | 87% | 0 | 0 | 29 | 96 | 1.0 | 89% |
| ufo | 4 | 2.3 | 87% | 0 | 0 | 29 | 103 | 2.0 | 82% |
| es-toolkit | 2 | 37.7 | 78% | 7 | 132 | 88 | 336 | 40.0 | 100% |
| es-toolkit | 4 | 30.2 | 79% | 7 | 132 | 58 | 190 | 30.0 | 96% |
| es-toolkit-no-globalthis | 2 | 26.1 | 77% | 0 | 132 | 56 | 229 | 27.0 | 93% |
| es-toolkit-no-globalthis | 4 | 38.2 | 78% | 0 | 132 | 69 | 236 | 40.0 | 96% |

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
| es-toolkit | 2 | 4320 | 4287 | 3167 | 1153 | 1120 | 3163/3167 | 88.3% | 88.3% |
| es-toolkit | 4 | 4320 | 4287 | 3167 | 1153 | 1120 | 3158/3167 | 88.3% | 88.5% |
| es-toolkit-no-globalthis | 2 | 4283 | 4250 | 3137 | 1146 | 1113 | 3134/3137 | 88.2% | 88.2% |
| es-toolkit-no-globalthis | 4 | 4283 | 4250 | 3137 | 1146 | 1113 | 3128/3137 | 88.2% | 88.4% |

### Flags

- **pathe x2**: 1/388 shared mutants classified differently
- **pathe x4**: 1/388 shared mutants classified differently
- **std-env x2**: wall ratio above the 0.5x target; 18/91 shared mutants classified differently; test selection fell back to the whole suite for 82/99 mutants (outside-test-execution)
- **std-env x4**: wall ratio above the 0.5x target; 18/91 shared mutants classified differently; test selection fell back to the whole suite for 82/99 mutants (outside-test-execution)
- **es-toolkit x2**: 4/3167 shared mutants classified differently; Oximut outcomes differ between rounds; Stryker outcomes differ between rounds
- **es-toolkit x4**: 9/3167 shared mutants classified differently; Oximut outcomes differ between rounds; Stryker outcomes differ between rounds
- **es-toolkit-no-globalthis x2**: 3/3137 shared mutants classified differently; Oximut outcomes differ between rounds; Stryker outcomes differ between rounds
- **es-toolkit-no-globalthis x4**: 9/3137 shared mutants classified differently; Oximut outcomes differ between rounds; Stryker outcomes differ between rounds
