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
| `colord-scale` | 206 mutants on the vendored colord corpus at 4 workers (per-mutant cost) | base, head and StrykerJS 10.1.1 | 1 warmup + 6 |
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
* peak memory two ways. **Pss**, Oximut's own peak of the proportional set size (from the report's
  `resources.peakAggregateRssBytes`: every shared page divided among the processes that map it, so
  copy-on-write pages that forks share are counted once), and the harness's **summed RSS**
  (peak of the sum of `smaps_rollup` Rss, which counts a shared page once per process). Memory
  regressions are judged on Pss; summed RSS is recorded, shown, and used for the comparison with
  Stryker (which has no Pss);
* the mutation outcome digest (`outcome_sha256`: a digest of every exact mutation identity and its
  outcome).

## Rules

Per workload and per metric (wall, CPU, memory):

1. **Regression against base.** Fail when the paired median ratio head/base is greater than
   `1 + tolerance` **and** the 95% bootstrap interval of that median lies entirely above 1.0
   (deterministic percentile bootstrap, 10000 draws, as the other benchmarks). A median above the
   tolerance whose interval includes 1.0 is a warning (not significant: rerun it).
2. **Absolute targets** (`colord-scale`, Oximut/Stryker median ratio): fail above 0.50 for wall
   time and 0.80 for CPU time. Peak memory against Stryker is about 0.9 today, short of the 0.80
   goal: it is printed with the gap and never fails; only rule 1 applies to it.
3. **Outcome identity.** Head and base must produce the same `outcome_sha256` on every workload,
   in every round. A pull request that changes mutant generation or outcomes on purpose uses the
   `perf-gate:outcomes-changed` label (see below).
4. **Measurement problems fail.** A failed run, a workload gate violation (a changed mutant set,
   fewer workers than matched, memory-pressure pauses), or too few rounds fails the gate. The gate
   never passes because it could not measure, and no label downgrades this.

Tolerances are 5% for wall, CPU and memory, set in `benchmarks/perf-gate.json` (a workload may
override them). See [Noise and tolerances](#noise-and-tolerances) for how they were chosen.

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
the head's `node_modules` (a dependency change in the pull request applies to both) and the
head's harness; only the binary and adapter directory differ. A regression that appears only at
other worker counts, other projects or larger scales is outside the gate.

## Noise and tolerances

To be completed with the main-versus-main runs.
