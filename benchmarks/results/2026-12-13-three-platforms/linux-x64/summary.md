## Multi-project benchmark: Oximut (default flags) vs StrykerJS

Ratios are Oximut / Stryker, paired per round: below 1 means Oximut is faster or cheaper. `n` is the number of paired rounds behind the interval. K/S/NC is killed / survived / no-coverage (timeouts are appended when present). Each cell ran on its own GitHub runner, so compare ratios within a row, not walls across rows.

Scope: matched. `matched` limits Stryker to the operators that correspond to Oximut's families (every operator except `CallExpression`, which is not an operator Oximut mirrors); the tools still generate different mutants, so the mutant counts are shown.

Platform: Linux x86_64.

### Start-up dominated: small scopes (parity corpus)

| Project | Workers | CPU | Mutants Oximut / Stryker | Oximut wall s | Stryker wall s | Wall ratio [95% CI] | CPU ratio [95% CI] | RSS ratio [95% CI] | Pss ratio [95% CI] | Footprint ratio [95% CI] | Oximut outcome sha | Oximut K/S/NC | Stryker K/S/NC | Flags |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| hookable | 2 | AMD EPYC 7763 64-Core Processor | 339 / 336 | 7.6 | 32.6 | 0.233x [0.228, 0.235] (n=5) | 0.213x [0.210, 0.214] | 0.644x [0.608, 0.653] | 0.489x [0.472, 0.502] | n/a | `79e23ca9f7d0` | 210/100/28 (+1 timeout) | 209/99/27 (+1 timeout) | - |
| hookable | 4 | AMD EPYC 7763 64-Core Processor | 339 / 336 | 6.3 | 28.3 | 0.224x [0.221, 0.235] (n=5) | 0.208x [0.207, 0.213] | 0.539x [0.525, 0.545] | 0.421x [0.405, 0.428] | n/a | `79e23ca9f7d0` | 210/100/28 (+1 timeout) | 209/99/27 (+1 timeout) | - |
| pathe | 2 | Intel(R) Xeon(R) 6975P-C | 498 / 484 | 12.8 | 42.4 | 0.301x [0.299, 0.302] (n=5) | 0.257x [0.255, 0.258] | 0.551x [0.542, 0.598] | 0.474x [0.448, 0.525] | n/a | `6830e3d3c7a7` | 436/55/3 (+4 timeout) | 420/55/3 (+4 timeout, 2 invalid) | 1/388 shared mutants classified differently |
| pathe | 4 | Intel(R) Xeon(R) 6975P-C | 498 / 484 | 10.8 | 38.3 | 0.282x [0.278, 0.289] (n=5) | 0.277x [0.273, 0.283] | 0.515x [0.482, 0.537] | 0.441x [0.412, 0.445] | n/a | `6830e3d3c7a7` | 436/55/3 (+4 timeout) | 420/55/3 (+4 timeout, 2 invalid) | 1/388 shared mutants classified differently |
| std-env | 2 | Intel(R) Xeon(R) 6975P-C | 99 / 100 | 2.7 | 7.4 | 0.355x [0.347, 0.363] (n=5) | 0.305x [0.303, 0.308] | 0.546x [0.541, 0.561] | 0.453x [0.448, 0.458] | n/a | `94b8c5639d5e` | 95/4/0 | 75/5/0 (+20 invalid) | 18/91 shared mutants classified differently; test selection fell back to the whole suite for 82/99 mutants (outside-test-execution) |
| std-env | 4 | Intel(R) Xeon(R) 6975P-C | 99 / 100 | 2.3 | 7.0 | 0.322x [0.318, 0.332] (n=5) | 0.304x [0.302, 0.308] | 0.433x [0.431, 0.446] | 0.342x [0.338, 0.353] | n/a | `94b8c5639d5e` | 95/4/0 | 75/5/0 (+20 invalid) | 18/91 shared mutants classified differently; test selection fell back to the whole suite for 82/99 mutants (outside-test-execution) |
| tslog | 2 | AMD EPYC 7763 64-Core Processor | 848 / 846 | 54.8 | 144.3 | 0.380x [0.377, 0.387] (n=5) | 0.340x [0.334, 0.346] | 0.667x [0.651, 0.734] | 0.596x [0.562, 0.618] | n/a | `307ba421e2f3` | 562/225/42 (+19 timeout) | 558/225/41 (+22 timeout) | - |
| tslog | 4 | Intel(R) Xeon(R) 6975P-C | 848 / 846 | 28.7 | 75.0 | 0.379x [0.372, 0.386] (n=5) | 0.336x [0.331, 0.340] | 0.601x [0.577, 0.610] | 0.561x [0.527, 0.572] | n/a | `307ba421e2f3` | 562/225/42 (+19 timeout) | 558/225/41 (+22 timeout) | - |
| ufo | 2 | Intel(R) Xeon(R) 6975P-C | 723 / 706 | 13.8 | 56.8 | 0.243x [0.242, 0.247] (n=5) | 0.209x [0.208, 0.214] | 0.729x [0.695, 0.742] | 0.590x [0.574, 0.600] | n/a | `e583f49132ea` | 607/74/42 | 590/74/42 | - |
| ufo | 4 | Intel(R) Xeon(R) 6975P-C | 723 / 706 | 11.5 | 51.4 | 0.222x [0.220, 0.227] (n=5) | 0.202x [0.200, 0.205] | 0.523x [0.495, 0.577] | 0.412x [0.407, 0.451] | n/a | `e583f49132ea` | 607/74/42 | 590/74/42 | - |

