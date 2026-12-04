## Multi-project benchmark: Oximut (default flags) vs StrykerJS

Ratios are Oximut / Stryker, paired per round: below 1 means Oximut is faster or cheaper. `n` is the number of paired rounds behind the interval. K/S/NC is killed / survived / no-coverage (timeouts are appended when present). Each cell ran on its own GitHub runner, so compare ratios within a row, not walls across rows.

Scope: matched. `matched` limits Stryker to the operators that correspond to Oximut's families (every operator except `CallExpression`, which is not an operator Oximut mirrors); the tools still generate different mutants, so the mutant counts are shown.

Platform: Linux aarch64.

### Start-up dominated: small scopes (parity corpus)

| Project | Workers | CPU | Mutants Oximut / Stryker | Oximut wall s | Stryker wall s | Wall ratio [95% CI] | CPU ratio [95% CI] | RSS ratio [95% CI] | Pss ratio [95% CI] | Oximut outcome sha | Oximut K/S/NC | Stryker K/S/NC | Flags |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| hookable | 2 | Neoverse-N2 | 339 / 336 | 6.7 | 23.9 | 0.278x [0.274, 0.279] (n=5) | 0.251x [0.249, 0.252] | 0.943x [0.881, 0.961] | 0.666x [0.658, 0.683] | `79e23ca9f7d0` | 210/100/28 (+1 timeout) | 209/99/27 (+1 timeout) | - |
| hookable | 4 | Neoverse-N2 | 339 / 336 | 5.6 | 19.5 | 0.292x [0.281, 0.293] (n=5) | 0.252x [0.248, 0.253] | 0.697x [0.657, 0.706] | 0.509x [0.493, 0.519] | `79e23ca9f7d0` | 210/100/28 (+1 timeout) | 209/99/27 (+1 timeout) | - |
| pathe | 2 | Neoverse-N2 | 498 / 484 | 32.2 | 51.6 | 0.623x [0.611, 0.633] (n=5) | 0.562x [0.548, 0.570] | 0.815x [0.800, 0.831] | 0.666x [0.649, 0.682] | `6830e3d3c7a7` | 436/55/3 (+4 timeout) | 420/55/3 (+4 timeout, 2 invalid) | wall ratio above the 0.5x target; 1/388 shared mutants classified differently |
| pathe | 4 | Neoverse-N2 | 498 / 484 | 22.9 | 40.8 | 0.561x [0.551, 0.571] (n=5) | 0.559x [0.545, 0.568] | 0.562x [0.547, 0.569] | 0.447x [0.428, 0.458] | `6830e3d3c7a7` | 436/55/3 (+4 timeout) | 420/55/3 (+4 timeout, 2 invalid) | wall ratio above the 0.5x target; 1/388 shared mutants classified differently |
| std-env | 2 | Neoverse-N2 | 99 / 100 | 6.0 | 9.5 | 0.628x [0.617, 0.758] (n=5) | 0.569x [0.564, 0.596] | 0.946x [0.939, 0.950] | 0.710x [0.705, 0.714] | `94b8c5639d5e` | 95/4/0 | 75/5/0 (+20 invalid) | wall ratio above the 0.5x target; 18/91 shared mutants classified differently; test selection fell back to the whole suite for 82/99 mutants (outside-test-execution) |
| std-env | 4 | Neoverse-N2 | 99 / 100 | 4.9 | 7.5 | 0.670x [0.599, 0.673] (n=5) | 0.617x [0.581, 0.633] | 1.131x [1.119, 1.145] | 0.801x [0.790, 0.818] | `94b8c5639d5e` | 95/4/0 | 75/5/0 (+20 invalid) | wall ratio above the 0.5x target; 18/91 shared mutants classified differently; test selection fell back to the whole suite for 82/99 mutants (outside-test-execution) |
| tslog | 2 | Neoverse-N2 | 848 / 846 | 55.2 | 109.5 | 0.506x [0.494, 0.526] (n=5) | 0.444x [0.434, 0.464] | 0.960x [0.944, 0.977] | 0.755x [0.731, 0.763] | `307ba421e2f3` | 562/225/42 (+19 timeout) | 558/225/41 (+22 timeout) | wall ratio above the 0.5x target |
| tslog | 4 | Neoverse-N2 | 848 / 846 | 42.0 | 78.4 | 0.533x [0.519, 0.580] (n=5) | 0.465x [0.454, 0.502] | 0.848x [0.796, 0.857] | 0.731x [0.665, 0.748] | `307ba421e2f3` | 562/225/42 (+19 timeout) | 558/225/41 (+22 timeout) | wall ratio above the 0.5x target |
| ufo | 2 | Neoverse-N2 | 723 / 706 | 25.1 | 68.8 | 0.366x [0.363, 0.369] (n=5) | 0.335x [0.331, 0.340] | 1.041x [1.006, 1.067] | 0.813x [0.753, 0.815] | `e583f49132ea` | 607/74/42 | 590/74/42 | - |
| ufo | 4 | Neoverse-N2 | 723 / 706 | 17.2 | 51.4 | 0.341x [0.334, 0.345] (n=5) | 0.314x [0.308, 0.319] | 0.753x [0.735, 0.779] | 0.562x [0.553, 0.597] | `e583f49132ea` | 607/74/42 | 590/74/42 | - |

