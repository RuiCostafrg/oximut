# Fewer helper processes: summed RSS on small suites (2026-12-06)

Goals against StrykerJS (ratio Oximut / Stryker, met only when the whole 95% CI is at or below):
wall <= 0.50, CPU <= 0.80, peak summed RSS <= 0.80. This change targets summed RSS, which charges a page
that forked processes share once per process, so every helper process (templates, the zygote) costs its
whole resident set. It does not aim at the wall or CPU goals: CPU is met everywhere already and the paired
CPU ratio below is 0.95 to 1.02; wall is within about 2% of main in every Linux cell (tslog gains 6%), so
the wall misses of the three-platform page (pathe, std-env, tslog 4w, es-toolkit 4w) are unchanged.

## Where the memory is at the peak (main, Linux, 2 workers, median of 8 rounds, MiB)

| project | total | controller | templates | lanes | zygote | CLI + scheduler |
|---|---|---|---|---|---|---|
| hookable | 561 | 203 | 3 x = 217 | 48 | 67 | 25 |
| pathe | 681 | 244 | 2 x = 153 | 178 | 68 | 36 |
| tslog | 1018 | 332 | 5 x = 400 | 160 | 68 | 73 |
| ufo | 770 | 252 | 4 x = 300 | 100 | 69 | 55 |
| std-env | 566 | 320 (2 procs) | none | 90 | 135 (2 zygotes) | 21 |

Templates (up to five idle ones at once, 70 to 95 MiB each) and the general zygote (67 MiB, alive for the
whole run after its first fork) are 32% (pathe), 46% (tslog), 48% (ufo) and 51% (hookable) of the peak. The cause was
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

Mutation outcomes are identical in every paired round (same outcome hash) on every project below, except
es-toolkit-no-globalthis, whose hashes differ between rounds on main as well (a known one-mutant flake).

Retirement rule (after review): the zygote is retired once lanes of the batch remain and none of them needs
it, where a lane needs it unless its template is known to be ready (a lane without a template, or whose
template is still building, failed or was rejected, counts as needing it; the check also runs when a
build resolves). A batch that ends on zygote lanes leaves it for the next batch; `close()` drops every
zygote that has no worker. A batch without precollect drops the template carried over from the one before.
The barrier path (a batch of no more lanes than slots, or threads) skips the rolling retirement rule and keeps
the zygote as before: all its lanes start together, so nothing inside the batch says when the zygote stops
being needed, and the last small batch is followed by `close()`.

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

## Projection against Stryker (superseded by the update below; not measured)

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

## Update: against main with #145, #146 and #148 (run 47639354967, `diag/d-memory2`)

Main now has the hit limit (#146), the fast zygote exit (#148) and selection precision (#145). The
timeout mutants of hookable (1) and pathe (4) are stopped by the hit limit (`lane_hit_limit` events in
the trace: 1 of 1 and 4 of 4), so the 1.1 s timeout lane that ended hookable's batches is gone. The
remaining skew was in pathe: the last batch (47 lanes) ran 2.4 s against 1.0 s, because the file sets
were ordered smallest first and so the costliest sets ended the queue. Lane groups are now ordered
costliest first (a lane's own `deadline_ms`, which follows the baseline time of its selected files, for
zygote lanes; the largest deadline of a set for a set), with sets too small for a template (fewer than
6 lanes over the queue) with the zygote lanes. Only the order inside the helper classes changed.

Paired against main 29c03b2, same runner, median new/main with 95% bootstrap CI, identical outcome hash in
every round:

| cell | rounds | summed RSS | wall | CPU |
|---|---|---|---|---|
| Linux x64 2w hookable | 8 | 0.802 [0.799, 0.810] | 0.999 [0.980, 1.013] | 0.973 |
| Linux x64 2w pathe | 8 | 0.837 [0.820, 0.854] | 1.016 [1.014, 1.026] | 0.985 |
| Linux x64 2w tslog | 8 | 0.733 [0.718, 0.743] | 0.941 [0.936, 0.948] | 0.951 |
| Linux x64 2w ufo | 8 | 0.762 [0.731, 0.788] | 0.991 [0.977, 1.008] | 0.984 |
| macOS 2w hookable | 6 | 0.879 [0.865, 0.942] | 0.851 [0.800, 0.888] | 0.865 |
| macOS 2w tslog | 6 | 0.927 [0.865, 0.974] | 0.864 [0.802, 0.974] | 0.890 |
| macOS 2w ufo | 6 | 0.885 [0.819, 0.908] | 1.057 [0.833, 1.301] | 1.069 |

The macOS wall ratios are noisy (a shared 3-CPU runner); ufo's interval straddles 1. The 4-worker
cells were not repeated: the earlier 4w run (above, before the three merges) was 0.86 to 0.90 on summed
RSS with wall inside its wide intervals.

Projection, a point estimate (not measured): published Stryker ratio of the three-platform page times the
paired summed-RSS ratio above. The target needs the whole 95% CI at or below 0.80, so the last column
multiplies the upper ends of both intervals, a conservative bound and not a real confidence interval.
macOS uses the "this change" column of `docs/macos-performance.md`, which is #143 and is now on main (the
"main + #142" column predates it).

