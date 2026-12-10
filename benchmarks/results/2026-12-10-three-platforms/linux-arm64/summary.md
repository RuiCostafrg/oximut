## Multi-project benchmark: Oximut (default flags) vs StrykerJS

Ratios are Oximut / Stryker, paired per round: below 1 means Oximut is faster or cheaper. `n` is the number of paired rounds behind the interval. K/S/NC is killed / survived / no-coverage (timeouts are appended when present). Each cell ran on its own GitHub runner, so compare ratios within a row, not walls across rows.

Scope: matched. `matched` limits Stryker to the operators that correspond to Oximut's families (every operator except `CallExpression`, which is not an operator Oximut mirrors); the tools still generate different mutants, so the mutant counts are shown.

Platform: Linux aarch64.

### Start-up dominated: small scopes (parity corpus)

| Project | Workers | CPU | Mutants Oximut / Stryker | Oximut wall s | Stryker wall s | Wall ratio [95% CI] | CPU ratio [95% CI] | RSS ratio [95% CI] | Pss ratio [95% CI] | Footprint ratio [95% CI] | Oximut outcome sha | Oximut K/S/NC | Stryker K/S/NC | Flags |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| hookable | 2 | Neoverse-V3 | 339 / 336 | 3.9 | 15.2 | 0.262x [0.248, 0.280] (n=5) | 0.228x [0.221, 0.242] | 0.645x [0.627, 0.649] | 0.515x [0.498, 0.521] | n/a | `79e23ca9f7d0` | 210/100/28 (+1 timeout) | 209/99/27 (+1 timeout) | - |
| hookable | 4 | Neoverse-V3 | 339 / 336 | 3.5 | 12.8 | 0.271x [0.246, 0.277] (n=5) | 0.237x [0.223, 0.243] | 0.541x [0.533, 0.548] | 0.420x [0.411, 0.430] | n/a | `79e23ca9f7d0` | 210/100/28 (+1 timeout) | 209/99/27 (+1 timeout) | - |
| pathe | 2 | Neoverse-N2 | 498 / 484 | 16.9 | 46.4 | 0.366x [0.363, 0.368] (n=5) | 0.323x [0.322, 0.325] | 0.572x [0.556, 0.643] | 0.495x [0.458, 0.566] | n/a | `6830e3d3c7a7` | 436/55/3 (+4 timeout) | 420/55/3 (+4 timeout, 2 invalid) | 1/388 shared mutants classified differently |
| pathe | 4 | Neoverse-N2 | 498 / 484 | 12.9 | 37.5 | 0.344x [0.338, 0.347] (n=5) | 0.335x [0.330, 0.336] | 0.487x [0.463, 0.519] | 0.390x [0.379, 0.456] | n/a | `6830e3d3c7a7` | 436/55/3 (+4 timeout) | 420/55/3 (+4 timeout, 2 invalid) | 1/388 shared mutants classified differently |
| std-env | 2 | Neoverse-N2 | 99 / 100 | 4.1 | 9.3 | 0.440x [0.403, 0.441] (n=5) | 0.396x [0.394, 0.397] | 0.548x [0.546, 0.557] | 0.466x [0.456, 0.472] | n/a | `94b8c5639d5e` | 95/4/0 | 75/5/0 (+20 invalid) | 18/91 shared mutants classified differently; test selection fell back to the whole suite for 82/99 mutants (outside-test-execution) |
| std-env | 4 | Neoverse-N2 | 99 / 100 | 2.9 | 7.8 | 0.380x [0.350, 0.383] (n=5) | 0.358x [0.358, 0.361] | 0.445x [0.437, 0.446] | 0.351x [0.342, 0.363] | n/a | `94b8c5639d5e` | 95/4/0 | 75/5/0 (+20 invalid) | 18/91 shared mutants classified differently; test selection fell back to the whole suite for 82/99 mutants (outside-test-execution) |
| tslog | 2 | Neoverse-V3 | 848 / 846 | 31.8 | 68.8 | 0.459x [0.458, 0.470] (n=5) | 0.389x [0.388, 0.397] | 0.591x [0.561, 0.597] | 0.535x [0.494, 0.542] | n/a | `307ba421e2f3` | 562/225/42 (+19 timeout) | 558/225/41 (+22 timeout) | - |
| tslog | 4 | Neoverse-V3 | 848 / 846 | 25.5 | 53.5 | 0.478x [0.452, 0.498] (n=5) | 0.425x [0.418, 0.445] | 0.595x [0.577, 0.612] | 0.551x [0.532, 0.573] | n/a | `307ba421e2f3` | 562/225/42 (+19 timeout) | 558/225/41 (+22 timeout) | - |
| ufo | 2 | Neoverse-N2 | 723 / 706 | 22.6 | 66.9 | 0.335x [0.332, 0.348] (n=5) | 0.305x [0.304, 0.315] | 0.779x [0.723, 0.803] | 0.638x [0.633, 0.684] | n/a | `e583f49132ea` | 607/74/42 | 590/74/42 | - |
| ufo | 4 | Neoverse-N2 | 723 / 706 | 16.0 | 51.3 | 0.314x [0.302, 0.946] (n=5) | 0.293x [0.287, 1.003] | 0.586x [0.574, 0.610] | 0.477x [0.456, 0.490] | n/a | `e583f49132ea` | 607/74/42 | 590/74/42 | 2/519 shared mutants classified differently |