### Per-mutant dominated: large scopes

| Project | Workers | CPU | Mutants Oximut / Stryker | Oximut wall s | Stryker wall s | Wall ratio [95% CI] | CPU ratio [95% CI] | RSS ratio [95% CI] | Pss ratio [95% CI] | Oximut outcome sha | Oximut K/S/NC | Stryker K/S/NC | Flags |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| es-toolkit | 2 | Neoverse-N2 | 4320 / 4287 | 573.4 | 1086.7 | 0.528x [0.522, 0.537] (n=3) | 0.434x [0.432, 0.443] | 0.536x [0.472, 0.551] | 0.511x [0.449, 0.529] | `730c90541ee0` | 3682/443/63 (+132 timeout) | 3639/440/63 (+142 timeout, 3 invalid) | wall ratio above the 0.5x target; 3/3167 shared mutants classified differently; Oximut outcomes differ between rounds; Stryker outcomes differ between rounds |
| es-toolkit | 4 | Neoverse-N2 | 4320 / 4287 | 444.4 | 753.9 | 0.590x [0.588, 0.598] (n=3) | 0.491x [0.489, 0.493] | 0.261x [0.261, 0.283] | 0.230x [0.223, 0.243] | `730c90541ee0` | 3682/443/63 (+132 timeout) | 3637/432/64 (+154 timeout) | wall ratio above the 0.5x target; 8/3167 shared mutants classified differently; Oximut outcomes differ between rounds; Stryker outcomes differ between rounds |
| es-toolkit-no-globalthis | 2 | Neoverse-N2 | 4283 / 4250 | 567.9 | 1091.1 | 0.510x [0.508, 0.520] (n=3) | 0.423x [0.421, 0.429] | 0.431x [0.426, 0.436] | 0.406x [0.402, 0.406] | `31e4cc9d1b87` | 3647/441/63 (+132 timeout) | 3604/438/63 (+142 timeout, 3 invalid) | wall ratio above the 0.5x target; 3/3137 shared mutants classified differently; Stryker outcomes differ between rounds |
| es-toolkit-no-globalthis | 4 | Neoverse-N2 | 4283 / 4250 | 415.0 | 719.3 | 0.577x [0.568, 0.589] (n=3) | 0.480x [0.474, 0.485] | 0.252x [0.243, 0.253] | 0.212x [0.211, 0.212] | `31e4cc9d1b87` | 3647/441/63 (+132 timeout) | 3604/429/63 (+154 timeout) | wall ratio above the 0.5x target; 4/3137 shared mutants classified differently; Oximut outcomes differ between rounds; Stryker outcomes differ between rounds |

