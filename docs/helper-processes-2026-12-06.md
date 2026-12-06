# Fewer helper processes: summed RSS on small suites (2026-12-06)

Goal: peak summed RSS <= 0.80x of StrykerJS. Summed RSS charges a page that forked processes share
once per process, so every helper process (templates, the zygote) costs its whole resident set.

## Where the memory is at the peak (main, Linux, 2 workers, median of 8 rounds, MiB)

| project | total | controller | templates | lanes | zygote | CLI + scheduler |
|---|---|---|---|---|---|---|
| hookable | 561 | 203 | 3 x = 217 | 48 | 67 | 25 |
| pathe | 681 | 244 | 2 x = 153 | 178 | 68 | 36 |
| tslog | 1018 | 332 | 5 x = 400 | 160 | 68 | 73 |
| ufo | 770 | 252 | 4 x = 300 | 100 | 69 | 55 |
| std-env | 566 | 320 (2 procs) | none | 90 | 135 (2 zygotes) | 21 |

Templates (up to five idle ones at once, 70 to 95 MiB each) and the general zygote (67 MiB, alive for the
whole run after its first fork) are 40 to 55% of the peak on the projects that miss. The cause was
retention: a template was kept when it was one of the two most recent idle ones, and a file set that came
back in a later batch of 64 lanes was built again. std-env uses no template; its peak is the controller
and two zygotes, which neither change touches.

## The change

1. `group_by_helper` (scheduler): order lanes across the whole queue by the helper that serves them:
   general-zygote lanes first, then one file set after another, smaller first. Only the set a batch ends
   on can continue into the next batch, so the controller keeps one template and retires the rest as soon
   as their last lane is done (this replaces `IDLE_TEMPLATES`).
2. Retire the general zygote when a batch ends on a template's lanes, once its last worker is reaped. A
   later mutant that needs it starts it again.

Mutation outcomes are identical in every paired round (same outcome hash) on every project below.

## Paired results (same runner, alternating rounds, 8 rounds, median ratio new/main, 95% bootstrap CI)

Diagnostic run 47372954078 (workflow on `diag/d-memory`, not merged). "mid" is change 1 alone.

Linux x64 runners, 2 workers:

| project | summed RSS | wall | CPU |
|---|---|---|---|
| hookable | 0.800 [0.773, 0.812] (mid 0.834) | 1.076 [1.067, 1.084] | 0.966 |
| pathe | 0.804 [0.735, 0.825] (mid 0.893) | 1.043 [1.035, 1.054] | 1.026 |
| std-env | 1.004 [0.999, 1.014] | 1.001 | 1.005 |
| tslog | 0.772 [0.743, 0.790] (mid 0.779) | 0.994 [0.982, 1.013] | 0.965 |
| ufo | 0.755 [0.739, 0.780] (mid 0.851) | 0.981 [0.975, 1.021] | 0.987 |

Linux x64 runners, 4 workers:

| project | summed RSS | wall | CPU |
|---|---|---|---|
| hookable | 0.883 [0.843, 0.919] | 0.965 [0.890, 1.119] | 0.921 |
| pathe | 0.863 [0.842, 0.885] | 1.049 [0.965, 1.177] | 1.052 |
| tslog | 0.869 [0.842, 0.894] | 0.944 [0.884, 1.075] | 0.924 |
| ufo | 0.895 [0.880, 0.935] | 0.891 [0.820, 0.993] | 0.898 |

macOS (`macos-15`, 2 workers, 5 rounds; pathe did not finish within the job):

| project | summed RSS | wall | CPU |
|---|---|---|---|
| hookable | 0.870 [0.844, 0.880] | 1.045 [1.036, 1.053] | 0.957 |
| tslog | 0.860 [0.847, 0.939] | 0.967 [0.924, 0.991] | 0.959 |
| ufo | 0.812 [0.793, 0.864] | 0.979 [0.972, 0.986] | 0.992 |

es-toolkit-no-globalthis (3 rounds): summed RSS 0.88 [0.85, 0.98], wall 0.973. Outcome hashes differ
between rounds on both sides (the known one-mutant flake of that project), so identity is not asserted
there.

## Projection against Stryker (not measured)

Projected ratio = published Stryker ratio of the three-platform page (or `docs/macos-performance.md` for
macOS, taken as the `main` figure) times the paired RSS ratio above.

| cell | published / main | x paired | projected | meets 0.80 |
|---|---|---|---|---|
| x64 hookable 2w | 0.964 | 0.800 | 0.77 | yes, narrowly |
| x64 tslog 2w | 0.916 | 0.772 | 0.71 | yes |
| x64 tslog 4w | 0.830 | 0.869 | 0.72 | yes |
| x64 ufo 2w | 1.041 | 0.755 | 0.79 | borderline |
| arm64 hookable 2w | 0.943 | 0.800 | 0.75 | yes |
| arm64 pathe 2w | 0.815 | 0.804 | 0.66 | yes |
| arm64 tslog 2w | 0.960 | 0.772 | 0.74 | yes |
| arm64 tslog 4w | 0.848 | 0.869 | 0.74 | yes |
| arm64 ufo 2w | 1.041 | 0.755 | 0.79 | borderline |
| macOS tslog | 0.944 | 0.860 | 0.81 | no (CI reaches 0.89) |
| macOS ufo | 0.942 | 0.812 | 0.76 | yes |
| std-env, every platform | 0.93 to 1.13 | 1.00 | unchanged | no |

## Cost

Wall is flat on tslog and ufo and better on ufo 4w. It is worse on hookable 2w (+7.6% on Linux, +4.5% on
macOS) and pathe (+4% at 2w). The hookable trace shows why: one 1.1 s timeout lane exists in both runs;
with the new order it is the last lane of its batch, so the other slot idles for 1.1 s, where in the old
order it ran next to other lanes. That is tail skew from a deterministic lane order, not extra work (CPU
is lower). The perf-gate workloads (ufo and tslog at 4 workers, es-toolkit-no-globalthis) stay inside its
5% tolerance in this A/B.

## Not changed / remaining

- std-env: two processes classed as controller by the sampler (320 MiB together) and two zygotes (135 MiB); this is where its
  0.93 to 1.13 comes from, and neither change touches it.
- Controller RSS (200 to 330 MiB) is the largest single item left.
- Ordering the lanes of a group by expected duration, so a timeout candidate does not end a batch, would
  remove the hookable wall cost; it needs a duration signal the scheduler does not have for timeouts.
