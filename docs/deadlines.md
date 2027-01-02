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

A mutant whose deadline passes before its tests start (the inputs are still being read, or
the controller does not come up) is an `infrastructure-error`, not a `timeout`: nothing
showed that the tests detect it.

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
* The deadline covers everything up to the result: starting a controller when the mutant
  needs one, and the tests. A result that arrives in time is kept, even when the check for
  left-over processes that follows it cannot finish before the deadline. The controller is
  then closed and any process it leaves is killed, as when the check does find one.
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

  Every switch counts each time it takes the mutated branch, so a mutant that recurses or
  loops through a callback is stopped as well as one inside a loop. The counter sits in the
  helper function the switches of a module share, so it costs no code per switch. A forked lane worker that passes the limit exits at once,
  past any `catch` and exit handler, and the lane is a `timeout` (`Hit limit reached`,
  `busy`). The instrumented baseline counts the evaluations: a mutant it evaluated at most
  1,000 times has the floor. StrykerJS stops a mutant at 100 times its dry run's hits and
  reports a timeout; the floor means Oximut does so only where StrykerJS would, and leaves
  far room for mutants that fail by recursing until the stack overflows, which StrykerJS
  reports as timeouts but Oximut keeps as kills (on es-toolkit they take at most about
  8,000 evaluations). A mutant gets no limit when its file is not a shared switched module (static fallback modules carry no counter), carries no probes, test selection is
  off, coverage is incomplete, a probe stream did not report its counts, the worker is a
  thread, or the deadline is the user's own (`--timeout-ms`, `--timeout-constant-ms`).
* With a hit limit comes an **evaluation limit**, for a mutant that takes its branch once and
  leaves a loop in unmutated code without an end (a removed `step <= 0` check, a regex that
  lost its `g` flag). StrykerJS leaves those to its timeout.

  ```text
  lane evaluation limit = max(100 * evaluations of the module's mutants in the baseline, 3000000)
  ```

  Once the mutant has fired, every switch of its module that does not take its branch counts.
  The baseline figure is the sum over all mutants of that module and all test files, so it is
  at least what the lane's own tests evaluate. A lane past the limit ends as one past its hit
  limit does, with the same message. On traced es-toolkit, tslog, ufo and colord-scale runs
  a lane that finished evaluated at most 392,000 switches after its mutant fired, except in
  modules the baseline itself evaluates millions of times, where the factor decides. Of
  es-toolkit's 17 mutants that used their whole CPU budget, 15 end here instead. A loop that evaluates no switch of the mutant's module
  is still left to the deadline and the CPU budget.
* The result is bounded by 86400000 ms (24 h).

An adapter that reports no per-file times (a custom adapter) gets the baseline job's wall
time, spread over the baseline's workers, as the whole-suite time, and a selection of some
files takes its share of the tests. Files the adapter did not time are treated the same way.

## Idle stop: a test that can never finish

A mutant that stops a promise from ever resolving (a queue that never hands out its next
item, a `reduceAsync` that drops its continuation) leaves the lane worker blocked in the
event loop with nothing to wake it. Vitest fails the test only when its own timer fires after
`testTimeout`, 5 s by default, and the worker sits idle for all of it. On es-toolkit nine
mutants did that and held a lane slot for 18% of the run's slot time.

