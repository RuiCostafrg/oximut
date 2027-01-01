# Performance gate

The `perf-gate` check fails a change that makes Oximut's wall time, process-tree CPU time
or peak memory worse than its base commit, or that misses the absolute wall and CPU
targets against StrykerJS. It exists so the performance targets cannot regress silently. It runs
on two platforms, as two jobs of one workflow: `perf-gate` (Linux x64, `ubuntu-24.04`) and
`perf-gate-macos` (macOS arm64, `macos-15`).

Only `perf-gate` is required for merging. `perf-gate-macos` runs after the merge, on every push
to `main` that touches the measured code, because a macOS runner can take hours to arrive. On a
pull request it runs only with the `perf-full` label. The [release procedure](stable-release.md) includes reading its results: a failure is a
regression to fix or accept first, like a failure on Linux, and a cancelled run is not a pass.

Unlike [the real project benchmark](real-project-benchmark.md), which publishes evidence and
never fails on a missed target, this check has pass/fail rules. The rules, tolerances and
workloads are checked in ([`benchmarks/perf-gate.json`](../benchmarks/perf-gate.json),
[`benchmarks/perf_gate_rules.py`](../benchmarks/perf_gate_rules.py)).

## What it measures

The baseline is the pull request's base commit, not a pinned old commit. The workflow builds the
base and the head (the merge of the pull request into its base) on one runner, each with its own
binary and adapter directory (and zygote addon), then measures both before any other work.

| workload | what it exercises | candidates | rounds |
|---|---|---|---|
| `colord-scale` | 206 mutants on the vendored colord corpus at 4 workers (per-mutant cost) | base, head and StrykerJS 10.3.0 | 1 warmup + 8 |
| `ufo` | the pinned ufo project at 4 workers (start-up and test selection) | base and head | 1 warmup + 8 |
| `tslog` | the pinned tslog project at 4 workers (start-up and test selection) | base and head | 1 warmup + 8 |
| `es-toolkit-no-globalthis` | a large real project, hundreds of mutants | base and head | 1 warmup + 3 |

The worker counts in the table are the Linux ones. The settings of each platform are in the
`platforms` section of [`benchmarks/perf-gate.json`](../benchmarks/perf-gate.json):

| platform | runner | workers | memory gated against base | tolerances |
|---|---|---|---|---|
| `linux-x64` | `ubuntu-24.04`, 4 vCPUs | 4 (as above) | Pss and summed RSS | 5% wall and CPU, 5% Pss (8% on `colord-scale`), 8% summed RSS |
| `macos-arm64` | `macos-15`, 3 CPUs (a virtual Apple M1) | 2 (one CPU stays free for the harness; `colord-scale` runs Stryker at 2 workers too) | summed RSS | 15% wall and CPU, 6% summed RSS |

Both platforms run the same workloads, the same rounds, the same profiles and the same rules, and
the base and the head are built on the runner that measures them (the zygote addon builds on macOS
too, and a skipped build fails the job). The sampler is the harness's, which reads libproc on macOS
(`benchmarks/darwin_process.py`). A relevant pull request (one that passes the `changes` filter)
starts both jobs; on a macOS-only regression the Linux job passes and the other way round. The macOS
job takes about half an hour on the standard profile (19 to 35 minutes in the runs below, the Linux
job 17 to 30).

