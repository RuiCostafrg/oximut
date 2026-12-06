## Multi-project benchmark: Oximut (default flags) vs StrykerJS

Ratios are Oximut / Stryker, paired per round: below 1 means Oximut is faster or cheaper. `n` is the number of paired rounds behind the interval. K/S/NC is killed / survived / no-coverage (timeouts are appended when present). Each cell ran on its own GitHub runner, so compare ratios within a row, not walls across rows.

Scope: matched. `matched` limits Stryker to the operators that correspond to Oximut's families (every operator except `CallExpression`, which is not an operator Oximut mirrors); the tools still generate different mutants, so the mutant counts are shown.

Platform: Linux x86_64.

### Start-up dominated: small scopes (parity corpus)

| Project | Workers | CPU | Mutants Oximut / Stryker | Oximut wall s | Stryker wall s | Wall ratio [95% CI] | CPU ratio [95% CI] | RSS ratio [95% CI] | Pss ratio [95% CI] | Footprint ratio [95% CI] | Oximut outcome sha | Oximut K/S/NC | Stryker K/S/NC | Flags |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| hookable | 2 | Intel(R) Xeon(R) 6975P-C | 339 / 336 | 4.6 | 21.2 | 0.216x [0.214, 0.224] (n=5) | 0.186x [0.181, 0.190] | 0.680x [0.676, 0.699] | 0.575x [0.549, 0.597] | n/a | `79e23ca9f7d0` | 210/100/28 (+1 timeout) | 209/99/27 (+1 timeout) | - |
| hookable | 4 | AMD EPYC 9V45 96-Core Processor | 339 / 336 | 4.9 | 20.2 | 0.237x [0.234, 0.248] (n=5) | 0.214x [0.213, 0.220] | 0.553x [0.547, 0.563] | 0.442x [0.433, 0.454] | n/a | `79e23ca9f7d0` | 210/100/28 (+1 timeout) | 209/99/27 (+1 timeout) | - |
| pathe | 2 | AMD EPYC 9V45 96-Core Processor | 498 / 484 | 14.6 | 44.9 | 0.330x [0.324, 0.334] (n=5) | 0.310x [0.308, 0.319] | 0.605x [0.590, 0.664] | 0.538x [0.521, 0.582] | n/a | `6830e3d3c7a7` | 436/55/3 (+4 timeout) | 420/55/3 (+4 timeout, 2 invalid) | 1/388 shared mutants classified differently |
| pathe | 4 | Intel(R) Xeon(R) 6975P-C | 498 / 484 | 11.1 | 38.5 | 0.288x [0.285, 0.288] (n=5) | 0.281x [0.278, 0.283] | 0.532x [0.527, 0.538] | 0.436x [0.418, 0.438] | n/a | `6830e3d3c7a7` | 436/55/3 (+4 timeout) | 420/55/3 (+4 timeout, 2 invalid) | 1/388 shared mutants classified differently |
| std-env | 2 | Intel(R) Xeon(R) 6975P-C | 99 / 100 | 3.9 | 7.8 | 0.498x [0.469, 0.509] (n=5) | 0.443x [0.439, 0.453] | 0.920x [0.912, 0.938] | 0.668x [0.660, 0.697] | n/a | `94b8c5639d5e` | 95/4/0 | 75/5/0 (+20 invalid) | 18/91 shared mutants classified differently; test selection fell back to the whole suite for 82/99 mutants (outside-test-execution) |
| std-env | 4 | Intel(R) Xeon(R) 6975P-C | 99 / 100 | 4.2 | 7.6 | 0.558x [0.551, 0.562] (n=5) | 0.522x [0.518, 0.524] | 1.128x [1.115, 1.134] | 0.771x [0.755, 0.777] | n/a | `94b8c5639d5e` | 95/4/0 | 75/5/0 (+20 invalid) | wall ratio above the 0.5x target; 18/91 shared mutants classified differently; test selection fell back to the whole suite for 82/99 mutants (outside-test-execution) |
| tslog | 2 | Intel(R) Xeon(R) 6975P-C | 848 / 846 | 38.4 | 97.7 | 0.392x [0.391, 0.397] (n=5) | 0.329x [0.327, 0.332] | 0.699x [0.671, 0.704] | 0.655x [0.622, 0.660] | n/a | `307ba421e2f3` | 562/225/42 (+19 timeout) | 558/225/41 (+22 timeout) | - |
| tslog | 4 | AMD EPYC 7763 64-Core Processor | 848 / 846 | 45.8 | 110.8 | 0.413x [0.410, 0.435] (n=5) | 0.395x [0.390, 0.403] | 0.647x [0.608, 0.661] | 0.585x [0.568, 0.594] | n/a | `307ba421e2f3` | 562/225/42 (+19 timeout) | 558/225/41 (+22 timeout) | - |
| ufo | 2 | INTEL(R) XEON(R) PLATINUM 8573C | 723 / 706 | 18.4 | 64.1 | 0.288x [0.282, 0.294] (n=5) | 0.255x [0.251, 0.257] | 0.810x [0.776, 0.828] | 0.677x [0.636, 0.699] | n/a | `e583f49132ea` | 607/74/42 | 590/74/42 | - |
| ufo | 4 | AMD EPYC 7763 64-Core Processor | 723 / 706 | 23.2 | 78.9 | 0.294x [0.293, 0.314] (n=5) | 0.284x [0.281, 0.300] | 0.616x [0.594, 0.634] | 0.510x [0.498, 0.523] | n/a | `e583f49132ea` | 607/74/42 | 590/74/42 | - |

### Per-mutant dominated: large scopes

