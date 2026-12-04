## Multi-project benchmark: Oximut (default flags) vs StrykerJS

Ratios are Oximut / Stryker, paired per round: below 1 means Oximut is faster or cheaper. `n` is the number of paired rounds behind the interval. K/S/NC is killed / survived / no-coverage (timeouts are appended when present). Each cell ran on its own GitHub runner, so compare ratios within a row, not walls across rows.

Scope: matched. `matched` limits Stryker to the operators that correspond to Oximut's families (every operator except `CallExpression`, which is not an operator Oximut mirrors); the tools still generate different mutants, so the mutant counts are shown.

Platform: Linux x86_64.

### Start-up dominated: small scopes (parity corpus)

| Project | Workers | CPU | Mutants Oximut / Stryker | Oximut wall s | Stryker wall s | Wall ratio [95% CI] | CPU ratio [95% CI] | RSS ratio [95% CI] | Pss ratio [95% CI] | Oximut outcome sha | Oximut K/S/NC | Stryker K/S/NC | Flags |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| hookable | 2 | Intel(R) Xeon(R) 6975P-C | 339 / 336 | 5.1 | 19.9 | 0.256x [0.253, 0.257] (n=5) | 0.219x [0.218, 0.221] | 0.964x [0.859, 0.969] | 0.698x [0.639, 0.702] | `79e23ca9f7d0` | 210/100/28 (+1 timeout) | 209/99/27 (+1 timeout) | - |
| hookable | 4 | Intel(R) Xeon(R) 6975P-C | 339 / 336 | 4.6 | 18.4 | 0.252x [0.249, 0.253] (n=5) | 0.207x [0.206, 0.207] | 0.687x [0.648, 0.705] | 0.501x [0.492, 0.520] | `79e23ca9f7d0` | 210/100/28 (+1 timeout) | 209/99/27 (+1 timeout) | - |
| pathe | 2 | Intel(R) Xeon(R) 6975P-C | 498 / 484 | 24.2 | 46.0 | 0.525x [0.520, 0.540] (n=5) | 0.458x [0.447, 0.467] | 0.780x [0.759, 0.787] | 0.641x [0.629, 0.642] | `6830e3d3c7a7` | 436/55/3 (+4 timeout) | 420/55/3 (+4 timeout, 2 invalid) | wall ratio above the 0.5x target; 1/388 shared mutants classified differently |
| pathe | 4 | Intel(R) Xeon(R) 6975P-C | 498 / 484 | 20.0 | 39.9 | 0.501x [0.484, 0.509] (n=5) | 0.498x [0.480, 0.507] | 0.568x [0.564, 0.585] | 0.450x [0.445, 0.476] | `6830e3d3c7a7` | 436/55/3 (+4 timeout) | 420/55/3 (+4 timeout, 2 invalid) | wall ratio above the 0.5x target; 1/388 shared mutants classified differently |
| std-env | 2 | Intel(R) Xeon(R) 6975P-C | 99 / 100 | 4.0 | 7.9 | 0.515x [0.484, 0.523] (n=5) | 0.456x [0.439, 0.460] | 0.931x [0.921, 0.935] | 0.690x [0.679, 0.695] | `94b8c5639d5e` | 95/4/0 | 75/5/0 (+20 invalid) | wall ratio above the 0.5x target; 18/91 shared mutants classified differently; test selection fell back to the whole suite for 82/99 mutants (outside-test-execution) |
| std-env | 4 | Intel(R) Xeon(R) 6975P-C | 99 / 100 | 3.7 | 7.0 | 0.521x [0.493, 0.535] (n=5) | 0.506x [0.502, 0.511] | 1.122x [1.114, 1.138] | 0.786x [0.778, 0.807] | `94b8c5639d5e` | 95/4/0 | 75/5/0 (+20 invalid) | wall ratio above the 0.5x target; 18/91 shared mutants classified differently; test selection fell back to the whole suite for 82/99 mutants (outside-test-execution) |
| tslog | 2 | AMD EPYC 9V45 96-Core Processor | 848 / 846 | 47.0 | 95.4 | 0.487x [0.473, 0.507] (n=5) | 0.431x [0.418, 0.451] | 0.916x [0.894, 0.925] | 0.718x [0.706, 0.742] | `307ba421e2f3` | 562/225/42 (+19 timeout) | 558/225/41 (+22 timeout) | - |
| tslog | 4 | AMD EPYC 9V45 96-Core Processor | 848 / 846 | 42.1 | 77.0 | 0.544x [0.533, 0.579] (n=5) | 0.474x [0.467, 0.506] | 0.830x [0.808, 0.845] | 0.704x [0.698, 0.727] | `307ba421e2f3` | 562/225/42 (+19 timeout) | 558/225/41 (+22 timeout) | wall ratio above the 0.5x target |
| ufo | 2 | INTEL(R) XEON(R) PLATINUM 8573C | 723 / 706 | 25.8 | 78.7 | 0.328x [0.326, 0.336] (n=5) | 0.292x [0.290, 0.300] | 1.041x [1.032, 1.064] | 0.759x [0.745, 0.791] | `e583f49132ea` | 607/74/42 | 590/74/42 | - |
| ufo | 4 | AMD EPYC 9V45 96-Core Processor | 723 / 706 | 16.8 | 50.8 | 0.326x [0.319, 0.345] (n=5) | 0.304x [0.299, 0.322] | 0.760x [0.691, 0.780] | 0.556x [0.555, 0.587] | `e583f49132ea` | 607/74/42 | 590/74/42 | - |

