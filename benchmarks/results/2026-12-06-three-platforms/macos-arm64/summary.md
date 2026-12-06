## Multi-project benchmark: Oximut (default flags) vs StrykerJS

Ratios are Oximut / Stryker, paired per round: below 1 means Oximut is faster or cheaper. `n` is the number of paired rounds behind the interval. K/S/NC is killed / survived / no-coverage (timeouts are appended when present). Each cell ran on its own GitHub runner, so compare ratios within a row, not walls across rows.

Scope: matched. `matched` limits Stryker to the operators that correspond to Oximut's families (every operator except `CallExpression`, which is not an operator Oximut mirrors); the tools still generate different mutants, so the mutant counts are shown.

Platform: Darwin arm64.

On macOS the memory target is summed RSS (there is no Pss): a page shared by forks counts once per process, so these memory ratios must not be compared with Linux Pss ratios. The footprint ratio (summed phys_footprint, which leaves out shared clean file-backed pages) is an additional figure, not the memory target. CPU is the `wait4` rusage of the root process and the descendants reaped within its tree; CPU of orphaned processes is not counted.

### Start-up dominated: small scopes (parity corpus)

| Project | Workers | CPU | Mutants Oximut / Stryker | Oximut wall s | Stryker wall s | Wall ratio [95% CI] | CPU ratio [95% CI] | RSS ratio [95% CI] | Pss ratio [95% CI] | Footprint ratio [95% CI] | Oximut outcome sha | Oximut K/S/NC | Stryker K/S/NC | Flags |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| hookable | 2 | Apple M1 (Virtual) | 339 / 336 | 7.7 | 26.7 | 0.299x [0.233, 0.381] (n=5) | 0.223x [0.204, 0.278] | 0.687x [0.684, 0.711] | n/a | 0.476x [0.468, 0.496] | `79e23ca9f7d0` | 210/100/28 (+1 timeout) | 209/99/27 (+1 timeout) | - |
| pathe | 2 | Apple M1 (Virtual) | 498 / 484 | 13.9 | 37.1 | 0.357x [0.338, 0.384] (n=5) | 0.307x [0.295, 0.328] | 0.688x [0.684, 0.743] | n/a | 0.551x [0.527, 0.574] | `6830e3d3c7a7` | 436/55/3 (+4 timeout) | 420/55/3 (+4 timeout, 2 invalid) | 1/388 shared mutants classified differently |
| std-env | 2 | Apple M1 (Virtual) | 99 / 100 | 4.3 | 8.6 | 0.667x [0.437, 0.670] (n=5) | 0.553x [0.411, 0.598] | 0.923x [0.919, 0.929] | n/a | 0.656x [0.643, 0.663] | `94b8c5639d5e` | 95/4/0 | 75/5/0 (+20 invalid) | wall ratio above the 0.5x target; 18/91 shared mutants classified differently; test selection fell back to the whole suite for 82/99 mutants (outside-test-execution) |
| tslog | 2 | Apple M1 (Virtual) | 848 / 846 | 40.3 | 90.7 | 0.441x [0.400, 0.510] (n=5) | 0.365x [0.341, 0.420] | 0.826x [0.748, 0.866] | n/a | 0.654x [0.584, 0.695] | `307ba421e2f3` | 562/225/42 (+19 timeout) | 558/225/41 (+22 timeout) | - |
| ufo | 2 | Apple M1 (Virtual) | 723 / 706 | 22.0 | 70.6 | 0.304x [0.294, 0.364] (n=5) | 0.269x [0.261, 0.307] | 0.879x [0.852, 0.950] | n/a | 0.640x [0.567, 0.682] | `e583f49132ea` | 607/74/42 | 590/74/42 | - |

### Per-mutant dominated: large scopes

