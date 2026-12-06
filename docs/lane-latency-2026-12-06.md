# Lane start and exit latency (2026-12-06)

Question: how much wall time do lane fork, start and exit cost, and what can be removed
without raising summed RSS? Evidence comes from per-lane critical-path traces
(`OXIMUT_TRACE_TIMELINE`, one shared monotonic clock) and paired same-runner A/B runs
at 2 workers.

## Where a lane's time goes

tslog (806 mutants, rolling lanes, 2 workers), median per job:

| Segment | macOS | Linux |
|---|---|---|
| fork requested to run sent (start) | 10.3 ms | 7.5 ms |
| run sent to result (collect + execute) | 66.6 ms | 67.0 ms |
| result to slot free (exit) | 0.28 ms | 0.25 ms |
| slot gap at batch boundaries (sum / window x slots) | 7.7 s / 124 s | 5.2 s / 107 s |
| lane busy share of window x slots | 96.5% | 96.5% |

- A lane worker is already killed at its result, so exit is off the critical path
  (the child's reap, 6 ms, overlaps the next lane's start).
- Start is 7-12% of a job; the batch-boundary gap is 4-6% of slot time. Both are small
  ceilings; the rest is test execution and timeouts.
- The one-controller-per-worker path (every mutant that needs the whole suite: std-env
  runs 82 of 99 that way) is different. Its jobs wait for Vitest's stop handshake after
  the result: `result -> reply` is 25 of 102 ms on macOS and 18.6 of 95 ms on Linux,
  of which `send_stop -> stopped` is 21.5 ms and 10 ms.

## Change shipped

A zygote worker is killed once every run and collect sent to it is answered, and the
stop is answered locally (`ZygoteChild.#killAtResult`). The zygote still reaps it.
`OXIMUT_ZYGOTE_FAST_EXIT=off` restores the stock stop. Shared lane workers already did
this; the change covers the unshared path.

## Paired results (run 47609465857, 10 rounds, median ratio [95% CI], vs fast exit off)

Every project had one outcome sha across all variants and rounds.

| Platform / project | wall | CPU | summed RSS |
|---|---|---|---|
| macOS std-env | 0.867 [0.824, 0.889] | 0.874 [0.857, 0.893] | 1.002 [0.989, 1.007] |
| macOS tslog | 0.952 [0.883, 1.043] | 0.930 [0.885, 1.028] | 1.048 [0.964, 1.089] |
| macOS pathe | 1.006 [0.913, 1.066] | 1.005 [0.905, 1.051] | 0.998 [0.990, 1.013] |
| Linux std-env | 0.946 [0.939, 0.966] | 0.945 [0.936, 0.963] | 0.985 [0.980, 0.989] |
| Linux tslog | 1.000 [0.995, 1.007] | 0.999 [0.994, 1.007] | 1.016 [1.001, 1.026] |
| Linux pathe | 0.999 [0.991, 1.006] | 0.999 [0.992, 1.004] | 0.999 [0.971, 1.030] |
| Linux ufo | 1.002 [0.994, 1.005] | 1.000 [0.995, 1.003] | 0.986 [0.946, 1.025] |

An earlier 8-round run (47363440576) agrees: macOS std-env 0.848, Linux std-env 0.968.
The gain is confined to projects whose mutants mostly run unshared (std-env); tslog,
pathe and ufo are neutral, as the traces predict. The goal misses on those projects are
not about stop latency.

## Tried and rejected

- Longer rolling batches (128 rounds per slot instead of 32). Wall 0.949 (tslog Linux)
  and 0.958 (ufo), but pathe summed RSS rose 8% on Linux [1.063, 1.087] and 10% on macOS
  [1.041, 1.116], with CPU +2.3% on Linux. Rejected: summed RSS is a goal metric.
- A pre-forked spare worker, forked before its lane is known (run 47363440576). No wall
  gain on Linux and summed RSS +4-6% (tslog 1.044, ufo 1.051, pathe 1.061). The macOS
  tslog gain (0.82) has CIs that overlap the variant without it.

## Remaining levers

Start (7-10 ms per job) and the batch-boundary gap are each at most about 5-8% of slot
time; removing either needs a way to avoid the extra resident memory those attempts cost.