A forked lane worker (the zygote's, on Linux and macOS) therefore ends such a test early,
with exactly the failure Vitest gives it: the test's own timer callback is run at once, so
the error is `Test timed out in 5000ms` (or `Hook timed out in ...`), the lane's outcome
`timeout` with `timeoutKind` `test-timeout`, and everything after the timeout (`afterEach`,
`onTestFailed`, retries, later tests, `test.fails`) runs as it would have. The report,
outcome caching and the score see no difference except the shorter time.

Two waits outside a test are ended the same way:

* **A `beforeAll` or `afterAll` hook.** Vitest gives it `hookTimeout`, 10 s by default, which is
  later than the deadline of a mutant in a small project (about 5 s). Without the stop the lane
  was therefore killed at its deadline as `idle`, and the watchdog ran the mutant a second time.
  The hook now fails with `Hook timed out in 10000ms`, and `afterAll` still runs.
* **Loading a test or setup file**, for example a top-level `await` in the mutated module that
  never settles. Vitest has no timeout for it, so only the lane's deadline would end it, and the
  process must hold no live timer at all. The load fails with `Module load timed out: nothing is
  left that could finish it`, and the lane does not load its remaining files.

Both are a `timeout` with `timeoutKind` `test-timeout`, as the event loop was seen running: a
stalled process could not have made the checks, so there is nothing for a rerun to find out. An
`async` `describe` body, an `aroundAll` hook and the clean-up function a `beforeAll` returns are
not watched and still run to the deadline.

The stop is a proof about the process, not a guess from a quiet period. If nothing but that
timer can run before the deadline, running the callback early and at the deadline differ only
in the clock: the code that runs afterwards finds the same world either way. The worker
checks all of the following, in a timer callback of its own (so no script is queued behind the
check), and does nothing if any one is not met or not recognised:

| What could still happen before the deadline | How it is ruled out |
| --- | --- |
| a user timer, ref'd or unref'd, `setInterval`, `AbortSignal.timeout`, an internal Node timer, a queued `setImmediate` | Node's own timer lists (read with `--expose-internals`, which the zygote starts with) hold exactly one live timer, Vitest's deadline timer. `process.getActiveResourcesInfo()` cannot see unref'd timers; the lists can |
| Vitest's own timer is not the one for the running test or hook, or is about to fire | the runner's current deadline is that timer, unref'd, with no tracked operation waiting, at least 1 s away; the test is not concurrent. With no deadline (`timeout: 0`, `Infinity`) there is no timer and nothing is done. While a file loads there must be no such timer, and the lane's deadline takes its place |
| file system, DNS, write, connect or thread-pool requests, a pending `uv_async` wake-up | libuv's active request count is zero and no async handle has a pending send (the native addon reads them) |
| sockets, servers, UDP, TTYs, polls, child processes, watchers, signals, worker threads, message ports | no active handle of a kind that can deliver events except the IPC channel; every active child process, watcher, signal and stream handle, and every async handle, is one the zygote had before any program code (compared by address, kind, descriptor and callback or signal number, not by count), so a worker thread, `MessagePort`, server or `process.on('SIGHUP')` anywhere, module load and setup files included, is new |
| another libuv timer (the V8 platform's delayed tasks, an addon) | libuv's `uv_backend_timeout` is -1, or due more than a second after the deadline, and no handle is pending or closing. V8 schedules a memory clean-up after a collection: 30 s later on Node 26, but 8 s on Node 24, which would hold many stops back. The zygote therefore starts with `--gc-memory-reducer-start-delay-ms=30000`, Node 26's default, on both. A file load in a job whose deadline is later than that is only stopped once the clean-up is over |
| a reply from the Vitest main process (a dynamic import, `toMatchFileSnapshot`, any RPC) | the worker's IPC traffic is tracked at `process._send` and `message`: a query with an id is pending until its reply arrives, and a message that is not recognised turns the stop off |
| V8 platform tasks no libuv handle shows | a process that called asynchronous `WebAssembly`, `Atomics.waitAsync` or `FinalizationRegistry.prototype.register` from program code never stops (Node's own registries, in undici, and Vitest's mock registry are ignored) |

As an extra margin, not a replacement, the first check is made only after the test has run for
500 ms, and the same state, with no poll event and no IPC message between, must be seen at
three checks 250 ms apart, so a stop comes about 1 s into a hung test. A lane that does anything
at all in that second is never stopped, so the cost on an ordinary mutant (a test of a few
milliseconds) is one unref'd timer set and cleared per test.

The inputs (the timer lists, the handle census, the replaced globals) are taken in the zygote
before it forks and before any program code, templates included; a test file that runs a custom
Vitest environment, which is program code before the runner, is never stopped. What the program
can see of it: `process.execArgv` and `require('internal/...')` are as without it (its flags are
removed after the zygote has loaded what it needs, and an `internal/` request is refused as if
the flags had never been given; the ESM loader is not patched); `WebAssembly.compile`,
`instantiate`, their streaming variants, `Atomics.waitAsync` and
`FinalizationRegistry.prototype.register` are wrappers that keep the name and length of the
function but are not the same function object, and `process._send` is an accessor. The
`FinalizationRegistry` constructor, `instanceof` and `.constructor` are untouched.

`OXIMUT_IDLE_STOP=off` turns the stop off; `OXIMUT_IDLE_STOP_DEBUG=1` makes a lane worker print
why it was not idle on stderr. Workers that are not zygote lane workers (a fallback fork, a
thread, the baseline) are never stopped early. The implementation is
`packages/vitest-adapter/idle-stop.cjs` and `loopCensus` in `native/zygote-fork.c`; it depends
on Vitest's `runner._deadline` and Node's `internal/timers`, so a layout it does not recognise
disables it rather than breaks the run.

## `--timeout-ms`: an explicit deadline

`--timeout-ms N` keeps its meaning: **one deadline of N ms for every job**, baselines and
mutants, with no derivation. Use it to reproduce a fixed policy or to make timeouts fast in
tests. `--baseline-timeout-ms` can still give the baseline its own.

### A limit shorter than the tests

When N is shorter than the baseline time of the tests a mutant runs, the unchanged code would
run out of time too, so running out shows nothing about the mutant. Such a mutant is an
`infrastructure-error`, not a `timeout`: it is not scored, the run is incomplete and exits
with 2, and the first error says that the limit is too short and about how much time the tests
need. The baseline time is the one a derived deadline is built on (the sum over the selected
files, per-test selection included), without the factor and the constant. Up to 2.3.0 these
mutants counted as detected, so a limit that was far too short scored 100%.

* The rule looks at each mutant's own tests. In one run, a mutant with quick tests that loops
  is still a `timeout`, and one with slow tests is an `infrastructure-error`.
* A verdict reached within the limit stands: a mutant whose test fails in time is `killed`.
* A timeout of Vitest's own (`testTimeout`, `hookTimeout`) is not about the limit and stays a
  `timeout`. An adapter of your own has to report it with `timeoutKind` `test-timeout`; without
  that, it counts as running out of the limit.
* The hit limit, the evaluation limit and the CPU budget are off under `--timeout-ms`, so an
  endless loop in a mutant with slow tests is not told apart from slow tests: it is an
  `infrastructure-error` too.
* The baseline time of a file includes its import and setup. A rolling lane forked from a
  collected template has done those before its clock starts, so it can need less than the
  comparison assumes. An endless loop is then an `infrastructure-error` where the limit was
  in fact enough: the rule rather leaves a mutant unscored than claims a detection.
* Without measured file times the comparison uses the same estimate as a derived deadline (see
  above). That estimate can be higher than the real time. A run then ends incomplete rather
  than claim a detection.
* The zygote watchdog still reruns such a mutant once. The rerun's verdict counts if it
  finishes in time; if it runs out of time as well, the rule applies to it.
* The outcome cache needs no migration: it never stored a run with a `timeout`, and it does not
  store an incomplete one.

A limit only a little longer than the tests can still be too short in practice, because it also
covers what the baseline time leaves out, such as starting a worker. Leave a margin, or leave
`--timeout-ms` out.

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

A `timeout` is a detection, as in StrykerJS (but see
[a limit shorter than the tests](#a-limit-shorter-than-the-tests)): it counts in the score's numerator
and denominator (`summary.detected = killed + timeout`), does not make the run
incomplete, and exits like a kill. It stays its own outcome so you can see it, and
outcome caching never reuses it because it depends on the machine's speed.
