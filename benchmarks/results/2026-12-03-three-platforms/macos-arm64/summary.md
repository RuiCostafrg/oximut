## Multi-project benchmark: Oximut (default flags) vs StrykerJS

Ratios are Oximut / Stryker, paired per round: below 1 means Oximut is faster or cheaper. `n` is the number of paired rounds behind the interval. K/S/NC is killed / survived / no-coverage (timeouts are appended when present). Each cell ran on its own GitHub runner, so compare ratios within a row, not walls across rows.

Scope: matched. `matched` limits Stryker to the operators that correspond to Oximut's families (every operator except `CallExpression`, which is not an operator Oximut mirrors); the tools still generate different mutants, so the mutant counts are shown.

Platform: Darwin arm64.

On macOS memory is summed RSS only (there is no Pss): a page shared by forks counts once per process, so these memory ratios must not be compared with Linux Pss ratios. CPU is the `wait4` rusage of the root process and the descendants reaped within its tree; CPU of orphaned processes is not counted.

### Start-up dominated: small scopes (parity corpus)

| Project | Workers | CPU | Mutants Oximut / Stryker | Oximut wall s | Stryker wall s | Wall ratio [95% CI] | CPU ratio [95% CI] | RSS ratio [95% CI] | Pss ratio [95% CI] | Oximut outcome sha | Oximut K/S/NC | Stryker K/S/NC | Flags |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| hookable | 2 | Apple M1 (Virtual) | 339 / 336 | 13.3 | 30.0 | 0.423x [0.375, 0.559] (n=5) | 0.314x [0.309, 0.340] | 0.953x [0.950, 0.968] | n/a | `79e23ca9f7d0` | 210/100/28 (+1 timeout) | 209/99/27 (+1 timeout) | - |
| hookable | 4 | Apple M1 (Virtual) | skipped: oversubscribed |  |  |  |  |  |  |  |  |  | 4 workers exceed the 3 usable CPUs: Oximut would cap its workers and Stryker would not, so the cell is not a matched comparison |
| pathe | 2 | Apple M1 (Virtual) | 498 / 484 | 49.2 | 65.8 | 0.747x [0.644, 0.845] (n=5) | 0.580x [0.532, 0.662] | 0.845x [0.838, 0.911] | n/a | `6830e3d3c7a7` | 436/55/3 (+4 timeout) | 420/55/3 (+4 timeout, 2 invalid) | wall ratio above the 0.5x target; 1/388 shared mutants classified differently |
| pathe | 4 | Apple M1 (Virtual) | skipped: oversubscribed |  |  |  |  |  |  |  |  |  | 4 workers exceed the 3 usable CPUs: Oximut would cap its workers and Stryker would not, so the cell is not a matched comparison |
| std-env | 2 | Apple M1 (Virtual) | 99 / 100 | 6.4 | 9.2 | 0.691x [0.612, 0.843] (n=5) | 0.577x [0.542, 0.736] | 0.943x [0.922, 0.948] | n/a | `94b8c5639d5e` | 95/4/0 | 75/5/0 (+20 invalid) | wall ratio above the 0.5x target; 18/91 shared mutants classified differently; test selection fell back to the whole suite for 82/99 mutants (outside-test-execution) |
| std-env | 4 | Apple M1 (Virtual) | skipped: oversubscribed |  |  |  |  |  |  |  |  |  | 4 workers exceed the 3 usable CPUs: Oximut would cap its workers and Stryker would not, so the cell is not a matched comparison |
| tslog | 2 | Apple M1 (Virtual) | 848 / 846 | 65.9 | 114.1 | 0.634x [0.545, 0.682] (n=5) | 0.506x [0.454, 0.574] | 1.237x [1.151, 1.265] | n/a | `307ba421e2f3` | 562/225/42 (+19 timeout) | 558/225/41 (+22 timeout) | wall ratio above the 0.5x target |
| tslog | 4 | Apple M1 (Virtual) | skipped: oversubscribed |  |  |  |  |  |  |  |  |  | 4 workers exceed the 3 usable CPUs: Oximut would cap its workers and Stryker would not, so the cell is not a matched comparison |
| ufo | 2 | Apple M1 (Virtual) | 723 / 706 | 25.7 | 47.6 | 0.541x [0.514, 0.626] (n=5) | 0.372x [0.366, 0.427] | 1.148x [1.139, 1.176] | n/a | `e583f49132ea` | 607/74/42 | 590/74/42 | wall ratio above the 0.5x target |
| ufo | 4 | Apple M1 (Virtual) | skipped: oversubscribed |  |  |  |  |  |  |  |  |  | 4 workers exceed the 3 usable CPUs: Oximut would cap its workers and Stryker would not, so the cell is not a matched comparison |

