## Multi-project benchmark: Oximut (default flags) vs StrykerJS

Ratios are Oximut / Stryker, paired per round: below 1 means Oximut is faster or cheaper. `n` is the number of paired rounds behind the interval. K/S/NC is killed / survived / no-coverage (timeouts are appended when present). Each cell ran on its own GitHub runner, so compare ratios within a row, not walls across rows.

Scope: matched. `matched` limits Stryker to the operators that correspond to Oximut's families (every operator except `CallExpression`, which is not an operator Oximut mirrors); the tools still generate different mutants, so the mutant counts are shown.

Platform: Linux aarch64.

### Start-up dominated: small scopes (parity corpus)

| Project | Workers | CPU | Mutants Oximut / Stryker | Oximut wall s | Stryker wall s | Wall ratio [95% CI] | CPU ratio [95% CI] | RSS ratio [95% CI] | Pss ratio [95% CI] | Footprint ratio [95% CI] | Oximut outcome sha | Oximut K/S/NC | Stryker K/S/NC | Flags |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| hookable | 2 | Neoverse-N2 | 339 / 336 | 6.4 | 25.1 | 0.261x [0.246, 0.265] (n=5) | 0.234x [0.225, 0.235] | 0.686x [0.673, 0.716] | 0.560x [0.543, 0.600] | n/a | `79e23ca9f7d0` | 210/100/28 (+1 timeout) | 209/99/27 (+1 timeout) | - |
| hookable | 4 | Neoverse-N2 | 339 / 336 | 4.7 | 18.7 | 0.253x [0.246, 0.273] (n=5) | 0.216x [0.214, 0.218] | 0.572x [0.549, 0.576] | 0.463x [0.433, 0.467] | n/a | `79e23ca9f7d0` | 210/100/28 (+1 timeout) | 209/99/27 (+1 timeout) | - |
| pathe | 2 | Neoverse-N2 | 498 / 484 | 19.4 | 50.4 | 0.378x [0.372, 0.390] (n=5) | 0.338x [0.329, 0.349] | 0.633x [0.625, 0.657] | 0.547x [0.539, 0.564] | n/a | `6830e3d3c7a7` | 436/55/3 (+4 timeout) | 420/55/3 (+4 timeout, 2 invalid) | 1/388 shared mutants classified differently |
| pathe | 4 | Neoverse-N2 | 498 / 484 | 12.7 | 37.0 | 0.341x [0.333, 0.350] (n=5) | 0.333x [0.325, 0.339] | 0.539x [0.487, 0.564] | 0.439x [0.405, 0.503] | n/a | `6830e3d3c7a7` | 436/55/3 (+4 timeout) | 420/55/3 (+4 timeout, 2 invalid) | 1/388 shared mutants classified differently |
| std-env | 2 | Neoverse-N2 | 99 / 100 | 5.5 | 9.3 | 0.567x [0.554, 0.603] (n=5) | 0.548x [0.519, 0.553] | 0.921x [0.915, 0.931] | 0.689x [0.682, 0.705] | n/a | `94b8c5639d5e` | 95/4/0 | 75/5/0 (+20 invalid) | wall ratio above the 0.5x target; 18/91 shared mutants classified differently; test selection fell back to the whole suite for 82/99 mutants (outside-test-execution) |
| std-env | 4 | Neoverse-N2 | 99 / 100 | 4.5 | 7.7 | 0.577x [0.571, 0.641] (n=5) | 0.571x [0.548, 0.599] | 1.146x [1.137, 1.153] | 0.792x [0.785, 0.806] | n/a | `94b8c5639d5e` | 95/4/0 | 75/5/0 (+20 invalid) | wall ratio above the 0.5x target; 18/91 shared mutants classified differently; test selection fell back to the whole suite for 82/99 mutants (outside-test-execution) |
| tslog | 2 | Neoverse-N2 | 848 / 846 | 48.0 | 107.7 | 0.445x [0.426, 0.471] (n=5) | 0.392x [0.376, 0.412] | 0.714x [0.665, 0.737] | 0.657x [0.607, 0.695] | n/a | `307ba421e2f3` | 562/225/42 (+19 timeout) | 558/225/41 (+22 timeout) | - |
| tslog | 4 | Neoverse-V3 | 848 / 846 | 23.5 | 51.5 | 0.456x [0.441, 0.464] (n=5) | 0.403x [0.398, 0.407] | 0.655x [0.646, 0.680] | 0.627x [0.615, 0.655] | n/a | `307ba421e2f3` | 562/225/42 (+19 timeout) | 558/225/41 (+22 timeout) | - |
| ufo | 2 | Neoverse-N2 | 723 / 706 | 19.7 | 61.0 | 0.318x [0.318, 0.323] (n=5) | 0.289x [0.282, 0.292] | 0.825x [0.810, 0.840] | 0.688x [0.672, 0.709] | n/a | `e583f49132ea` | 607/74/42 | 590/74/42 | - |
| ufo | 4 | Neoverse-N2 | 723 / 706 | 13.5 | 46.4 | 0.291x [0.285, 0.295] (n=5) | 0.271x [0.268, 0.272] | 0.623x [0.596, 0.667] | 0.488x [0.481, 0.522] | n/a | `e583f49132ea` | 607/74/42 | 590/74/42 | - |

