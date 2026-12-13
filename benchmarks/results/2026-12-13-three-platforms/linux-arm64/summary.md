## Multi-project benchmark: Oximut (default flags) vs StrykerJS

Ratios are Oximut / Stryker, paired per round: below 1 means Oximut is faster or cheaper. `n` is the number of paired rounds behind the interval. K/S/NC is killed / survived / no-coverage (timeouts are appended when present). Each cell ran on its own GitHub runner, so compare ratios within a row, not walls across rows.

Scope: matched. `matched` limits Stryker to the operators that correspond to Oximut's families (every operator except `CallExpression`, which is not an operator Oximut mirrors); the tools still generate different mutants, so the mutant counts are shown.

Platform: Linux aarch64.

### Start-up dominated: small scopes (parity corpus)

| Project | Workers | CPU | Mutants Oximut / Stryker | Oximut wall s | Stryker wall s | Wall ratio [95% CI] | CPU ratio [95% CI] | RSS ratio [95% CI] | Pss ratio [95% CI] | Footprint ratio [95% CI] | Oximut outcome sha | Oximut K/S/NC | Stryker K/S/NC | Flags |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| hookable | 2 | Neoverse-N2 | 339 / 336 | 6.1 | 24.8 | 0.253x [0.235, 0.258] (n=5) | 0.225x [0.209, 0.230] | 0.652x [0.640, 0.663] | 0.525x [0.505, 0.541] | n/a | `79e23ca9f7d0` | 210/100/28 (+1 timeout) | 209/99/27 (+1 timeout) | - |
| hookable | 4 | Neoverse-N2 | 339 / 336 | 4.4 | 18.9 | 0.239x [0.229, 0.247] (n=5) | 0.209x [0.207, 0.217] | 0.536x [0.532, 0.545] | 0.417x [0.409, 0.426] | n/a | `79e23ca9f7d0` | 210/100/28 (+1 timeout) | 209/99/27 (+1 timeout) | - |
| pathe | 2 | Neoverse-N2 | 498 / 484 | 19.1 | 51.9 | 0.370x [0.368, 0.376] (n=5) | 0.332x [0.328, 0.340] | 0.566x [0.531, 0.582] | 0.479x [0.451, 0.491] | n/a | `6830e3d3c7a7` | 436/55/3 (+4 timeout) | 420/55/3 (+4 timeout, 2 invalid) | 1/388 shared mutants classified differently |
| pathe | 4 | Neoverse-V3 | 498 / 484 | 9.4 | 25.6 | 0.373x [0.359, 0.388] (n=5) | 0.369x [0.360, 0.379] | 0.518x [0.514, 0.524] | 0.421x [0.417, 0.423] | n/a | `6830e3d3c7a7` | 436/55/3 (+4 timeout) | 420/55/3 (+4 timeout, 2 invalid) | 1/388 shared mutants classified differently |
| std-env | 2 | Neoverse-V3 | 99 / 100 | 2.3 | 5.9 | 0.388x [0.365, 0.409] (n=5) | 0.349x [0.341, 0.358] | 0.531x [0.523, 0.538] | 0.450x [0.436, 0.460] | n/a | `94b8c5639d5e` | 95/4/0 | 75/5/0 (+20 invalid) | 18/91 shared mutants classified differently; test selection fell back to the whole suite for 82/99 mutants (outside-test-execution) |
| std-env | 4 | Neoverse-N2 | 99 / 100 | 2.9 | 7.9 | 0.365x [0.339, 0.377] (n=5) | 0.352x [0.349, 0.370] | 0.444x [0.435, 0.452] | 0.361x [0.340, 0.362] | n/a | `94b8c5639d5e` | 95/4/0 | 75/5/0 (+20 invalid) | 18/91 shared mutants classified differently; test selection fell back to the whole suite for 82/99 mutants (outside-test-execution) |
| tslog | 2 | Neoverse-N2 | 848 / 846 | 44.4 | 104.4 | 0.425x [0.416, 0.442] (n=5) | 0.374x [0.366, 0.386] | 0.645x [0.631, 0.646] | 0.591x [0.576, 0.592] | n/a | `307ba421e2f3` | 562/225/42 (+19 timeout) | 558/225/41 (+22 timeout) | - |
| tslog | 4 | Neoverse-N2 | 848 / 846 | 32.9 | 75.9 | 0.433x [0.428, 0.434] (n=5) | 0.387x [0.384, 0.398] | 0.620x [0.599, 0.627] | 0.582x [0.554, 0.589] | n/a | `307ba421e2f3` | 562/225/42 (+19 timeout) | 558/225/41 (+22 timeout) | - |
| ufo | 2 | Neoverse-V3 | 723 / 706 | 11.7 | 41.5 | 0.284x [0.268, 0.287] (n=5) | 0.248x [0.235, 0.250] | 0.728x [0.713, 0.739] | 0.601x [0.573, 0.618] | n/a | `e583f49132ea` | 607/74/42 | 590/74/42 | - |
| ufo | 4 | Neoverse-N2 | 723 / 706 | 13.6 | 51.2 | 0.269x [0.262, 0.277] (n=5) | 0.249x [0.242, 0.255] | 0.540x [0.533, 0.545] | 0.409x [0.406, 0.427] | n/a | `e583f49132ea` | 607/74/42 | 590/74/42 | - |

### Per-mutant dominated: large scopes