### Per-mutant dominated: large scopes

| Project | Workers | CPU | Mutants Oximut / Stryker | Oximut wall s | Stryker wall s | Wall ratio [95% CI] | CPU ratio [95% CI] | RSS ratio [95% CI] | Pss ratio [95% CI] | Oximut outcome sha | Oximut K/S/NC | Stryker K/S/NC | Flags |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| es-toolkit | 2 | Apple M1 (Virtual) | **failed** |  |  |  |  |  |  |  |  |  | round 0 oximut: oximut: exit code -9; timed out |
| es-toolkit | 4 | Apple M1 (Virtual) | skipped: oversubscribed |  |  |  |  |  |  |  |  |  | 4 workers exceed the 3 usable CPUs: Oximut would cap its workers and Stryker would not, so the cell is not a matched comparison |
| es-toolkit-no-globalthis | 2 | Apple M1 (Virtual) | **failed** |  |  |  |  |  |  |  |  |  | round 0 oximut: oximut: exit code -9; timed out |
| es-toolkit-no-globalthis | 4 | Apple M1 (Virtual) | skipped: oversubscribed |  |  |  |  |  |  |  |  |  | 4 workers exceed the 3 usable CPUs: Oximut would cap its workers and Stryker would not, so the cell is not a matched comparison |

### Where the time goes

| Project | Workers | Vitest suite s | Oximut mutation-phase share of wall | Oximut mutants on the whole suite | Oximut timeouts | Oximut ms/mutant (wall) | Stryker ms/mutant (wall) | Stryker initial run s | Stryker mutation-phase share of wall |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| hookable | 2 | 0.7 | 97% | 8 | 1 | 39 | 89 | 0.0 | 80% |
| pathe | 2 | 1.0 | 105% | 64 | 4 | 99 | 136 | 0.0 | 91% |
| std-env | 2 | 0.7 | 76% | 82 | 0 | 65 | 92 | 0.0 | 87% |
| tslog | 2 | 2.2 | 86% | n/a | 19 | 78 | 135 | 0.0 | 53% |
| ufo | 2 | 1.7 | 94% | 38 | 0 | 36 | 67 | 1.0 | 101% |

### Mutant overlap and agreement

| Project | Workers | Oximut mutants | Stryker mutants | Same edit in both | Oximut only | Stryker only | Shared: same verdict | Oximut detected | Stryker detected |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| hookable | 2 | 339 | 336 | 219 | 120 | 117 | 219/219 | 62.2% | 62.5% |
| pathe | 2 | 498 | 484 | 388 | 110 | 96 | 387/388 | 88.4% | 88.0% |
| std-env | 2 | 99 | 100 | 91 | 8 | 9 | 73/91 | 96.0% | 93.8% |
| tslog | 2 | 848 | 846 | 658 | 190 | 188 | 658/658 | 68.5% | 68.6% |
| ufo | 2 | 723 | 706 | 519 | 204 | 187 | 519/519 | 84.0% | 83.6% |

### Flags

- **pathe x2**: wall ratio above the 0.5x target; 1/388 shared mutants classified differently
- **std-env x2**: wall ratio above the 0.5x target; 18/91 shared mutants classified differently; test selection fell back to the whole suite for 82/99 mutants (outside-test-execution)
- **tslog x2**: wall ratio above the 0.5x target
- **ufo x2**: wall ratio above the 0.5x target

