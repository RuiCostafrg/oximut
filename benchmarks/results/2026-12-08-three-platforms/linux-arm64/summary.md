## Multi-project benchmark: Oximut (default flags) vs StrykerJS

Ratios are Oximut / Stryker, paired per round: below 1 means Oximut is faster or cheaper. `n` is the number of paired rounds behind the interval. K/S/NC is killed / survived / no-coverage (timeouts are appended when present). Each cell ran on its own GitHub runner, so compare ratios within a row, not walls across rows.

Scope: matched. `matched` limits Stryker to the operators that correspond to Oximut's families (every operator except `CallExpression`, which is not an operator Oximut mirrors); the tools still generate different mutants, so the mutant counts are shown.

Platform: Linux aarch64.

### Start-up dominated: small scopes (parity corpus)

| Project | Workers | CPU | Mutants Oximut / Stryker | Oximut wall s | Stryker wall s | Wall ratio [95% CI] | CPU ratio [95% CI] | RSS ratio [95% CI] | Pss ratio [95% CI] | Footprint ratio [95% CI] | Oximut outcome sha | Oximut K/S/NC | Stryker K/S/NC | Flags |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| hookable | 2 | Neoverse-N2 | 339 / 336 | 6.5 | 25.1 | 0.260x [0.253, 0.264] (n=5) | 0.235x [0.226, 0.236] | 0.658x [0.649, 0.668] | 0.532x [0.507, 0.546] | n/a | `79e23ca9f7d0` | 210/100/28 (+1 timeout) | 209/99/27 (+1 timeout) | - |
| hookable | 4 | Neoverse-N2 | 339 / 336 | 5.1 | 19.8 | 0.259x [0.250, 0.263] (n=5) | 0.221x [0.216, 0.231] | 0.547x [0.542, 0.550] | 0.427x [0.423, 0.432] | n/a | `79e23ca9f7d0` | 210/100/28 (+1 timeout) | 209/99/27 (+1 timeout) | - |
| pathe | 2 | Neoverse-N2 | 498 / 484 | 18.7 | 47.9 | 0.388x [0.372, 0.403] (n=5) | 0.347x [0.332, 0.358] | 0.588x [0.555, 0.613] | 0.484x [0.474, 0.522] | n/a | `6830e3d3c7a7` | 436/55/3 (+4 timeout) | 420/55/3 (+4 timeout, 2 invalid) | 1/388 shared mutants classified differently |
| pathe | 4 | Neoverse-V3 | 498 / 484 | 7.9 | 23.4 | 0.334x [0.332, 0.342] (n=5) | 0.325x [0.322, 0.332] | 0.485x [0.481, 0.517] | 0.394x [0.369, 0.415] | n/a | `6830e3d3c7a7` | 436/55/3 (+4 timeout) | 420/55/3 (+4 timeout, 2 invalid) | 1/388 shared mutants classified differently |
| std-env | 2 | Neoverse-V3 | 99 / 100 | 2.8 | 5.3 | 0.528x [0.495, 0.605] (n=5) | 0.462x [0.456, 0.462] | 0.867x [0.856, 0.871] | 0.626x [0.602, 0.637] | n/a | `94b8c5639d5e` | 95/4/0 | 75/5/0 (+20 invalid) | wall ratio above the 0.5x target; 18/91 shared mutants classified differently; test selection fell back to the whole suite for 82/99 mutants (outside-test-execution) |
| std-env | 4 | Neoverse-N2 | 99 / 100 | 4.0 | 7.3 | 0.543x [0.490, 0.556] (n=5) | 0.533x [0.523, 0.542] | 1.060x [1.055, 1.065] | 0.695x [0.681, 0.703] | n/a | `94b8c5639d5e` | 95/4/0 | 75/5/0 (+20 invalid) | wall ratio above the 0.5x target; 18/91 shared mutants classified differently; test selection fell back to the whole suite for 82/99 mutants (outside-test-execution) |
| tslog | 2 | Neoverse-N2 | 848 / 846 | 47.9 | 101.5 | 0.462x [0.435, 0.480] (n=5) | 0.410x [0.379, 0.420] | 0.621x [0.583, 0.642] | 0.562x [0.521, 0.588] | n/a | `307ba421e2f3` | 562/225/42 (+19 timeout) | 558/225/41 (+22 timeout) | - |
| tslog | 4 | Neoverse-N2 | 848 / 846 | 35.8 | 79.4 | 0.454x [0.449, 0.479] (n=5) | 0.417x [0.416, 0.433] | 0.599x [0.593, 0.623] | 0.557x [0.546, 0.583] | n/a | `307ba421e2f3` | 562/225/42 (+19 timeout) | 558/225/41 (+22 timeout) | - |
| ufo | 2 | Neoverse-N2 | 723 / 706 | 21.9 | 65.2 | 0.334x [0.330, 0.359] (n=5) | 0.306x [0.302, 0.325] | 0.773x [0.755, 0.798] | 0.626x [0.613, 0.655] | n/a | `e583f49132ea` | 607/74/42 | 590/74/42 | - |
| ufo | 4 | Neoverse-N2 | 723 / 706 | 14.3 | 49.1 | 0.296x [0.292, 0.310] (n=5) | 0.276x [0.275, 0.289] | 0.580x [0.578, 0.588] | 0.475x [0.468, 0.484] | n/a | `e583f49132ea` | 607/74/42 | 590/74/42 | - |

### Per-mutant dominated: large scopes

