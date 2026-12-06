# Job deadlines

Every job (a baseline run, a mutant run) has a deadline; a job still running when it
passes is stopped, its process tree reaped, and reported as `timeout`. A deadline that is
the same for every project fails in both directions: a large suite's baseline takes
minutes, a mutant that is evaluated at module load legitimately runs the whole suite, and
a mutant that loops forever in a tiny test file should not hold a worker for as long as
either. Oximut therefore derives each job's deadline from how long the baseline says that
job's tests take, the way StrykerJS does (`netTime * timeoutFactor + timeoutMS`, with a
separate dry-run timeout).

## Baselines

The original and the instrumented baseline each get `--baseline-timeout-ms`, **600000 ms
(ten minutes)** by default. The bound is only there to stop a hung suite; a slow one
should finish. With `--timeout-ms` and no `--baseline-timeout-ms`, the baseline gets the
`--timeout-ms` value, as it always did.

## Mutants

```text
mutant deadline = baseline time of the test files the mutant runs * --timeout-factor
                  + --timeout-constant-ms
```

* The baseline reports how long each test file took in its worker (import, environment
  and test setup, collection and the tests themselves; `baseline.fileTimings` in the
  report). The slowest of the baseline runs counts for each file, since they run with
  parallel workers and probes.
* A mutant runs the test files that selection chose for it, one after another in one
  fresh worker, so its time is the **sum** of those files' times. With per-test selection
  (the default) a file that runs only some of its tests counts its fixed cost (its time
  minus the sum of its tests' baseline times) plus the baseline time of the tests that run;
  a file with a test of unknown time counts whole. Tests of one file that share a name all run, so a name
  counts the sum of their times. A mutant evaluated outside any test (setup files, module load, `describe` bodies,
  `beforeAll`, collection) counts the whole of the files whose baseline worker evaluated it;
  when a worker could not name its file, attribution is unknown and it gets the sum over the
  whole suite. A mutant that selects every test (a module-load mutant every file
  evaluates, an incomplete coverage collection, `--no-test-selection`) gets the sum over
  the whole suite.
* `--timeout-factor` (default **1.5**, at least 1) leaves room for variance and for
  parallel baseline files running slower than a lone mutant.
* `--timeout-constant-ms` (default **10000**) covers what the baseline does not measure:
  forking the worker, collecting the test files and, for the first job of a cold shared
  controller, its start-up (job deadlines include it). It is also the floor: an
  infinite-loop mutant in a small test file is stopped after about ten seconds, not the
  30 that a fixed deadline used to cost.
* A mutant that runs as a **rolling lane** of the shared controller (the default with two
  or more workers) needs less: its clock starts when its worker is asked to run, after
  the controller is warm, the template ready and the worker forked. Such a job gets a
  constant of **5000 ms** (what StrykerJS adds) instead. On a traced colord-scale run
  with four workers the part of a lane's run that is not the tests was 3 ms until
  collection began, 7 ms (p90 15 ms) to collect and 12 ms (p90 34 ms) from the last test
  to the result. A lane that has to run on an ordinary worker anyway (a zygote watchdog
  rerun, or a fallback when the shared controller fails) gets the 5000 ms back, so a rerun's deadline is the
  full one. An explicit `--timeout-constant-ms` is used for every job and an explicit
  `--timeout-ms` is never derived. The report's `deadlineMs` is the deadline the first
  attempt ran under.
* A rolling lane also has a **CPU budget**, which stops it before its wall-clock
  deadline when it is looping:

  ```text
  lane CPU budget = baseline time of the test files the lane runs * --timeout-factor
                    + 1000 ms of CPU time
  ```

  The adapter reads the lane worker's CPU time (`/proc/<pid>/stat` on Linux, libproc on macOS) from the moment
  the worker is asked to run and stops the worker, with its process tree, as soon as
  it has used the budget. The outcome is the same `timeout`, reported as `busy` (the
  worker was on the CPU, so the zygote watchdog does not rerun it). Why a second limit
  next to the first: a wall-clock deadline must leave room for a busy host, so its
  constant is StrykerJS's 5 s, and every mutant that loops forever holds a worker for
  all of it. A worker's CPU time does not stretch when the host is busy, and a lane
  that finishes uses little of it: on traced es-toolkit runs (1209 lanes, 2 and 4
  workers on 4 vCPUs) a lane of a selective run used 10 ms at the median and at most
  200 ms, so 1000 ms leaves five times that to spare, while the 89 looping mutants
  used the whole 5 s. A lane that waits on timers or a stalled process uses no CPU
  and still gets the whole wall-clock deadline; a mutant that is slow but finishes
  within the budget is never cut short. The budget applies only to forked workers of
  the shared controller (not to thread isolation or ordinary workers), and an
  explicit `--timeout-ms` or `--timeout-constant-ms` turns it off: the deadline you
  chose is the only one. The report's `deadlineMs` stays the wall-clock deadline, so
  a `timeout` that is far below it was stopped by the budget.
* A rolling lane also has a **hit limit**, as StrykerJS has: it is stopped once it has
  taken its mutated branch too often.

  ```text
  lane hit limit = max(100 * evaluations of the mutant in the baseline, 100000)
  ```

  The switch of a mutant that sits inside a loop (`for`, `for in`, `for of`, `while`,
  `do while`) counts each time it takes the mutated branch; every other switch is
  unchanged, so the transformed modules do not grow (a mutant that loops through a callback
  or a call is left to its deadline and CPU budget). A forked lane worker that passes the limit exits at once,
  past any `catch` and exit handler, and the lane is a `timeout` (`Hit limit reached`,
  `busy`). The instrumented baseline counts the evaluations: a mutant it evaluated at most
  1,000 times has the floor. StrykerJS stops a mutant at 100 times its dry run's hits and
  reports a timeout; the floor means Oximut does so only where StrykerJS would, and leaves
  far room for mutants that fail by recursing until the stack overflows, which StrykerJS
  reports as timeouts but Oximut keeps as kills (on es-toolkit they take at most about
  8,000 evaluations). A mutant gets no limit when its file is not a shared switched module (static fallback modules carry no counter), carries no probes, test selection is
  off, coverage is incomplete, a probe stream did not report its counts, the worker is a
  thread, or the deadline is the user's own (`--timeout-ms`, `--timeout-constant-ms`).
* The result is bounded by 86400000 ms (24 h).

An adapter that reports no per-file times (a custom adapter) gets the baseline job's wall
time, spread over the baseline's workers, as the whole-suite time, and a selection of some
files takes its share of the tests. Files the adapter did not time are treated the same way.

## `--timeout-ms`: an explicit deadline

`--timeout-ms N` keeps its meaning: **one deadline of N ms for every job**, baselines and
mutants, with no derivation. Use it to reproduce a fixed policy or to make timeouts fast in
tests. `--baseline-timeout-ms` can still give the baseline its own.

## Lanes, rolling lanes and the zygote watchdog

* The deadline is part of each mutant's request, so every path that runs the job uses it:
  a one-job request, a lane of a barrier batch and a lane of a rolling batch.
* Lanes of one batch may have different deadlines. A lane has its own from the moment it
  starts (the start of the batch in a barrier batch), and the adapter stops its worker when
  that passes. The deadline of the batch itself is a bound that cannot fire while a lane
  could still run: for each round of `width` lanes in order, that round's longest lane
  deadline plus one second to report, summed.
* A mutant that times out under `--zygote` is rerun once on a normal worker, unless its
  worker was seen burning CPU or reported Vitest's own timeout (see [zygote.md](zygote.md)).
  The rerun is the same request with `bypassZygote` set, so it has the same scaled deadline.
* Controller start-up is charged to the first jobs of a cold controller as before, which is
  why the constant of a job that is not a lane is not small.

## Evidence

Each executed mutant records the deadline it ran under in `deadlineMs`
([report-schema.md](report-schema.md)). A `timeout` outcome with a deadline well above the
selected files' baseline time means the mutant really did not finish; one close to the
constant means the files were fast and the mutant looped.

A `timeout` is a detection, as in StrykerJS: it counts in the score's numerator
and denominator (`summary.detected = killed + timeout`), does not make the run
incomplete, and exits like a kill. It stays its own outcome so you can see it, and
outcome caching never reuses it because it depends on the machine's speed.