The first three run on every relevant pull request. The last one is heavy and runs only with the
`perf-full` label, nightly (today's main against the last commit older than 24 hours) and on a
manual run with `profile: full` or `all`.

Rounds are interleaved: the base and head swap places every round (base, head, then head, base,
and so on), and on `colord-scale` the Stryker run sits between them, so each Oximut run is
equally far from the Stryker run it is compared with. The warmup round is discarded. Every run is
a clean private copy with no cache.

Each run records:

* wall seconds;
* CPU seconds: user plus system of the whole process tree, from `wait4` (the same measurement as
  the other benchmarks);
* peak memory (on Linux three ways, on macOS three others, see below). **Pss**, Oximut's own peak of the proportional set size (from the report's
  `resources.peakAggregateRssBytes`: every shared page divided among the processes that map it, so
  copy-on-write pages that forks share are counted once); the harness's **summed RSS** (peak of the
  sum of `smaps_rollup` Rss, which counts a shared page once per process); and the harness's own
  **Pss** of the whole process tree (peak of the sum of `smaps_rollup` Pss, sampled the same way
  for every tool). On Linux, memory regressions against the base are judged on both Oximut's own Pss
  and the harness's summed RSS, each with its own tolerance. Summed RSS is the metric the 0.80 memory
  goal in [benchmarks.md](benchmarks.md) is judged on, so a change that cuts Pss and raises summed
  RSS (or the reverse) cannot slip through. Against Stryker, which has no Pss of its own, both
  harness figures are shown: summed RSS overstates Oximut (its forks share pages), the harness Pss
  is the like-for-like one. **macOS has no Pss.** There the record has the harness's summed RSS
  (peak of the sum of libproc resident sizes, which is what is gated against base and what the goal
  is judged on), Oximut's own peak figure (plain resident size sampled by Oximut itself about once
  a second, stored as `memory_oximut_rss_bytes` and shown as reference; `memory_pss_bytes` is null
  there) and the summed `phys_footprint` (`proc_pid_rusage`, what Activity Monitor shows as Memory).
  `phys_footprint` is the memory a process is charged for: dirty and compressed anonymous memory,
  IOKit mappings, non-volatile purgeable memory and page tables, excluding clean file-backed pages.
  It is shown as reference, never gated. Against Stryker on macOS the summed-RSS ratio is
  printed with its gap to the 0.80 goal and `phys_footprint` is printed beside it; neither is
  enforced, and the goal gap is shown for summed RSS only;