| Project | Workers | CPU | Mutants Oximut / Stryker | Oximut wall s | Stryker wall s | Wall ratio [95% CI] | CPU ratio [95% CI] | RSS ratio [95% CI] | Pss ratio [95% CI] | Footprint ratio [95% CI] | Oximut outcome sha | Oximut K/S/NC | Stryker K/S/NC | Flags |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| es-toolkit | 2 | Apple M1 (Virtual) | 4320 / 4287 | 382.1 | 1205.2 | 0.331x [0.317, 0.337] (n=3) | 0.286x [0.279, 0.300] | 0.819x [0.636, 0.843] | n/a | 0.496x [0.326, 0.566] | `75c24b52f5cd` | 3681/444/63 (+132 timeout) | 3638/441/63 (+142 timeout, 3 invalid) | 3/3167 shared mutants classified differently; Oximut outcomes differ between rounds; Stryker outcomes differ between rounds |
| es-toolkit-no-globalthis | 2 | Apple M1 (Virtual) | 4283 / 4250 | 424.3 | 1296.7 | 0.329x [0.327, 0.390] (n=3) | 0.285x [0.284, 0.337] | 0.882x [0.870, 0.900] | n/a | 0.531x [0.529, 0.546] | `31e4cc9d1b87` | 3647/441/63 (+132 timeout) | 3602/429/63 (+156 timeout) | 3/3137 shared mutants classified differently; Oximut outcomes differ between rounds; Stryker outcomes differ between rounds |

### Where the time goes

| Project | Workers | Vitest suite s | Oximut mutation-phase share of wall | Oximut mutants on the whole suite | Oximut timeouts | Oximut ms/mutant (wall) | Stryker ms/mutant (wall) | Stryker initial run s | Stryker mutation-phase share of wall |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| hookable | 2 | 0.8 | 84% | 8 | 1 | 23 | 80 | 0.0 | 97% |
| pathe | 2 | 0.6 | 96% | 30 | 4 | 28 | 77 | 0.0 | 105% |
| std-env | 2 | 0.5 | 70% | 82 | 0 | 44 | 86 | 0.0 | 81% |
| tslog | 2 | 1.7 | 116% | 0 | 19 | 48 | 107 | 1.0 | 66% |
| ufo | 2 | 2.2 | 92% | 0 | 0 | 30 | 100 | 2.0 | 85% |
| es-toolkit | 2 | 38.5 | 83% | 7 | 132 | 88 | 281 | 39.0 | 100% |
| es-toolkit-no-globalthis | 2 | 43.3 | 75% | 0 | 132 | 99 | 305 | 25.0 | 79% |

### Mutant overlap and agreement

| Project | Workers | Oximut mutants | Stryker mutants | Same edit in both | Oximut only | Stryker only | Shared: same verdict | Oximut detected | Stryker detected |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| hookable | 2 | 339 | 336 | 219 | 120 | 117 | 219/219 | 62.2% | 62.5% |
| pathe | 2 | 498 | 484 | 388 | 110 | 96 | 387/388 | 88.4% | 88.0% |
| std-env | 2 | 99 | 100 | 91 | 8 | 9 | 73/91 | 96.0% | 93.8% |
| tslog | 2 | 848 | 846 | 658 | 190 | 188 | 658/658 | 68.5% | 68.6% |
| ufo | 2 | 723 | 706 | 519 | 204 | 187 | 519/519 | 84.0% | 83.6% |
| es-toolkit | 2 | 4320 | 4287 | 3167 | 1153 | 1120 | 3164/3167 | 88.3% | 88.2% |
| es-toolkit-no-globalthis | 2 | 4283 | 4250 | 3137 | 1146 | 1113 | 3134/3137 | 88.2% | 88.4% |

### Flags

- **pathe x2**: 1/388 shared mutants classified differently
- **std-env x2**: wall ratio above the 0.5x target; 18/91 shared mutants classified differently; test selection fell back to the whole suite for 82/99 mutants (outside-test-execution)
- **es-toolkit x2**: 3/3167 shared mutants classified differently; Oximut outcomes differ between rounds; Stryker outcomes differ between rounds
- **es-toolkit-no-globalthis x2**: 3/3137 shared mutants classified differently; Oximut outcomes differ between rounds; Stryker outcomes differ between rounds