| Project | Workers | CPU | Mutants Oximut / Stryker | Oximut wall s | Stryker wall s | Wall ratio [95% CI] | CPU ratio [95% CI] | RSS ratio [95% CI] | Pss ratio [95% CI] | Footprint ratio [95% CI] | Oximut outcome sha | Oximut K/S/NC | Stryker K/S/NC | Flags |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| es-toolkit | 2 | Neoverse-V3 | 4320 / 4287 | 162.3 | 743.7 | 0.218x [0.211, 0.221] (n=3) | 0.168x [0.161, 0.170] | 0.193x [0.190, 0.198] | 0.170x [0.167, 0.175] | n/a | `730c90541ee0` | 3682/443/63 (+132 timeout) | 3639/440/63 (+142 timeout, 3 invalid) | 4/3167 shared mutants classified differently; Stryker outcomes differ between rounds |
| es-toolkit | 4 | Neoverse-N2 | 4320 / 4287 | 194.0 | 800.8 | 0.248x [0.241, 0.249] (n=3) | 0.203x [0.192, 0.203] | 0.174x [0.172, 0.177] | 0.143x [0.139, 0.149] | n/a | `730c90541ee0` | 3682/443/63 (+132 timeout) | 3637/433/63 (+154 timeout) | 8/3167 shared mutants classified differently; Oximut outcomes differ between rounds; Stryker outcomes differ between rounds |
| es-toolkit-no-globalthis | 2 | Neoverse-N2 | 4283 / 4250 | 224.1 | 1137.8 | 0.200x [0.196, 0.209] (n=3) | 0.169x [0.165, 0.178] | 0.139x [0.136, 0.139] | 0.128x [0.126, 0.129] | n/a | `31e4cc9d1b87` | 3647/441/63 (+132 timeout) | 3603/438/64 (+142 timeout, 3 invalid) | 3/3137 shared mutants classified differently; Oximut outcomes differ between rounds; Stryker outcomes differ between rounds |
| es-toolkit-no-globalthis | 4 | Neoverse-V3 | 4283 / 4250 | 103.9 | 500.7 | 0.208x [0.206, 0.220] (n=3) | 0.162x [0.161, 0.171] | 0.146x [0.109, 0.150] | 0.136x [0.099, 0.141] | n/a | `31e4cc9d1b87` | 3647/441/63 (+132 timeout) | 3604/429/63 (+154 timeout) | 8/3137 shared mutants classified differently; Stryker outcomes differ between rounds |

### Where the time goes

| Project | Workers | Vitest suite s | Oximut mutation-phase share of wall | Oximut mutants on the whole suite | Oximut timeouts | Oximut ms/mutant (wall) | Stryker ms/mutant (wall) | Stryker initial run s | Stryker mutation-phase share of wall |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| hookable | 2 | 0.6 | 88% | 8 | 1 | 18 | 74 | 0.0 | 96% |
| hookable | 4 | 0.6 | 84% | 8 | 1 | 13 | 56 | 0.0 | 94% |
| pathe | 2 | 0.7 | 95% | 30 | 4 | 38 | 107 | 0.0 | 98% |
| pathe | 4 | 0.5 | 93% | 30 | 4 | 19 | 53 | 0.0 | 96% |
| std-env | 2 | 0.3 | 83% | 82 | 0 | 23 | 59 | 0.0 | 85% |
| std-env | 4 | 0.5 | 78% | 82 | 0 | 29 | 79 | 0.0 | 88% |
| tslog | 2 | 1.4 | 96% | 0 | 19 | 52 | 123 | 1.0 | 57% |
| tslog | 4 | 1.5 | 95% | 0 | 19 | 39 | 90 | 1.0 | 79% |
| ufo | 2 | 1.3 | 90% | 0 | 0 | 16 | 59 | 1.0 | 98% |
| ufo | 4 | 2.1 | 89% | 0 | 0 | 19 | 73 | 2.0 | 98% |
| es-toolkit | 2 | 20.3 | 93% | 7 | 132 | 38 | 173 | 21.0 | 97% |
| es-toolkit | 4 | 34.9 | 92% | 7 | 132 | 45 | 187 | 37.0 | 97% |
| es-toolkit-no-globalthis | 2 | 33.6 | 91% | 0 | 132 | 52 | 268 | 35.0 | 95% |
| es-toolkit-no-globalthis | 4 | 20.3 | 92% | 0 | 132 | 24 | 118 | 22.0 | 96% |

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
| es-toolkit | 4 | 4320 | 4287 | 3167 | 1153 | 1120 | 3159/3167 | 88.3% | 88.4% |
| es-toolkit-no-globalthis | 2 | 4283 | 4250 | 3137 | 1146 | 1113 | 3134/3137 | 88.2% | 88.2% |
| es-toolkit-no-globalthis | 4 | 4283 | 4250 | 3137 | 1146 | 1113 | 3129/3137 | 88.2% | 88.4% |

### Flags

- **pathe x2**: 1/388 shared mutants classified differently
- **pathe x4**: 1/388 shared mutants classified differently
- **std-env x2**: 18/91 shared mutants classified differently; test selection fell back to the whole suite for 82/99 mutants (outside-test-execution)
- **std-env x4**: 18/91 shared mutants classified differently; test selection fell back to the whole suite for 82/99 mutants (outside-test-execution)
- **es-toolkit x2**: 4/3167 shared mutants classified differently; Stryker outcomes differ between rounds
- **es-toolkit x4**: 8/3167 shared mutants classified differently; Oximut outcomes differ between rounds; Stryker outcomes differ between rounds
- **es-toolkit-no-globalthis x2**: 3/3137 shared mutants classified differently; Oximut outcomes differ between rounds; Stryker outcomes differ between rounds
- **es-toolkit-no-globalthis x4**: 8/3137 shared mutants classified differently; Stryker outcomes differ between rounds