### Per-mutant dominated: large scopes

| Project | Workers | CPU | Mutants Oximut / Stryker | Oximut wall s | Stryker wall s | Wall ratio [95% CI] | CPU ratio [95% CI] | RSS ratio [95% CI] | Pss ratio [95% CI] | Footprint ratio [95% CI] | Oximut outcome sha | Oximut K/S/NC | Stryker K/S/NC | Flags |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| es-toolkit | 2 | Intel(R) Xeon(R) 6975P-C | 4320 / 4287 | 200.2 | 963.1 | 0.206x [0.199, 0.208] (n=3) | 0.163x [0.155, 0.164] | 0.187x [0.184, 0.187] | 0.162x [0.159, 0.162] | n/a | `730c90541ee0` | 3682/443/63 (+132 timeout) | 3639/440/63 (+142 timeout, 3 invalid) | 3/3167 shared mutants classified differently; Stryker outcomes differ between rounds |
| es-toolkit | 4 | AMD EPYC 9V74 80-Core Processor | 4320 / 4287 | 197.8 | 790.7 | 0.250x [0.245, 0.255] (n=3) | 0.210x [0.206, 0.216] | 0.142x [0.141, 0.145] | 0.109x [0.107, 0.111] | n/a | `730c90541ee0` | 3682/443/63 (+132 timeout) | 3639/430/63 (+155 timeout) | 9/3167 shared mutants classified differently |
| es-toolkit-no-globalthis | 2 | Intel(R) Xeon(R) 6975P-C | 4283 / 4250 | 184.2 | 955.2 | 0.191x [0.186, 0.197] (n=3) | 0.151x [0.146, 0.155] | 0.155x [0.150, 0.160] | 0.144x [0.139, 0.148] | n/a | `31e4cc9d1b87` | 3647/441/63 (+132 timeout) | 3604/438/63 (+142 timeout, 3 invalid) | 3/3137 shared mutants classified differently; Oximut outcomes differ between rounds; Stryker outcomes differ between rounds |
| es-toolkit-no-globalthis | 4 | Intel(R) Xeon(R) 6975P-C | 4283 / 4250 | 132.4 | 632.1 | 0.210x [0.209, 0.210] (n=3) | 0.168x [0.168, 0.169] | 0.116x [0.106, 0.121] | 0.102x [0.095, 0.111] | n/a | `31e4cc9d1b87` | 3647/441/63 (+132 timeout) | 3603/429/63 (+155 timeout) | 9/3137 shared mutants classified differently; Oximut outcomes differ between rounds; Stryker outcomes differ between rounds |