| Project | Workers | CPU | Mutants Oximut / Stryker | Oximut wall s | Stryker wall s | Wall ratio [95% CI] | CPU ratio [95% CI] | RSS ratio [95% CI] | Pss ratio [95% CI] | Footprint ratio [95% CI] | Oximut outcome sha | Oximut K/S/NC | Stryker K/S/NC | Flags |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| es-toolkit | 2 | Intel(R) Xeon(R) 6973P-C | 4320 / 4287 | 255.8 | 948.9 | 0.270x [0.267, 0.277] (n=3) | 0.223x [0.220, 0.230] | 0.447x [0.444, 0.457] | 0.422x [0.420, 0.427] | n/a | `730c90541ee0` | 3682/443/63 (+132 timeout) | 3639/440/63 (+142 timeout, 3 invalid) | 3/3167 shared mutants classified differently; Oximut outcomes differ between rounds; Stryker outcomes differ between rounds |
| es-toolkit | 4 | AMD EPYC 9V74 80-Core Processor | 4320 / 4287 | 243.4 | 776.9 | 0.313x [0.310, 0.318] (n=3) | 0.280x [0.276, 0.283] | 0.156x [0.149, 0.158] | 0.123x [0.114, 0.127] | n/a | `730c90541ee0` | 3682/443/63 (+132 timeout) | 3639/430/63 (+155 timeout) | 11/3167 shared mutants classified differently |
| es-toolkit-no-globalthis | 2 | Intel(R) Xeon(R) 6975P-C | 4283 / 4250 | 252.5 | 980.5 | 0.258x [0.253, 0.259] (n=3) | 0.213x [0.209, 0.213] | 0.487x [0.486, 0.490] | 0.469x [0.468, 0.469] | n/a | `31e4cc9d1b87` | 3647/441/63 (+132 timeout) | 3603/438/64 (+142 timeout, 3 invalid) | 4/3137 shared mutants classified differently; Oximut outcomes differ between rounds; Stryker outcomes differ between rounds |
| es-toolkit-no-globalthis | 4 | AMD EPYC 9V45 96-Core Processor | 4283 / 4250 | 197.7 | 664.0 | 0.298x [0.289, 0.303] (n=3) | 0.266x [0.257, 0.272] | 0.163x [0.160, 0.171] | 0.129x [0.129, 0.137] | n/a | `31e4cc9d1b87` | 3647/441/63 (+132 timeout) | 3604/428/63 (+155 timeout) | 9/3137 shared mutants classified differently; Stryker outcomes differ between rounds |

### Where the time goes

| Project | Workers | Vitest suite s | Oximut mutation-phase share of wall | Oximut mutants on the whole suite | Oximut timeouts | Oximut ms/mutant (wall) | Stryker ms/mutant (wall) | Stryker initial run s | Stryker mutation-phase share of wall |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| hookable | 2 | 0.5 | 85% | 8 | 1 | 14 | 63 | 0.0 | 94% |
| hookable | 4 | 0.6 | 83% | 8 | 1 | 15 | 60 | 0.0 | 99% |
| pathe | 2 | 0.5 | 93% | 30 | 4 | 29 | 93 | 0.0 | 96% |
| pathe | 4 | 0.6 | 90% | 30 | 4 | 22 | 80 | 0.0 | 96% |
| std-env | 2 | 0.4 | 85% | 82 | 0 | 40 | 78 | 0.0 | 102% |
| std-env | 4 | 0.4 | 84% | 82 | 0 | 43 | 76 | 0.0 | 93% |
| tslog | 2 | 1.2 | 95% | 0 | 19 | 45 | 116 | 1.0 | 61% |
| tslog | 4 | 1.7 | 93% | 0 | 19 | 54 | 131 | 1.0 | 54% |
| ufo | 2 | 1.8 | 87% | 0 | 0 | 26 | 91 | 1.0 | 94% |
| ufo | 4 | 2.5 | 86% | 0 | 0 | 32 | 112 | 2.0 | 76% |
| es-toolkit | 2 | 26.0 | 80% | 7 | 132 | 59 | 221 | 26.0 | 95% |
| es-toolkit | 4 | 29.6 | 79% | 7 | 132 | 56 | 181 | 31.0 | 93% |
| es-toolkit-no-globalthis | 2 | 27.2 | 78% | 0 | 132 | 59 | 231 | 28.0 | 98% |
| es-toolkit-no-globalthis | 4 | 25.2 | 77% | 0 | 132 | 46 | 156 | 27.0 | 99% |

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
| es-toolkit | 4 | 4320 | 4287 | 3167 | 1153 | 1120 | 3156/3167 | 88.3% | 88.5% |
| es-toolkit-no-globalthis | 2 | 4283 | 4250 | 3137 | 1146 | 1113 | 3133/3137 | 88.2% | 88.2% |
| es-toolkit-no-globalthis | 4 | 4283 | 4250 | 3137 | 1146 | 1113 | 3128/3137 | 88.2% | 88.4% |

### Flags

- **pathe x2**: 1/388 shared mutants classified differently
- **pathe x4**: 1/388 shared mutants classified differently
- **std-env x2**: 18/91 shared mutants classified differently; test selection fell back to the whole suite for 82/99 mutants (outside-test-execution)
- **std-env x4**: wall ratio above the 0.5x target; 18/91 shared mutants classified differently; test selection fell back to the whole suite for 82/99 mutants (outside-test-execution)
- **es-toolkit x2**: 3/3167 shared mutants classified differently; Oximut outcomes differ between rounds; Stryker outcomes differ between rounds
- **es-toolkit x4**: 11/3167 shared mutants classified differently
- **es-toolkit-no-globalthis x2**: 4/3137 shared mutants classified differently; Oximut outcomes differ between rounds; Stryker outcomes differ between rounds
- **es-toolkit-no-globalthis x4**: 9/3137 shared mutants classified differently; Stryker outcomes differ between rounds