### Where the time goes

| Project | Workers | Vitest suite s | Oximut mutation-phase share of wall | Oximut mutants on the whole suite | Oximut timeouts | Oximut ms/mutant (wall) | Stryker ms/mutant (wall) | Stryker initial run s | Stryker mutation-phase share of wall |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| hookable | 2 | 0.6 | 88% | 8 | 1 | 20 | 71 | 0.0 | 96% |
| hookable | 4 | 0.6 | 83% | 8 | 1 | 17 | 58 | 0.0 | 97% |
| pathe | 2 | 0.7 | 95% | 64 | 4 | 65 | 107 | 0.0 | 97% |
| pathe | 4 | 0.7 | 95% | 64 | 4 | 46 | 84 | 0.0 | 96% |
| std-env | 2 | 0.5 | 90% | 82 | 0 | 60 | 95 | 0.0 | 84% |
| std-env | 4 | 0.5 | 85% | 82 | 0 | 50 | 75 | 0.0 | 80% |
| tslog | 2 | 1.5 | 96% | n/a | 19 | 65 | 129 | 1.0 | 55% |
| tslog | 4 | 1.5 | 89% | n/a | 19 | 49 | 93 | 1.0 | 77% |
| ufo | 2 | 2.1 | 88% | 38 | 0 | 35 | 98 | 2.0 | 87% |
| ufo | 4 | 2.0 | 94% | 38 | 0 | 24 | 73 | 2.0 | 103% |
| es-toolkit | 2 | 32.8 | 88% | 247 | 132 | 133 | 253 | 33.0 | 99% |
| es-toolkit | 4 | 32.9 | 91% | 247 | 132 | 103 | 176 | 35.0 | 96% |
| es-toolkit-no-globalthis | 2 | 33.1 | 89% | 240 | 132 | 133 | 257 | 34.0 | 99% |
| es-toolkit-no-globalthis | 4 | 33.7 | 91% | 240 | 132 | 97 | 169 | 34.0 | 92% |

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
| es-toolkit | 4 | 4320 | 4287 | 3167 | 1153 | 1120 | 3159/3167 | 88.3% | 88.4% |
| es-toolkit-no-globalthis | 2 | 4283 | 4250 | 3137 | 1146 | 1113 | 3134/3137 | 88.2% | 88.2% |
| es-toolkit-no-globalthis | 4 | 4283 | 4250 | 3137 | 1146 | 1113 | 3133/3137 | 88.2% | 88.4% |

### Flags

- **pathe x2**: wall ratio above the 0.5x target; 1/388 shared mutants classified differently
- **pathe x4**: wall ratio above the 0.5x target; 1/388 shared mutants classified differently
- **std-env x2**: wall ratio above the 0.5x target; 18/91 shared mutants classified differently; test selection fell back to the whole suite for 82/99 mutants (outside-test-execution)
- **std-env x4**: wall ratio above the 0.5x target; 18/91 shared mutants classified differently; test selection fell back to the whole suite for 82/99 mutants (outside-test-execution)
- **tslog x2**: wall ratio above the 0.5x target
- **tslog x4**: wall ratio above the 0.5x target
- **es-toolkit x2**: wall ratio above the 0.5x target; 3/3167 shared mutants classified differently; Oximut outcomes differ between rounds; Stryker outcomes differ between rounds
- **es-toolkit x4**: wall ratio above the 0.5x target; 8/3167 shared mutants classified differently; Oximut outcomes differ between rounds; Stryker outcomes differ between rounds
- **es-toolkit-no-globalthis x2**: wall ratio above the 0.5x target; 3/3137 shared mutants classified differently; Stryker outcomes differ between rounds
- **es-toolkit-no-globalthis x4**: wall ratio above the 0.5x target; 4/3137 shared mutants classified differently; Oximut outcomes differ between rounds; Stryker outcomes differ between rounds