### Where the time goes

| Project | Workers | Vitest suite s | Oximut mutation-phase share of wall | Oximut mutants on the whole suite | Oximut timeouts | Oximut ms/mutant (wall) | Stryker ms/mutant (wall) | Stryker initial run s | Stryker mutation-phase share of wall |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| hookable | 2 | 0.7 | 88% | 8 | 1 | 22 | 97 | 0.0 | 95% |
| hookable | 4 | 0.8 | 86% | 8 | 1 | 19 | 84 | 0.0 | 95% |
| pathe | 2 | 0.5 | 94% | 30 | 4 | 26 | 88 | 0.0 | 98% |
| pathe | 4 | 0.6 | 93% | 30 | 4 | 22 | 79 | 0.0 | 97% |
| std-env | 2 | 0.4 | 83% | 82 | 0 | 27 | 74 | 0.0 | 90% |
| std-env | 4 | 0.4 | 79% | 82 | 0 | 23 | 70 | 0.0 | 86% |
| tslog | 2 | 1.8 | 96% | 0 | 19 | 65 | 171 | 1.0 | 83% |
| tslog | 4 | 1.2 | 95% | 0 | 19 | 34 | 89 | 1.0 | 80% |
| ufo | 2 | 1.6 | 89% | 0 | 0 | 19 | 80 | 1.0 | 98% |
| ufo | 4 | 1.7 | 89% | 0 | 0 | 16 | 73 | 1.0 | 98% |
| es-toolkit | 2 | 27.0 | 92% | 7 | 132 | 46 | 225 | 27.0 | 98% |
| es-toolkit | 4 | 30.1 | 92% | 7 | 132 | 46 | 184 | 32.0 | 97% |
| es-toolkit-no-globalthis | 2 | 26.1 | 91% | 0 | 132 | 43 | 225 | 27.0 | 96% |
| es-toolkit-no-globalthis | 4 | 24.9 | 91% | 0 | 132 | 31 | 149 | 26.0 | 95% |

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
| es-toolkit | 2 | 4320 | 4287 | 3167 | 1153 | 1120 | 3164/3167 | 88.3% | 88.3% |
| es-toolkit | 4 | 4320 | 4287 | 3167 | 1153 | 1120 | 3158/3167 | 88.3% | 88.5% |
| es-toolkit-no-globalthis | 2 | 4283 | 4250 | 3137 | 1146 | 1113 | 3134/3137 | 88.2% | 88.2% |
| es-toolkit-no-globalthis | 4 | 4283 | 4250 | 3137 | 1146 | 1113 | 3128/3137 | 88.2% | 88.4% |

### Flags

- **pathe x2**: 1/388 shared mutants classified differently
- **pathe x4**: 1/388 shared mutants classified differently
- **std-env x2**: 18/91 shared mutants classified differently; test selection fell back to the whole suite for 82/99 mutants (outside-test-execution)
- **std-env x4**: 18/91 shared mutants classified differently; test selection fell back to the whole suite for 82/99 mutants (outside-test-execution)
- **es-toolkit x2**: 3/3167 shared mutants classified differently; Stryker outcomes differ between rounds
- **es-toolkit x4**: 9/3167 shared mutants classified differently
- **es-toolkit-no-globalthis x2**: 3/3137 shared mutants classified differently; Oximut outcomes differ between rounds; Stryker outcomes differ between rounds
- **es-toolkit-no-globalthis x4**: 9/3137 shared mutants classified differently; Oximut outcomes differ between rounds; Stryker outcomes differ between rounds