| Project | Workers | CPU | Mutants Oximut / Stryker | Oximut wall s | Stryker wall s | Wall ratio [95% CI] | CPU ratio [95% CI] | RSS ratio [95% CI] | Pss ratio [95% CI] | Footprint ratio [95% CI] | Oximut outcome sha | Oximut K/S/NC | Stryker K/S/NC | Flags |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| es-toolkit | 2 | Neoverse-V3 | 4320 / 4287 | 196.9 | 730.2 | 0.270x [0.268, 0.277] (n=3) | 0.218x [0.217, 0.224] | 0.193x [0.181, 0.204] | 0.170x [0.158, 0.176] | n/a | `730c90541ee0` | 3682/443/63 (+132 timeout) | 3639/440/63 (+142 timeout, 3 invalid) | 4/3167 shared mutants classified differently; Stryker outcomes differ between rounds |
| es-toolkit | 4 | Neoverse-N2 | 4320 / 4287 | 233.9 | 770.6 | 0.313x [0.291, 0.313] (n=3) | 0.270x [0.251, 0.274] | 0.175x [0.160, 0.178] | 0.144x [0.129, 0.145] | n/a | `75c24b52f5cd` | 3681/444/63 (+132 timeout) | 3639/431/63 (+154 timeout) | 9/3167 shared mutants classified differently; Oximut outcomes differ between rounds; Stryker outcomes differ between rounds |
| es-toolkit-no-globalthis | 2 | Neoverse-V3 | 4283 / 4250 | 187.4 | 712.8 | 0.263x [0.259, 0.263] (n=3) | 0.212x [0.209, 0.214] | 0.185x [0.183, 0.196] | 0.162x [0.160, 0.173] | n/a | `5048d85b9360` | 3646/442/63 (+132 timeout) | 3604/438/63 (+142 timeout, 3 invalid) | 3/3137 shared mutants classified differently; Oximut outcomes differ between rounds; Stryker outcomes differ between rounds |
| es-toolkit-no-globalthis | 4 | Neoverse-V3 | 4283 / 4250 | 134.4 | 496.3 | 0.270x [0.264, 0.278] (n=3) | 0.224x [0.219, 0.229] | 0.187x [0.175, 0.192] | 0.155x [0.145, 0.161] | n/a | `31e4cc9d1b87` | 3647/441/63 (+132 timeout) | 3603/429/64 (+154 timeout) | 8/3137 shared mutants classified differently; Oximut outcomes differ between rounds; Stryker outcomes differ between rounds |

### Where the time goes

| Project | Workers | Vitest suite s | Oximut mutation-phase share of wall | Oximut mutants on the whole suite | Oximut timeouts | Oximut ms/mutant (wall) | Stryker ms/mutant (wall) | Stryker initial run s | Stryker mutation-phase share of wall |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| hookable | 2 | 0.6 | 86% | 8 | 1 | 19 | 75 | 0.0 | 96% |
| hookable | 4 | 0.7 | 80% | 8 | 1 | 15 | 59 | 0.0 | 91% |
| pathe | 2 | 0.7 | 89% | 30 | 4 | 38 | 99 | 0.0 | 96% |
| pathe | 4 | 0.4 | 90% | 30 | 4 | 16 | 48 | 0.0 | 98% |
| std-env | 2 | 0.3 | 85% | 82 | 0 | 29 | 53 | 0.0 | 95% |
| std-env | 4 | 0.5 | 80% | 82 | 0 | 40 | 73 | 0.0 | 82% |
| tslog | 2 | 1.4 | 88% | 0 | 19 | 56 | 120 | 1.0 | 59% |
| tslog | 4 | 1.5 | 101% | 0 | 19 | 42 | 94 | 1.0 | 76% |
| ufo | 2 | 2.0 | 86% | 0 | 0 | 30 | 92 | 1.0 | 92% |
| ufo | 4 | 2.0 | 86% | 0 | 0 | 20 | 70 | 2.0 | 92% |
| es-toolkit | 2 | 19.7 | 80% | 7 | 132 | 46 | 170 | 21.0 | 90% |
| es-toolkit | 4 | 32.4 | 77% | 7 | 132 | 54 | 180 | 36.0 | 93% |
| es-toolkit-no-globalthis | 2 | 20.5 | 81% | 0 | 132 | 44 | 168 | 21.0 | 101% |
| es-toolkit-no-globalthis | 4 | 20.6 | 79% | 0 | 132 | 31 | 117 | 22.0 | 97% |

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
| es-toolkit-no-globalthis | 4 | 4283 | 4250 | 3137 | 1146 | 1113 | 3129/3137 | 88.2% | 88.4% |

### Flags

- **pathe x2**: 1/388 shared mutants classified differently
- **pathe x4**: 1/388 shared mutants classified differently
- **std-env x2**: wall ratio above the 0.5x target; 18/91 shared mutants classified differently; test selection fell back to the whole suite for 82/99 mutants (outside-test-execution)
- **std-env x4**: wall ratio above the 0.5x target; 18/91 shared mutants classified differently; test selection fell back to the whole suite for 82/99 mutants (outside-test-execution)
- **es-toolkit x2**: 4/3167 shared mutants classified differently; Stryker outcomes differ between rounds
- **es-toolkit x4**: 9/3167 shared mutants classified differently; Oximut outcomes differ between rounds; Stryker outcomes differ between rounds
- **es-toolkit-no-globalthis x2**: 3/3137 shared mutants classified differently; Oximut outcomes differ between rounds; Stryker outcomes differ between rounds
- **es-toolkit-no-globalthis x4**: 8/3137 shared mutants classified differently; Oximut outcomes differ between rounds; Stryker outcomes differ between rounds