### Per-mutant dominated: large scopes

| Project | Workers | CPU | Mutants Oximut / Stryker | Oximut wall s | Stryker wall s | Wall ratio [95% CI] | CPU ratio [95% CI] | RSS ratio [95% CI] | Pss ratio [95% CI] | Footprint ratio [95% CI] | Oximut outcome sha | Oximut K/S/NC | Stryker K/S/NC | Flags |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| es-toolkit | 2 | Neoverse-N2 | 4320 / 4287 | 322.7 | 1132.3 | 0.286x [0.282, 0.287] (n=3) | 0.250x [0.249, 0.252] | 0.471x [0.422, 0.474] | 0.457x [0.398, 0.459] | n/a | `1b64fb9bce96` | 3680/445/63 (+132 timeout) | 3639/440/63 (+142 timeout, 3 invalid) | 4/3167 shared mutants classified differently; Oximut outcomes differ between rounds; Stryker outcomes differ between rounds |
| es-toolkit | 4 | Neoverse-V3 | 4320 / 4287 | 139.7 | 477.1 | 0.293x [0.286, 0.408] (n=3) | 0.237x [0.231, 0.332] | 0.201x [0.168, 0.247] | 0.168x [0.135, 0.228] | n/a | `730c90541ee0` | 3682/443/63 (+132 timeout) | 3639/430/63 (+155 timeout) | 9/3167 shared mutants classified differently; Oximut outcomes differ between rounds; Stryker outcomes differ between rounds |
| es-toolkit-no-globalthis | 2 | Neoverse-N2 | 4283 / 4250 | 313.5 | 1124.2 | 0.278x [0.272, 0.330] (n=3) | 0.241x [0.236, 0.290] | 0.469x [0.468, 0.488] | 0.454x [0.449, 0.457] | n/a | `c463d40b1c5a` | 3645/442/64 (+132 timeout) | 3604/438/63 (+142 timeout, 3 invalid) | 3/3137 shared mutants classified differently; Oximut outcomes differ between rounds |
| es-toolkit-no-globalthis | 4 | Neoverse-N2 | 4283 / 4250 | 211.2 | 731.9 | 0.286x [0.284, 0.290] (n=3) | 0.249x [0.248, 0.255] | 0.169x [0.160, 0.170] | 0.136x [0.129, 0.137] | n/a | `31e4cc9d1b87` | 3647/441/63 (+132 timeout) | 3604/429/63 (+154 timeout) | 9/3137 shared mutants classified differently; Stryker outcomes differ between rounds |

### Where the time goes

| Project | Workers | Vitest suite s | Oximut mutation-phase share of wall | Oximut mutants on the whole suite | Oximut timeouts | Oximut ms/mutant (wall) | Stryker ms/mutant (wall) | Stryker initial run s | Stryker mutation-phase share of wall |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| hookable | 2 | 0.7 | 85% | 8 | 1 | 19 | 75 | 0.0 | 92% |
| hookable | 4 | 0.6 | 80% | 8 | 1 | 14 | 56 | 0.0 | 96% |
| pathe | 2 | 0.7 | 91% | 30 | 4 | 39 | 104 | 0.0 | 97% |
| pathe | 4 | 0.7 | 90% | 30 | 4 | 25 | 76 | 0.0 | 97% |
| std-env | 2 | 0.5 | 81% | 82 | 0 | 56 | 93 | 0.0 | 86% |
| std-env | 4 | 0.5 | 81% | 82 | 0 | 45 | 77 | 0.0 | 91% |
| tslog | 2 | 1.5 | 99% | 0 | 19 | 57 | 127 | 1.0 | 56% |
| tslog | 4 | 0.9 | 94% | 0 | 19 | 28 | 61 | 0.0 | 99% |
| ufo | 2 | 2.0 | 84% | 0 | 0 | 27 | 86 | 1.0 | 97% |
| ufo | 4 | 1.9 | 84% | 0 | 0 | 19 | 66 | 1.0 | 99% |
| es-toolkit | 2 | 33.6 | 78% | 7 | 132 | 75 | 264 | 34.0 | 95% |
| es-toolkit | 4 | 19.7 | 117% | 7 | 132 | 32 | 111 | 21.0 | 88% |
| es-toolkit-no-globalthis | 2 | 33.3 | 76% | 0 | 132 | 73 | 265 | 34.0 | 96% |
| es-toolkit-no-globalthis | 4 | 33.2 | 76% | 0 | 132 | 49 | 172 | 34.0 | 90% |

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
| es-toolkit | 2 | 4320 | 4287 | 3167 | 1153 | 1120 | 3163/3167 | 88.2% | 88.3% |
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
- **es-toolkit-no-globalthis x2**: 3/3137 shared mutants classified differently; Oximut outcomes differ between rounds
- **es-toolkit-no-globalthis x4**: 9/3137 shared mutants classified differently; Stryker outcomes differ between rounds