| cell | published | x paired | point | upper bound | meets 0.80 |
|---|---|---|---|---|---|
| x64 hookable 2w | 0.964 [0.859, 0.969] | 0.802 [0.799, 0.810] | 0.77 | 0.79 | yes |
| x64 pathe 2w | 0.780 [0.759, 0.787] | 0.837 [0.820, 0.854] | 0.65 | 0.67 | yes |
| x64 tslog 2w | 0.916 [0.894, 0.925] | 0.733 [0.718, 0.743] | 0.67 | 0.69 | yes |
| x64 ufo 2w | 1.041 [1.032, 1.064] | 0.762 [0.731, 0.788] | 0.79 | 0.84 | borderline: the bound is above 0.80 |
| arm64 hookable 2w | 0.943 [0.881, 0.961] | 0.802 | 0.76 | 0.78 | yes |
| arm64 pathe 2w | 0.815 [0.800, 0.831] | 0.837 | 0.68 | 0.71 | yes |
| arm64 tslog 2w | 0.960 [0.944, 0.977] | 0.733 | 0.70 | 0.73 | yes |
| macOS hookable | 0.779 [0.769, 0.787] | 0.879 [0.865, 0.942] | 0.68 | 0.74 | yes |
| macOS tslog | 0.944 [0.926, 0.965] | 0.927 [0.865, 0.974] | 0.88 | 0.94 | no |
| macOS ufo | 0.942 [0.907, 0.999] | 0.885 [0.819, 0.908] | 0.83 | 0.91 | no |
| std-env, every platform | 0.93 to 1.13 | 1.00 | unchanged | | no |

The pre-#143 macOS column ("main + #142": hookable 0.944, tslog 1.216, ufo 1.175) would give 0.83, 1.13 and
1.04, but that code is no longer main.

## After review: the final code, re-measured (run 47648731178, Linux x64 2w, 6 rounds, main 29c03b2)

The retirement rule was reworked after review (see "Retirement rule" above). A first, conservative
version that held the zygote until every remaining lane's template was known ready cost most of the
gain on hookable and ufo (summed RSS 0.89 and 0.87): the zygote stayed resident while the next
template was built. The final rule does not wait for a template that is still building; if that
build fails, the pool starts the zygote again for the fallback lanes (a restart, not an error) and it
is retired after them. Paired against main, same runner, identical outcome hash in every round:

| cell | summed RSS | wall | CPU |
|---|---|---|---|
| hookable 2w | 0.818 [0.761, 0.838] | 1.001 [0.993, 1.010] | 0.975 |
| pathe 2w | 0.836 [0.814, 0.856] | 1.016 [1.002, 1.025] | 0.987 |
| tslog 2w | 0.748 [0.736, 0.771] | 0.941 [0.932, 0.958] | 0.949 |
| ufo 2w | 0.742 [0.728, 0.802] | 0.985 [0.972, 1.017] | 0.976 |

The projections above used the 8-round figures (hookable 0.802, ufo 0.762); with these, x64 hookable 2w
projects to 0.79 (upper bound 0.81, so not proven under 0.80) and x64 ufo 2w to 0.77 (upper bound 0.85).
macOS was not re-measured after the review changes.