### Per-mutant dominated: large scopes

| Project | Workers | CPU | Mutants Oximut / Stryker | Oximut wall s | Stryker wall s | Wall ratio [95% CI] | CPU ratio [95% CI] | RSS ratio [95% CI] | Pss ratio [95% CI] | Oximut outcome sha | Oximut K/S/NC | Stryker K/S/NC | Flags |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| es-toolkit | 2 | Intel(R) Xeon(R) 6975P-C | 4320 / 4287 | 481.3 | 963.3 | 0.500x [0.498, 0.500] (n=3) | 0.394x [0.391, 0.395] | 0.468x [0.464, 0.482] | 0.444x [0.439, 0.458] | `1b64fb9bce96` | 3680/445/63 (+132 timeout) | 3639/440/63 (+142 timeout, 3 invalid) | 3/3167 shared mutants classified differently; Oximut outcomes differ between rounds; Stryker outcomes differ between rounds |
| es-toolkit | 4 | AMD EPYC 7763 64-Core Processor | 4320 / 4287 | 596.0 | 1006.5 | 0.578x [0.572, 0.597] (n=3) | 0.495x [0.495, 0.518] | 0.316x [0.295, 0.332] | 0.280x [0.261, 0.295] | `75c24b52f5cd` | 3681/444/63 (+132 timeout) | 3639/430/63 (+155 timeout) | wall ratio above the 0.5x target; 9/3167 shared mutants classified differently; Oximut outcomes differ between rounds |
| es-toolkit-no-globalthis | 2 | AMD EPYC 9V45 96-Core Processor | 4283 / 4250 | 459.0 | 920.8 | 0.496x [0.495, 0.503] (n=3) | 0.404x [0.400, 0.412] | 0.438x [0.437, 0.448] | 0.413x [0.412, 0.424] | `9dc7eac7d914` | 3646/442/63 (+132 timeout) | 3604/438/63 (+142 timeout, 3 invalid) | 3/3137 shared mutants classified differently; Oximut outcomes differ between rounds; Stryker outcomes differ between rounds |
| es-toolkit-no-globalthis | 4 | Intel(R) Xeon(R) 6975P-C | 4283 / 4250 | 365.5 | 666.9 | 0.551x [0.536, 0.552] (n=3) | 0.448x [0.441, 0.452] | 0.284x [0.280, 0.285] | 0.250x [0.246, 0.250] | `64b821bfea53` | 3645/443/63 (+132 timeout) | 3604/428/63 (+155 timeout) | wall ratio above the 0.5x target; 9/3137 shared mutants classified differently; Oximut outcomes differ between rounds; Stryker outcomes differ between rounds |