### Per-mutant dominated: large scopes

| Project | Workers | CPU | Mutants Oximut / Stryker | Oximut wall s | Stryker wall s | Wall ratio [95% CI] | CPU ratio [95% CI] | RSS ratio [95% CI] | Pss ratio [95% CI] | Footprint ratio [95% CI] | Oximut outcome sha | Oximut K/S/NC | Stryker K/S/NC | Flags |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| es-toolkit | 2 | Neoverse-V3 | 4320 / 4287 | 212.7 | 737.8 | 0.289x [0.282, 0.292] (n=3) | 0.233x [0.230, 0.240] | 0.192x [0.189, 0.201] | 0.169x [0.166, 0.178] | n/a | `730c90541ee0` | 3682/443/63 (+132 timeout) | 3637/442/63 (+142 timeout, 3 invalid) | 3/3167 shared mutants classified differently; Oximut outcomes differ between rounds; Stryker outcomes differ between rounds |
| es-toolkit | 4 | Neoverse-N2 | 4320 / 4287 | 239.7 | 728.3 | 0.330x [0.324, 0.331] (n=3) | 0.290x [0.285, 0.291] | 0.179x [0.175, 0.182] | 0.146x [0.144, 0.151] | n/a | `730c90541ee0` | 3682/443/63 (+132 timeout) | 3639/431/63 (+154 timeout) | 8/3167 shared mutants classified differently; Oximut outcomes differ between rounds; Stryker outcomes differ between rounds |
| es-toolkit-no-globalthis | 2 | Neoverse-V3 | 4283 / 4250 | 197.6 | 717.5 | 0.275x [0.267, 0.280] (n=3) | 0.223x [0.218, 0.229] | 0.163x [0.162, 0.169] | 0.153x [0.152, 0.153] | n/a | `31e4cc9d1b87` | 3647/441/63 (+132 timeout) | 3603/438/64 (+142 timeout, 3 invalid) | 4/3137 shared mutants classified differently; Oximut outcomes differ between rounds; Stryker outcomes differ between rounds |
| es-toolkit-no-globalthis | 4 | Neoverse-N2 | 4283 / 4250 | 225.6 | 753.9 | 0.300x [0.293, 0.312] (n=3) | 0.269x [0.259, 0.278] | 0.120x [0.113, 0.128] | 0.111x [0.103, 0.118] | n/a | `31e4cc9d1b87` | 3647/441/63 (+132 timeout) | 3604/429/63 (+154 timeout) | 8/3137 shared mutants classified differently; Stryker outcomes differ between rounds |