* the mutation outcome digest (`outcome_sha256`: a digest of every exact mutation identity and its
  outcome, with the listed outcomes of an [unstable mutant](#unstable-mutants) counted as one).

## Rules

Per platform, workload and metric (wall, CPU, and the memory metrics the platform gates):

1. **Regression against base.** Fail when the paired median ratio head/base is greater than
   `1 + tolerance` **and** the 95% bootstrap interval of that median lies entirely above 1.0
   (deterministic percentile bootstrap, 10000 draws, as the other benchmarks). A median above the
   tolerance whose interval includes 1.0 is a warning (not significant: rerun it).
2. **Absolute targets** (`colord-scale`, Oximut/Stryker median ratio): fail above 0.50 for wall
   time and 0.80 for CPU time. Peak memory against Stryker is printed, never enforced absolutely
   (only rule 1 applies to it). On Linux that is summed RSS (which counts a page the forks share
   once per process; this is the figure the 0.80 memory goal in [benchmarks.md](benchmarks.md) is
   judged on) and the harness's own Pss of the whole process tree for both tools. On macOS it is
   summed RSS and the summed `phys_footprint`. The goal gap is printed for summed RSS only; the
   harness Pss and `phys_footprint` are reference figures with no goal.
3. **Outcome identity.** Head and base must produce the same `outcome_sha256` on every workload,
   in every round. A pull request that changes mutant generation or outcomes on purpose uses the
   `perf-gate:outcomes-changed` label (see below). Mutants listed as unstable are the one exception
   (see [Unstable mutants](#unstable-mutants)).
4. **Measurement problems fail.** A failed run, a workload gate violation (a changed mutant set,
   fewer workers than matched, memory-pressure pauses), or too few rounds fails the gate. The gate
   never passes because it could not measure, and no label downgrades this.

Tolerances start at 5% (wall, CPU, Pss and summed RSS) and are set in `benchmarks/perf-gate.json`:
8% for `colord-scale` Pss on every platform it applies to, and per platform 8% for summed RSS on
Linux, 15% for wall and CPU and 6% for summed RSS on macOS. They layer, the later winning: the top
level, the platform's, the workload's, the platform's setting for that workload. See
[Noise and tolerances](#noise-and-tolerances) for how they were chosen.

## Unstable mutants

Some projects have tests that draw random numbers, so a mutant's outcome can change between two runs
of the same commit. A workload names those mutants in `unstable_mutants` in `benchmarks/perf-gate.json`,
each with its exact identity, the outcomes it may have and the reason. A listed mutant may vary among its
listed outcomes. Any other outcome (a timeout, for example) or a missing mutant still fails rule 3.
The raw outcome of every listed mutant is kept per run as `unstable_outcomes` in the workload's JSON.

`es-toolkit-no-globalthis` lists three. In the 64 reports of the four nightly runs of 2026-12-17 to
2026-12-20 (both platforms, base and head), these were the only ones of 4,283 mutants that changed:

| mutant | killed | survived | no coverage | why |
|---|---:|---:|---:|---|
| `sampleSize.ts` line 32, `selected.has(index)` -> `false` | 56 | 8 | 0 | matters only when the draw repeats an index |
| `sampleSize.ts` line 33, `{ index = step; }` -> `{}` | 39 | 15 | 10 | runs only when the draw repeats an index |
| `shuffle.ts` line 16, `arr.slice()` -> `arr` | 63 | 1 | 0 | survives when the shuffle returns the original order (1 in 120) |

The price is that the gate does not notice a change that always lets one of these three survive.

When the outcome check fails because rounds of one candidate disagree, the summary names the mutants
and the rounds. Read the project's test before listing one: a mutant belongs here only if the
test itself is random. If the test is deterministic, the difference is a bug in Oximut.

## Labels

Labels are read from the pull request on every run; adding or removing one re-runs the gate.

| label | effect |
|---|---|
| `perf-gate:accept-regression` | Performance failures (rules 1 and 2) become warnings. The job summary still lists exactly what regressed. Use it for a regression the maintainers accept, and say why in the pull request. |
| `perf-gate:outcomes-changed` | An outcome difference (rule 3) becomes a warning and the summary prints the diff (counts and the first changed mutants). Every performance rule still applies. |
| `perf-full` | Also runs the heavy `es-toolkit-no-globalthis` workload. |

Neither accepting label downgrades measurement problems (rule 4); `accept-regression` does not
excuse an outcome difference.

## Reading the result

Each job's summary is headed with its platform (`Performance gate (macos-arm64): PASS`). It has one table per comparison family: head against base (base, head, median ratio,
95% interval, tolerance, status) and head against StrykerJS (median ratio, target, status), then
the outcome and measurement checks. It also records the runner's CPU model. The artifact
`perf-gate-<platform>-<run id>-<attempt>` (`perf-gate-linux-x64-...`, `perf-gate-macos-arm64-...`) holds every measurement as JSON (`workload-*.json`,
`plan.json`, `decision.json`, `summary.md`) and every run's log and report.

## Rerunning it

* **On a pull request:** push, or re-run the job. Re-running on a fresh runner is the right first
  response to a surprising failure, because the verdict is a statistical one.
* **Manually:** run the *Performance gate* workflow (`workflow_dispatch`) on any branch. Inputs:
  `base` (a commit or ref; `head` compares the checked-out commit with itself, which is a noise
  run; empty is the merge base with main), `profile` (`pr`, `full`, `all`), `rounds` (measured
  rounds per workload) and `labels` (labels to apply as if set on a pull request). Both platform jobs run.
* **Locally** (Linux x86-64 or macOS arm64 with Node, Python and Cargo; build both candidates first;
  `--platform linux-x64|macos-arm64` overrides the host's platform, and `decide` reads the platform
  from `plan.json`):

  ```sh
  python3 benchmarks/perf_gate.py measure --profile pr \
    --base-binary base/oximut --base-adapter-dir base/packages/vitest-adapter --base-commit <sha> \
    --base-node-bin /path/to/base-node/bin \
    --head-binary target/release/oximut --head-adapter-dir packages/vitest-adapter --head-commit <sha> \
    --head-node-bin /path/to/head-node/bin \
    --output /tmp/perf-gate
  python3 benchmarks/perf_gate.py decide --measurements /tmp/perf-gate --labels '[]'
  ```

  `--base-node-bin` and `--head-node-bin` name the `bin` directory of the Node each side's `.node-version`
  pins. A side whose option is left out runs on the `node` on `PATH`. StrykerJS uses the head's.

  Keep the machine otherwise idle; the numbers are only comparable within one run.
* **Decision logic tests:** `python3 benchmarks/tests/test_perf_gate.py`.

## Limits

The ratios are host- and corpus-specific, measured on a shared 4 vCPU runner (Linux) or a 3-CPU
virtual Apple M1 (macOS). The macOS runner is much noisier, so its wall and CPU tolerance is wide
(15%): a wall or CPU regression smaller than that is not caught on macOS, only on Linux. Both candidates use
the head's harness. When the lockfiles match they share the head's `node_modules`, and only the binary
and adapter directory differ. When the pull request changes `package-lock.json`, the base gets its own
`npm ci`, so a dependency bump (such as the Vitest version the adapter pins exactly) is measured as
part of the change. Each candidate also runs on the Node its own `.node-version` pins, so a Node bump
is measured the same way; StrykerJS runs on the head's Node. A regression that appears only at
other worker counts, other projects or larger scales is outside the gate.

## Noise and tolerances

The tolerances were chosen from null runs: head and base had identical source, so every ratio
above 1.0 is runner and measurement noise. They ran as pull requests against the gate's own
branch (the merge ref differs from the base only by a one-line documentation change; both
sides are built separately from the same source). Each cell is the paired median ratio
head/base with its 95% bootstrap interval, on the standard `pr` profile with 6 measured rounds on
`colord-scale` (now 8) and 8 on `ufo` and `tslog`:

| run | workload | wall | CPU | memory (Pss) |
|---|---|---|---|---|
| PR #109 (null change) | colord-scale | 0.996 (0.986-1.006) | 1.003 (0.991-1.006) | 1.020 (0.968-1.047) |
| PR #109 (null change) | ufo | 0.998 (0.990-1.003) | 0.998 (0.994-1.006) | 0.998 (0.989-1.011) |
| PR #109 (null change) | tslog | 0.999 (0.994-1.003) | 0.998 (0.994-1.001) | 0.980 (0.927-1.013) |
| noise 1 | colord-scale | 1.030 (0.998-1.051) | 1.025 (0.992-1.046) | 1.037 (0.964-1.074) |
| noise 1 | ufo | 1.007 (0.972-1.029) | 1.005 (0.987-1.027) | 1.000 (0.993-1.008) |
| noise 1 | tslog | 0.991 (0.959-1.001) | 0.993 (0.962-1.008) | 1.002 (0.970-1.044) |
| noise 2 | colord-scale | 0.996 (0.982-1.003) | 0.999 (0.987-1.002) | 0.976 (0.947-1.018) |
| noise 2 | ufo | 1.002 (0.992-1.005) | 1.003 (0.989-1.007) | 1.003 (0.993-1.005) |
| noise 2 | tslog | 0.998 (0.990-1.007) | 1.000 (0.992-1.005) | 1.013 (0.995-1.043) |
| noise 3 | colord-scale | 1.006 (0.964-1.030) | 1.000 (0.993-1.022) | 0.975 (0.932-1.051) |
| noise 3 | ufo | 1.002 (0.979-1.013) | 0.997 (0.989-1.004) | 0.998 (0.988-1.009) |
| noise 3 | tslog | 1.006 (0.984-1.016) | 1.005 (0.981-1.017) | 0.998 (0.968-1.012) |

All 36 gated cells (four runs, three workloads, three metrics) passed with no warning (the first
run is this pull request's own, whose head differs from main only by the gate). Worst null medians:

| workload | wall | CPU | memory (Pss) |
|---|---|---|---|
| colord-scale | 1.030 | 1.025 | 1.037 |
| ufo | 1.007 | 1.005 | 1.003 |
| tslog | 1.006 | 1.005 | 1.013 |

The paired design cancels most drift: wall and CPU medians stayed within 3%, so the 5% tolerance
leaves at least two points of margin, and the second condition (the interval must exclude 1.0)
never held together with it in a null run (the highest interval lower bound on any metric was 1.0 or below). Memory on `colord-scale` is the noisy metric (Oximut samples its own Pss
about once a second and a run is short): a null interval reached 1.074, so that one metric uses
8%; on `ufo` and `tslog` the null medians stayed within 1.3% above 1.0 (the final run of this
pull request measured `tslog` Pss at 0.944, 0.889-0.991: noisy in both directions, but a false
failure needs a median above 1.05 with an interval above 1.0, which no null run produced) and 5%
stays. Runners differ in CPU model between runs (Xeon Platinum 8573C and Xeon 6975P-C were both
seen), so only ratios within one run are meaningful.

Regression proof: a throwaway branch added a 20 ms stall to every mutant worker. The gate failed
on `colord-scale` wall time (median 1.078, interval 1.055-1.082, tolerance 1.05) and passed CPU and
memory, as it must (the stall is idle time). The same stall moved `tslog` wall by 3.6% and `ufo` by
1.7%, which is under the tolerance, so a wall regression smaller than the tolerance on those
two workloads is not caught; `colord-scale` is the sensitive one. Rerun the null measurement
(`workflow_dispatch` with `base: head`) after changing the runner image, the workloads or the
tolerances.

## Summed RSS and the macOS platform: calibration and proof

The summed-RSS metric and the macOS job were added before the macOS memory work, which trades memory
against wall time and CPU. Their tolerances come from null runs again: `workflow_dispatch` with
`base: head` on the branch of the pull request that added them (#150), so head and base are the same
commit and every ratio away from 1.0 is runner noise. Seven runs calibrated the tolerances (C1 is the
pull request's first run, whose merge ref differs from main only in CI and benchmark files; C2 to C7
are dispatches). Four more runs (V1 to V4: the next pull request run and three dispatches) were then
made with the chosen tolerances and had to pass clean; they did. Each job measured on the standard `pr`
profile: 8 measured rounds on every workload (macOS also 8, at 2 workers). Run ids:
C1 47757721003, C2 47757745412, C3 47757757450, C4 47757769005, C5 47768655208, C6 47768670315,
C7 47768688098, V1 47773491520, V2 47773525020, V3 47773540772, V4 47773557162.

Each cell is the paired median ratio head/base with its 95% bootstrap interval.

### Linux x64 (`ubuntu-24.04`; AMD EPYC 9V74, EPYC 7763 and Xeon 6975P-C were all seen)

<details><summary>All 11 null runs</summary>

| run | workload | wall | CPU | memory (Pss) | memory (summed RSS) |
|---|---|---|---|---|---|
| C1 | colord-scale | 0.996 (0.983-1.031) | 0.999 (0.990-1.013) | 1.024 (0.944-1.092) | 0.975 (0.931-1.124) |
| C1 | ufo | 0.993 (0.986-1.000) | 0.999 (0.993-1.003) | 0.982 (0.959-1.029) | 0.995 (0.982-1.017) |
| C1 | tslog | 1.015 (0.993-1.056) | 1.004 (0.995-1.028) | 0.982 (0.945-1.038) | 0.988 (0.973-1.028) |
| C2 | colord-scale | 0.999 (0.987-1.002) | 0.997 (0.991-1.004) | 1.009 (0.910-1.071) | 0.991 (0.926-1.032) |
| C2 | ufo | 1.004 (0.996-1.021) | 1.003 (0.988-1.015) | 1.013 (0.975-1.017) | 1.029 (0.968-1.042) |
| C2 | tslog | 0.994 (0.974-1.023) | 1.001 (0.982-1.012) | 1.001 (0.957-1.048) | 0.975 (0.959-1.028) |
| C3 | colord-scale | 1.010 (0.998-1.033) | 1.011 (0.996-1.027) | 1.000 (0.934-1.008) | 0.994 (0.923-1.016) |
| C3 | ufo | 1.003 (0.990-1.013) | 1.002 (0.995-1.011) | 1.019 (0.945-1.044) | 0.994 (0.947-1.056) |
| C3 | tslog | 1.006 (0.988-1.014) | 1.001 (0.997-1.009) | 1.020 (0.963-1.071) | 1.019 (0.985-1.033) |
| C4 | colord-scale | 0.998 (0.976-1.008) | 0.997 (0.975-1.011) | 0.975 (0.924-0.997) | 1.007 (0.946-1.075) |
| C4 | ufo | 1.003 (0.983-1.011) | 1.001 (0.994-1.004) | 0.984 (0.946-1.007) | 0.997 (0.979-1.040) |
| C4 | tslog | 1.016 (0.978-1.060) | 1.008 (0.983-1.033) | 1.022 (0.989-1.052) | 1.057 (1.002-1.085) |
| C5 | colord-scale | 0.995 (0.976-1.008) | 0.994 (0.987-1.006) | 0.972 (0.962-1.013) | 1.006 (0.962-1.060) |
| C5 | ufo | 1.011 (0.992-1.018) | 1.006 (0.996-1.018) | 1.017 (0.970-1.036) | 0.983 (0.964-1.038) |
| C5 | tslog | 0.992 (0.970-1.015) | 0.998 (0.981-1.011) | 1.001 (0.931-1.055) | 1.000 (0.986-1.028) |
| C6 | colord-scale | 1.002 (0.994-1.012) | 0.999 (0.990-1.004) | 0.999 (0.959-1.053) | 0.992 (0.965-1.015) |
| C6 | ufo | 0.997 (0.992-1.012) | 1.000 (0.987-1.010) | 1.016 (0.996-1.050) | 0.992 (0.969-1.043) |
| C6 | tslog | 0.999 (0.984-1.015) | 0.994 (0.984-1.003) | 0.965 (0.923-0.985) | 0.989 (0.977-1.008) |
| C7 | colord-scale | 0.995 (0.985-1.012) | 0.996 (0.993-1.003) | 0.973 (0.967-1.077) | 0.945 (0.853-1.038) |
| C7 | ufo | 1.002 (0.985-1.011) | 0.997 (0.992-1.006) | 0.945 (0.895-0.997) | 0.974 (0.945-0.990) |
| C7 | tslog | 0.993 (0.961-1.013) | 0.997 (0.981-1.004) | 1.007 (0.981-1.090) | 0.981 (0.953-1.092) |
| V1 | colord-scale | 0.993 (0.986-1.003) | 0.997 (0.987-1.004) | 0.974 (0.946-1.036) | 0.975 (0.947-1.004) |
| V1 | ufo | 0.997 (0.990-1.009) | 1.000 (0.997-1.005) | 0.980 (0.959-1.094) | 0.998 (0.975-1.059) |
| V1 | tslog | 0.988 (0.979-1.014) | 0.997 (0.989-1.004) | 0.975 (0.875-1.017) | 0.970 (0.933-1.017) |
| V2 | colord-scale | 0.993 (0.957-1.007) | 0.997 (0.957-1.007) | 0.970 (0.877-1.026) | 0.981 (0.912-1.016) |
| V2 | ufo | 1.016 (0.984-1.037) | 1.018 (0.981-1.038) | 0.991 (0.919-1.014) | 1.007 (0.952-1.037) |
| V2 | tslog | 0.990 (0.959-1.030) | 0.990 (0.974-1.015) | 1.006 (0.936-1.045) | 0.999 (0.980-1.028) |
| V3 | colord-scale | 1.000 (0.991-1.023) | 0.995 (0.986-1.018) | 0.985 (0.954-1.029) | 1.030 (0.948-1.062) |
| V3 | ufo | 1.003 (0.991-1.012) | 1.001 (0.997-1.005) | 0.989 (0.939-1.036) | 0.955 (0.934-0.962) |
| V3 | tslog | 0.995 (0.990-1.011) | 1.004 (0.991-1.015) | 0.974 (0.883-1.041) | 0.994 (0.947-1.028) |
| V4 | colord-scale | 0.993 (0.988-1.007) | 0.997 (0.991-1.005) | 1.026 (0.972-1.058) | 1.017 (1.012-1.030) |
| V4 | ufo | 1.010 (0.997-1.023) | 1.001 (0.996-1.011) | 1.014 (1.001-1.028) | 1.013 (0.946-1.073) |
| V4 | tslog | 0.996 (0.989-1.013) | 0.998 (0.988-1.012) | 1.005 (0.950-1.054) | 0.987 (0.968-1.010) |

</details>

Worst null medians over the 11 runs:

| workload | wall | CPU | memory (Pss) | memory (summed RSS) |
|---|---|---|---|---|
| colord-scale | 1.010 (min 0.993) | 1.011 (min 0.994) | 1.026 (min 0.970) | 1.030 (min 0.945) |
| ufo | 1.016 (min 0.993) | 1.018 (min 0.997) | 1.019 (min 0.945) | 1.029 (min 0.955) |
| tslog | 1.016 (min 0.988) | 1.008 (min 0.990) | 1.022 (min 0.965) | 1.057 (min 0.970) |

Wall, CPU and Pss behave as in the table above (worst 1.018, tolerance 5%; `colord-scale` Pss 8%).
Summed RSS is noisier than Pss because it counts a shared page once per process that maps it, so the
peak depends on when the forks are sampled. At the original 5% C4 failed the gate on it, a real null
failure: `tslog` summed RSS 1.057 (1.002-1.085); the interval of `colord-scale` summed RSS reached
1.124 in C1. Linux summed RSS therefore uses **8%**, which leaves 2.3 points above the worst null
median (1.057) and, because a failure also needs the interval to exclude 1.0, no null run came close to
failing at 8%.

### macOS arm64 (`macos-15`, 2 workers; Apple M1 (Virtual), 3 CPUs)

<details><summary>All 11 null runs</summary>

| run | workload | wall | CPU | memory (summed RSS) |
|---|---|---|---|---|
| C1 | colord-scale | 0.983 (0.921-1.078) | 0.963 (0.870-1.096) | 0.977 (0.918-1.028) |
| C1 | ufo | 1.110 (0.927-1.273) | 1.110 (0.924-1.241) | 1.003 (0.987-1.044) |
| C1 | tslog | 0.992 (0.945-1.015) | 0.989 (0.955-1.001) | 0.975 (0.915-1.065) |
| C2 | colord-scale | 0.982 (0.882-1.033) | 0.994 (0.976-1.045) | 0.975 (0.940-1.011) |
| C2 | ufo | 0.994 (0.952-1.014) | 0.996 (0.976-1.002) | 0.991 (0.931-1.053) |
| C2 | tslog | 1.022 (0.934-1.116) | 1.025 (0.946-1.108) | 1.025 (0.984-1.058) |
| C3 | colord-scale | 0.974 (0.859-1.117) | 0.940 (0.874-1.111) | 0.992 (0.907-1.034) |
| C3 | ufo | 0.927 (0.844-1.071) | 0.921 (0.822-1.028) | 1.015 (0.974-1.076) |
| C3 | tslog | 0.939 (0.801-1.065) | 0.945 (0.818-1.051) | 0.926 (0.866-1.017) |
| C4 | colord-scale | 0.943 (0.840-1.008) | 0.966 (0.896-1.014) | 0.972 (0.936-0.988) |
| C4 | ufo | 1.006 (0.968-1.034) | 1.005 (0.968-1.025) | 0.981 (0.940-1.013) |
| C4 | tslog | 1.017 (0.964-1.036) | 1.016 (0.958-1.042) | 1.007 (0.932-1.067) |
| C5 | colord-scale | 0.857 (0.844-1.231) | 0.964 (0.853-1.154) | 0.984 (0.913-1.032) |
| C5 | ufo | 1.049 (0.949-1.302) | 1.057 (0.992-1.260) | 1.000 (0.967-1.043) |
| C5 | tslog | 1.072 (0.876-1.233) | 1.060 (0.889-1.242) | 0.983 (0.927-1.097) |
| C6 | colord-scale | 1.009 (0.854-1.178) | 1.065 (0.894-1.159) | 0.969 (0.929-1.012) |
| C6 | ufo | 0.921 (0.797-0.974) | 0.897 (0.791-1.002) | 0.985 (0.942-1.010) |
| C6 | tslog | 0.954 (0.897-1.059) | 0.944 (0.881-1.035) | 1.006 (0.900-1.101) |
| C7 | colord-scale | 0.943 (0.871-1.042) | 0.967 (0.921-1.038) | 1.026 (1.004-1.067) |
| C7 | ufo | 1.023 (0.932-1.070) | 1.018 (0.952-1.048) | 1.039 (0.971-1.081) |
| C7 | tslog | 1.006 (0.935-1.078) | 1.006 (0.898-1.078) | 1.026 (0.978-1.061) |
| V1 | colord-scale | 0.988 (0.864-1.137) | 1.022 (0.935-1.086) | 0.979 (0.939-1.009) |
| V1 | ufo | 1.024 (0.908-1.105) | 1.003 (0.914-1.087) | 0.955 (0.934-1.021) |
| V1 | tslog | 1.006 (0.993-1.154) | 1.003 (0.977-1.142) | 0.976 (0.952-1.036) |
| V2 | colord-scale | 1.110 (0.912-1.212) | 1.111 (0.984-1.192) | 0.937 (0.912-1.032) |
| V2 | ufo | 0.973 (0.915-1.106) | 1.008 (0.907-1.103) | 1.027 (0.937-1.065) |
| V2 | tslog | 0.959 (0.831-0.998) | 0.960 (0.834-1.035) | 0.986 (0.872-1.085) |
| V3 | colord-scale | 0.955 (0.941-1.038) | 0.994 (0.971-1.009) | 0.981 (0.947-1.006) |
| V3 | ufo | 0.995 (0.970-1.020) | 1.000 (0.989-1.016) | 1.024 (0.969-1.045) |
| V3 | tslog | 0.982 (0.971-1.045) | 0.992 (0.969-1.046) | 0.957 (0.944-1.054) |
| V4 | colord-scale | 1.045 (0.981-1.398) | 1.045 (0.984-1.318) | 0.956 (0.915-1.009) |
| V4 | ufo | 1.016 (0.977-1.141) | 1.025 (0.992-1.135) | 0.997 (0.967-1.080) |
| V4 | tslog | 0.967 (0.774-1.093) | 0.968 (0.760-1.083) | 0.976 (0.897-1.120) |

</details>

Worst null medians over the 11 runs:

| workload | wall | CPU | memory (summed RSS) |
|---|---|---|---|
| colord-scale | 1.110 (min 0.857) | 1.111 (min 0.940) | 1.026 (min 0.937) |
| ufo | 1.110 (min 0.921) | 1.110 (min 0.897) | 1.039 (min 0.955) |
| tslog | 1.072 (min 0.939) | 1.060 (min 0.944) | 1.026 (min 0.926) |

Wall and CPU on the macOS runner swing far more than on Linux: medians between 0.857 and 1.111 and intervals up to 0.76-1.40 wide (V4), and at 5% three of the first seven runs
warned, six warnings in all (for instance C1 `ufo` wall and CPU 1.110, interval 0.927-1.273). The paired design cancels
runner drift on Linux but cannot cancel a 3-CPU virtual machine's scheduling noise at a 20 to 50
second run. Wall and CPU on macOS therefore use **15%**, leaving four points above the worst null
median (1.111). The cost is stated plainly: a wall or CPU regression under about 15% is caught only
on Linux. Summed RSS on macOS is much steadier (worst median 1.039, interval up to 1.120), so it
uses **6%**, which is 2.1 points above the worst null median. With these tolerances none of the
eleven runs fails or warns on either platform (the first seven were also re-decided offline with the
final configuration and all pass).

Against Stryker on macOS (`colord-scale`, 2 workers) the null runs measured wall 0.33-0.34 and CPU
0.26-0.28 (both under the 0.50 and 0.80 targets) and summed RSS 0.71-0.73, a gap of about -0.08 to the
0.80 goal (printed, not enforced); `phys_footprint` was 0.52 of Stryker's.

### False failure on macOS

The pull request's run on its final commit (47780309680, first attempt) failed `perf-gate-macos` on
`colord-scale` wall (1.353, interval 1.099-1.537) and CPU (1.316) although the change touches no
Oximut code. The head was slower in all nine rounds, in every phase (even sub-millisecond ones), while
`ufo`, `tslog` and every memory metric passed. Re-running the job on a fresh runner passed (wall 0.990,
CPU 0.962). The earlier two pull request runs, which also build base and head separately, passed too.
The cause on that one runner is not known (the two binaries differ in hash on every run, as separate
builds do). Two consequences:

* a surprising macOS wall or CPU failure on code that cannot affect it is first re-run, as the
  [rerun section](#rerunning-it) says; a real regression reproduces;
* noise runs (`base: head`) now build the base separately instead of copying the head's executable,
  so they include build-to-build differences; the calibration runs above copied it (the pull request
  runs C1 and V1 did not).

### Regression proof

On a throwaway branch (deleted afterwards, never merged) a 64 MiB `Buffer`, filled and kept
alive, was added to the test workers; the workflow was dispatched with the pull request branch as the
base. Two runs:

1. **Controller only** (run 47768852529, the adapter's `m2-worker.ts`, at the initial 5% tolerances):
   the ballast was in one process rather than every worker, so it added only 30 to 78 MiB of summed
   RSS (6 to 11%), a small, memory-only regression that moves neither wall time nor CPU. macOS failed on
   summed RSS on `colord-scale` (1.060, interval 1.013-1.199, 540 to 570 MiB) and `ufo` (1.110, interval
   1.042-1.119, 612 to 671 MiB), and warned on `tslog` (1.066, interval 0.997-1.159); wall and CPU only
   warned (not significant). Linux failed on Pss on all three workloads and on summed RSS on `ufo` and
   `tslog`, while `colord-scale` summed RSS passed at 4.3% as it should under 5%. At the final tolerances
   (re-decided offline) the macOS `ufo` run still fails (1.110 against 6%), `tslog` still warns and
   `colord-scale` (1.060) passes: a regression of this size is caught on macOS by one workload of three.
2. **Every test worker** (run 47773509130, `lane-runner.mjs`, the final tolerances): the gate failed
   on both platforms. macOS (`perf-gate-macos` failed, 9 failures): summed RSS `colord-scale` 1.431
   (1.386-1.502), `ufo` 1.387 (1.352-1.441), `tslog` 1.234 (1.172-1.329), plus wall and CPU on all three
   workloads (the allocation is paid in every worker, for instance `colord-scale` wall 1.337,
   interval 1.038-1.966). Linux (12 failures, every gated metric on every workload): summed RSS 1.833,
   1.888 and 1.660, Pss 1.974, 1.878 and 1.510. The first run shows the macOS summed-RSS
   check failing on its own, with wall and CPU not significant.

Rerun the null measurement (`workflow_dispatch` with `base: head`, at least three times per platform)
after changing a runner image, a workload, the worker counts or any tolerance.