### Where the time goes

| Project | Workers | Vitest suite s | Oximut mutation-phase share of wall | Oximut mutants on the whole suite | Oximut timeouts | Oximut ms/mutant (wall) | Stryker ms/mutant (wall) | Stryker initial run s | Stryker mutation-phase share of wall |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| hookable | 2 | 0.5 | 85% | 8 | 1 | 15 | 59 | 0.0 | 95% |
| hookable | 4 | 0.5 | 86% | 8 | 1 | 14 | 55 | 0.0 | 98% |
| pathe | 2 | 0.6 | 92% | 64 | 4 | 49 | 95 | 0.0 | 96% |
| pathe | 4 | 0.6 | 92% | 64 | 4 | 40 | 82 | 0.0 | 98% |
| std-env | 2 | 0.4 | 83% | 82 | 0 | 40 | 79 | 0.0 | 89% |
| std-env | 4 | 0.4 | 83% | 82 | 0 | 37 | 70 | 0.0 | 85% |
| tslog | 2 | 1.2 | 96% | n/a | 19 | 55 | 113 | 1.0 | 63% |
| tslog | 4 | 1.2 | 103% | n/a | 19 | 50 | 91 | 1.0 | 78% |
| ufo | 2 | 2.1 | 89% | 38 | 0 | 36 | 112 | 2.0 | 76% |
| ufo | 4 | 1.6 | 88% | 38 | 0 | 23 | 72 | 1.0 | 102% |
| es-toolkit | 2 | 26.5 | 90% | 247 | 132 | 111 | 225 | 28.0 | 100% |
| es-toolkit | 4 | 38.7 | 85% | 247 | 132 | 138 | 235 | 40.0 | 95% |
| es-toolkit-no-globalthis | 2 | 23.7 | 86% | 240 | 132 | 107 | 217 | 24.0 | 91% |
| es-toolkit-no-globalthis | 4 | 26.3 | 88% | 240 | 132 | 85 | 157 | 27.0 | 99% |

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
| es-toolkit | 4 | 4320 | 4287 | 3167 | 1153 | 1120 | 3158/3167 | 88.3% | 88.5% |
| es-toolkit-no-globalthis | 2 | 4283 | 4250 | 3137 | 1146 | 1113 | 3134/3137 | 88.2% | 88.2% |
| es-toolkit-no-globalthis | 4 | 4283 | 4250 | 3137 | 1146 | 1113 | 3128/3137 | 88.2% | 88.4% |

### Flags

- **pathe x2**: wall ratio above the 0.5x target; 1/388 shared mutants classified differently
- **pathe x4**: wall ratio above the 0.5x target; 1/388 shared mutants classified differently
- **std-env x2**: wall ratio above the 0.5x target; 18/91 shared mutants classified differently; test selection fell back to the whole suite for 82/99 mutants (outside-test-execution)
- **std-env x4**: wall ratio above the 0.5x target; 18/91 shared mutants classified differently; test selection fell back to the whole suite for 82/99 mutants (outside-test-execution)
- **tslog x4**: wall ratio above the 0.5x target
- **es-toolkit x2**: 3/3167 shared mutants classified differently; Oximut outcomes differ between rounds; Stryker outcomes differ between rounds
- **es-toolkit x4**: wall ratio above the 0.5x target; 9/3167 shared mutants classified differently; Oximut outcomes differ between rounds
- **es-toolkit-no-globalthis x2**: 3/3137 shared mutants classified differently; Oximut outcomes differ between rounds; Stryker outcomes differ between rounds
- **es-toolkit-no-globalthis x4**: wall ratio above the 0.5x target; 9/3137 shared mutants classified differently; Oximut outcomes differ between rounds; Stryker outcomes differ between rounds