### Where the time goes

| Project | Workers | Vitest suite s | Oximut mutation-phase share of wall | Oximut mutants on the whole suite | Oximut timeouts | Oximut ms/mutant (wall) | Stryker ms/mutant (wall) | Stryker initial run s | Stryker mutation-phase share of wall |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| hookable | 2 | 0.4 | 86% | 8 | 1 | 12 | 45 | 0.0 | 92% |
| hookable | 4 | 0.4 | 83% | 8 | 1 | 10 | 38 | 0.0 | 94% |
| pathe | 2 | 0.6 | 94% | 30 | 4 | 34 | 96 | 0.0 | 97% |
| pathe | 4 | 0.7 | 91% | 30 | 4 | 26 | 77 | 0.0 | 97% |
| std-env | 2 | 0.5 | 82% | 82 | 0 | 41 | 93 | 0.0 | 86% |
| std-env | 4 | 0.5 | 75% | 82 | 0 | 30 | 78 | 0.0 | 90% |
| tslog | 2 | 0.9 | 96% | 0 | 19 | 38 | 81 | 0.0 | 87% |
| tslog | 4 | 1.0 | 95% | 0 | 19 | 30 | 63 | 0.0 | 98% |
| ufo | 2 | 2.1 | 88% | 0 | 0 | 31 | 95 | 2.0 | 90% |
| ufo | 4 | 2.1 | 87% | 0 | 0 | 22 | 73 | 2.0 | 98% |
| es-toolkit | 2 | 20.6 | 77% | 7 | 132 | 49 | 172 | 21.0 | 98% |
| es-toolkit | 4 | 33.4 | 77% | 7 | 132 | 55 | 170 | 33.0 | 99% |
| es-toolkit-no-globalthis | 2 | 19.9 | 75% | 0 | 132 | 46 | 169 | 21.0 | 93% |
| es-toolkit-no-globalthis | 4 | 33.7 | 74% | 0 | 132 | 53 | 177 | 33.0 | 96% |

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
| ufo | 4 | 723 | 706 | 519 | 204 | 187 | 517/519 | 84.0% | 83.6% |
| es-toolkit | 2 | 4320 | 4287 | 3167 | 1153 | 1120 | 3164/3167 | 88.3% | 88.2% |
| es-toolkit | 4 | 4320 | 4287 | 3167 | 1153 | 1120 | 3159/3167 | 88.3% | 88.5% |
| es-toolkit-no-globalthis | 2 | 4283 | 4250 | 3137 | 1146 | 1113 | 3133/3137 | 88.2% | 88.2% |
| es-toolkit-no-globalthis | 4 | 4283 | 4250 | 3137 | 1146 | 1113 | 3129/3137 | 88.2% | 88.4% |

### Flags

- **pathe x2**: 1/388 shared mutants classified differently
- **pathe x4**: 1/388 shared mutants classified differently
- **std-env x2**: 18/91 shared mutants classified differently; test selection fell back to the whole suite for 82/99 mutants (outside-test-execution)
- **std-env x4**: 18/91 shared mutants classified differently; test selection fell back to the whole suite for 82/99 mutants (outside-test-execution)
- **ufo x4**: 2/519 shared mutants classified differently
- **es-toolkit x2**: 3/3167 shared mutants classified differently; Oximut outcomes differ between rounds; Stryker outcomes differ between rounds
- **es-toolkit x4**: 8/3167 shared mutants classified differently; Oximut outcomes differ between rounds; Stryker outcomes differ between rounds
- **es-toolkit-no-globalthis x2**: 4/3137 shared mutants classified differently; Oximut outcomes differ between rounds; Stryker outcomes differ between rounds
- **es-toolkit-no-globalthis x4**: 8/3137 shared mutants classified differently; Stryker outcomes differ between rounds
