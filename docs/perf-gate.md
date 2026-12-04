# Performance gate

The `perf-gate` check fails a change that makes Oximut's wall time, process-tree CPU time
or peak memory worse than its base commit, or that misses the absolute wall and CPU
targets against StrykerJS. It exists so the performance targets cannot regress silently.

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
| `colord-scale` | 206 mutants on the vendored colord corpus at 4 workers (per-mutant cost) | base, head and StrykerJS 10.1.1 | 1 warmup + 8 |
| `ufo` | the pinned ufo project at 4 workers (start-up and test selection) | base and head | 1 warmup + 8 |
| `tslog` | the pinned tslog project at 4 workers (start-up and test selection) | base and head | 1 warmup + 8 |
| `es-toolkit-no-globalthis` | a large real project, hundreds of mutants | base and head | 1 warmup + 3 |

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
* peak memory three ways. **Pss**, Oximut's own peak of the proportional set size (from the report's
  `resources.peakAggregateRssBytes`: every shared page divided among the processes that map it, so
  copy-on-write pages that forks share are counted once); the harness's **summed RSS** (peak of the
  sum of `smaps_rollup` Rss, which counts a shared page once per process); and the harness's own
  **Pss** of the whole process tree (peak of the sum of `smaps_rollup` Pss, sampled the same way
  for every tool). Memory regressions against the base are judged on Oximut's own Pss. Against
  Stryker, which has no Pss of its own, both harness figures are shown: summed RSS overstates
  Oximut (its forks share pages), the harness Pss is the like-for-like one;
* the mutation outcome digest (`outcome_sha256`: a digest of every exact mutation identity and its
  outcome).

## Rules

Per workload and per metric (wall, CPU, memory):

1. **Regression against base.** Fail when the paired median ratio head/base is greater than
   `1 + tolerance` **and** the 95% bootstrap interval of that median lies entirely above 1.0
   (deterministic percentile bootstrap, 10000 draws, as the other benchmarks). A median above the
   tolerance whose interval includes 1.0 is a warning (not significant: rerun it).
2. **Absolute targets** (`colord-scale`, Oximut/Stryker median ratio): fail above 0.50 for wall
   time and 0.80 for CPU time. Peak memory against Stryker is printed twice, never enforced
   absolutely (only rule 1 applies to it): as summed RSS (which counts a page the forks share once
   per process; this is the figure the 0.80 memory goal in [benchmarks.md](benchmarks.md) is judged
   on) and as the harness's own Pss of the whole process tree for both tools (for reference), each
   with the gap to the 0.80 goal.
3. **Outcome identity.** Head and base must produce the same `outcome_sha256` on every workload,
   in every round. A pull request that changes mutant generation or outcomes on purpose uses the
   `perf-gate:outcomes-changed` label (see below).
4. **Measurement problems fail.** A failed run, a workload gate violation (a changed mutant set,
   fewer workers than matched, memory-pressure pauses), or too few rounds fails the gate. The gate
   never passes because it could not measure, and no label downgrades this.

Tolerances are 5% for wall, CPU and memory, except 8% for `colord-scale` memory, set in
`benchmarks/perf-gate.json` (a workload may override them). See [Noise and tolerances](#noise-and-tolerances) for how they were chosen.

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

The job summary has one table per comparison family: head against base (base, head, median ratio,
95% interval, tolerance, status) and head against StrykerJS (median ratio, target, status), then
the outcome and measurement checks. It also records the runner's CPU model. The artifact
`perf-gate-<run id>-<attempt>` holds every measurement as JSON (`workload-*.json`,
`plan.json`, `decision.json`, `summary.md`) and every run's log and report.

## Rerunning it

* **On a pull request:** push, or re-run the job. Re-running on a fresh runner is the right first
  response to a surprising failure, because the verdict is a statistical one.
* **Manually:** run the *Performance gate* workflow (`workflow_dispatch`) on any branch. Inputs:
  `base` (a commit or ref; `head` compares the checked-out commit with itself, which is a noise
  run; empty is the merge base with main), `profile` (`pr`, `full`, `all`), `rounds` (measured
  rounds per workload) and `labels` (labels to apply as if set on a pull request).
* **Locally** (Linux x86-64 with Node, Python and Cargo; build both candidates first):

  ```sh
  python3 benchmarks/perf_gate.py measure --profile pr \
    --base-binary base/oximut --base-adapter-dir base/packages/vitest-adapter --base-commit <sha> \
    --head-binary target/release/oximut --head-adapter-dir packages/vitest-adapter --head-commit <sha> \
    --output /tmp/perf-gate
  python3 benchmarks/perf_gate.py decide --measurements /tmp/perf-gate --labels '[]'
  ```

  Keep the machine otherwise idle; the numbers are only comparable within one run.
* **Decision logic tests:** `python3 benchmarks/tests/test_perf_gate.py`.

## Limits

The ratios are host- and corpus-specific, measured on a shared 4 vCPU runner. Both candidates use
the head's harness. When the lockfiles match they share the head's `node_modules`, and only the binary
and adapter directory differ. When the pull request changes `package-lock.json`, the base gets its own
`npm ci`, so a dependency bump (such as the Vitest version the adapter pins exactly) is measured as
part of the change. A regression that appears only at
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
