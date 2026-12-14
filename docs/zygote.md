# Zygote workers (Linux and macOS)

With `--execution fresh` every mutant runs in a fresh Vitest worker process that
starts from scratch: it forks, imports Vitest and runs the tests. Persistent
execution is the default, and on Linux and macOS persistent runs use the zygote by default:
the controller instead keeps **one warm Node process** (the zygote) that
has already imported what a worker needs, and `fork()`s each mutant worker from
it. Every mutant still runs in its own process; only the start-up cost goes away.

## macOS

The addon builds on macOS (`scripts/build-zygote-addon.py` uses `clang -bundle
-undefined dynamic_lookup`, with no glibc check) and the zygote, precollected
templates and rolling lanes are on by default there too, with the same opt-outs.
The two Linux-specific repairs in `zygote-fork.c` (re-enabling V8's
`MADV_DONTFORK` heap mappings, and re-initialising the glibc condition variable
that idle V8 worker threads sleep on) are compiled out on macOS, which has neither
`/proc` nor that glibc layout: `fork()` is followed only by `uv_loop_fork` (and the
code range below), and the tests below pass without them. For the same reason the Linux check that no V8 worker
thread is mid-task (`fork` returning `-2`) does not exist there.

One macOS-specific change makes `fork()` cheap there. V8 keeps compiled code in a
`MAP_JIT` code range (256 MiB on Apple Silicon, almost all of it untouched), and XNU
does not copy-on-write `MAP_JIT` memory: `fork()` walks the whole range, which cost 4
to 9 ms per fork of a Vitest process on a `macos-15` runner, against under 1 ms on
Linux. The addon therefore leaves the range out of the child
(`minherit(VM_INHERIT_NONE)`) and the child, before any JavaScript runs, maps a new
`MAP_JIT` region at the same address and copies in the pages that hold code, which the
parent saved first. The parent waits for the child to confirm; anything unexpected (a
region of another shape, more code than 32 MiB, an address that is taken) falls back
to a plain `fork()`. `OXIMUT_JIT_FORK=0` turns it off.

Evidence: the zygote, precollect and rolling-lane adapter tests and the M1-M5
acceptance suite run against the macOS addon on a `macos-15` arm64 runner in CI.
This is fixture evidence, not a soak test: a fork from a multi-threaded process is
only as safe as the state the other threads leave behind, and the timeout watchdog
(which reruns a stalled lane on a normal worker) is the safety net. Opt out with
`--no-zygote` if you see a hang.

## Measured effect

On the `colord-scale` workload at 4 workers, the zygote alone against Stryker
measured **0.74x wall time, 0.58x CPU time and 0.65x peak memory**. Stock Oximut
was about 1.0x wall on the same workload. This is one workload on one machine;
see [real-project-benchmark.md](real-project-benchmark.md) for the method and run
the benchmark on your own project before relying on it.

## Requirements

- Linux with glibc, or macOS (musl/Alpine and Windows use normal workers). See [macOS](#macos).
- A C compiler at install time. The installer builds the addon
  (`packages/vitest-adapter/native/zygote-fork.c`, via
  `scripts/build-zygote-addon.py`) and prints a skip notice when it cannot; the
  install still succeeds. See [install.md](install.md).
- `--execution persistent`, `--isolation fresh-process` (the default) and the
  reference persistent adapter. Other combinations are rejected at start-up.

## Defaults and opt-outs

Persistent execution and test selection are the defaults, and the fast modes
that build on them turn on by themselves when their prerequisites hold. Each mode
is *auto* unless you pass its flag: the positive flag requires the mode (an
error when a prerequisite is missing), the `--no-` flag turns it off, and
naming both is an error.

| Mode | Default | Opt out | Needs |
| --- | --- | --- | --- |
| Persistent execution | on | `--execution fresh` | none (fresh is the CI reference) |
| Test selection | on, per test | `--no-test-selection`; `--test-selection-granularity file` keeps whole files | none |
| Zygote | auto | `--no-zygote` | Linux or macOS, persistent, `--isolation fresh-process`, reference adapter |
| Zygote precollect | auto | `--no-zygote-precollect` | zygote on, test selection on, shared controller (two or more workers) |
| Rolling lanes | auto | `--no-rolling-lanes` | shared controller (persistent, two or more workers, no `--no-shared-controller`) |

A zygote worker that nothing is left to ask is killed at its result instead of running
Vitest's stop handshake (teardown request, wait, signal, wait for exit). The one-controller
per-worker path does this when the worker is a forked, attached zygote child (not a
fallback real process), at least one test file has finished, and every run and collect it
was sent is answered; otherwise the stock stop runs. Shared rolling-lane workers have
always been killed at their result by the lane runner. `OXIMUT_ZYGOTE_FAST_EXIT=off`
restores the stock stop on the one-controller path only; it does not change the shared
lanes. The worker's compile-cache flush on stop does not run for a killed worker
([measurements](lane-latency-2026-12-06.md)).

`--workers` defaults to `auto` (StrykerJS's rule on the CPU limit; see
[M5](m5.md#worker-count)), so these modes are on by default on any host with at
least two usable CPUs. `--workers 1` turns the shared controller, precollect and
rolling lanes off.

A missing prerequisite silently skips an *auto* mode. The run prints one line to
stderr before it starts, for example

```
oximut: modes: execution=persistent (default), test-selection=on (default), granularity=test (default), workers=3 (auto: 4 CPUs), zygote=on (auto), zygote-precollect=on (auto), rolling-lanes=on (auto)
```

naming the resolved modes and whether each was explicit, default or auto, with
the reason an auto mode is off. The same modes appear in the report's execution
diagnostic, and the outcome cache fingerprint covers the resolved modes (not the
flags), so results cached under other modes are never reused.

## Enabling it

The zygote is **on by default** for persistent runs on Linux and macOS with
`--isolation fresh-process` and the reference persistent adapter. Otherwise
(other OS, fresh execution, `--isolation fresh-thread`, a custom adapter) it is
off silently. If the native addon is missing or fails to load, normal workers
run instead.

```sh
oximut --root . --source src/subject.ts              # auto
oximut --root . --source src/subject.ts --no-zygote  # opt out
oximut --root . --source src/subject.ts --zygote     # require it
```

An explicit `--zygote` errors when its prerequisites do not hold; combining it
with `--no-zygote` is an error.

`OXIMUT_ZYGOTE=1` is the adapter-level switch the CLI sets; you do not need it.

## Fallbacks

Oximut falls back to normal forked workers, with a diagnostic, when:

- the addon is missing or cannot be loaded;
- the zygote dies, or is not ready within 10 seconds.

Outcomes do not change; the run only loses the speed-up. After a zygote failure
every later worker in that run is a normal fork.

## Timeout watchdog

A zygote worker that deadlocks looks like a timeout, which a normal worker would
not produce. So the controller treats a zygote timeout with suspicion, unless the
adapter saw that the worker was alive and working:

- The adapter reads a lane worker's CPU time (`/proc/<pid>/stat` on Linux; on macOS
  libproc through the zygote addon, and `ps -o time=` only without a built addon,
  because starting `ps` stalls the controller for milliseconds per reading) a fifth
  of the
  deadline (100 ms to 2 s) before the deadline and again when the deadline stops it,
  and reports the timeout as `timeoutKind`: `busy` (at least 20% of a core used in
  that window: a real infinite loop), `idle` (the worker was not running: a stalled
  or deadlocked process) or, when Vitest's own test timeout fired in a worker that
  answered, `test-timeout`. A deadlocked fork child sleeps on a futex; a looping
  mutant burns CPU to the last millisecond. Progress events are not used: a
  synchronous loop blocks the event loop that would send them, and the V8 deadlock
  happened during garbage collection, which also occurs after tests started.
- A lane that uses up its CPU budget before its deadline ([deadlines.md](deadlines.md))
  is stopped as `busy` without the sampling window: it has proved itself by its CPU time.
- A `busy` or `test-timeout` timeout is the mutant's own: **no rerun**, the verdict
  stands, and the diagnostics count it (`zygote watchdog: N timeouts kept without a
  rerun`).
- Any other timeout (`idle`, no evidence, an adapter that reports none, a job that
  was not a lane) is **rerun once on a normal worker**. The rerun's result is the one
  reported. It is the same request, so it has the mutant's own scaled deadline
  ([deadlines.md](deadlines.md)).
- If the rerun does **not** time out (a mismatch), the zygote is **disabled for
  the rest of the run**.
- If the rerun times out too, the timeout stands and the zygote stays enabled.
- Costs: a timed-out mutant that could have been stalled takes up to two deadlines
  instead of one, and runs without the zygote never rerun timeouts. A genuine hang
  pays one.
- A lane stopped at its deadline is killed together with its whole process tree.

## Isolation change

Normally the controller's only children are the workers of running jobs. With a
zygote, one extra declared child, a live direct child of the controller, may
outlive jobs. It is admitted and reaped like any other child. Mutant workers are
forked from it, so each mutant gets its own process and the mutant environment is
set per fork, but they inherit the zygote's warm module state instead of loading
it fresh. Baseline workers remain stock.

## Diagnostics

The report's diagnostics show `zygote=on` or `zygote=off` (with a reason such
as `not Linux`, `--no-zygote` or `isolation fresh-thread`) in the persistent
execution line, and, when the
watchdog acted, `zygote watchdog: N timeout reruns` and, on a mismatch,
`zygote worker timed out where a normal worker did not; zygote disabled for the
rest of the run`. Fallbacks log `zygote workers unavailable` or `zygote workers
disabled` on stderr.

## Precollect (automatic with two or more workers)

Precollect goes one step further and turns on by itself whenever the zygote, test
selection and the shared controller are all active; `--no-zygote-precollect`
opts out. An explicit `--zygote-precollect` needs the zygote and test selection
(selection tells it which test file a mutant runs), and the CLI refuses to start
without them. A mutant worker is forked from a *template* zygote
that already fetched, and for one selected test file also evaluated, the work that
worker would repeat.
The mutant is still chosen when the instrumented expression is evaluated, and every
mutant still runs in its own forked process. The expression reads the global
`globalThis.__oximut_active__`, filled from `process.env.OXIMUT_ACTIVE_MUTANT` the
first time it is read (a read of `process.env` costs about 190 ns, of a global 3 ns,
and a loop pays it on every iteration); a worker forked from a template sets the
global with its environment, because the template's modules already ran.

A template is a process of its own and stays resident while its lanes run, so it is
only built for a set of test files that **at least 6 lanes of the batch share** (a
template that already exists is always used). The other lanes take the ordinary zygote
path and get the same outcomes. A lane forked from a template only skips fetching and
evaluating the imports of its test file: a few milliseconds for most of es-toolkit's
files, much more for a heavy file such as tslog's, while a template costs about 0.8 s of
CPU and a resident process for as long as it lives, and templates build one after another,
which left the lane slots idle. On es-toolkit-no-globalthis (1,323 mutants over 198 file
sets, a median of 4 lanes each) the same run with a template for every set and with none
measured, on CI at 2 and 4 workers, 258 s and 252 s of wall time against 200 s and 171 s,
504 s and 639 s of CPU against 349 s and 429 s, and a peak aggregate RSS of 4.0 and 4.6 GiB
against 2.8 and 3.0 GiB, with the same outcomes; lanes of sets with fewer than 16 lanes
ran no faster from a template. Without any template the perf-gate workloads regressed
instead (colord-scale +69% wall, tslog +22%), and dropping tslog's two smallest sets
(11 and 6 lanes) cost it 6% wall time and 7% CPU, which is why the minimum is 6 and not
the 16 at which es-toolkit's templates break even. `OXIMUT_PRECOLLECT_MIN_LANES=N` changes
the minimum (1 builds one for every file set); the parity corpus sets it to 1.

A template is built per selected set of test files, on first use, by a hidden
Vitest project, so fetches, resolves and RPC use Vitest's own pool code; its
worker stays up instead of being stopped, and mutant workers are forked from it.
Each child gets its own IPC channel and runs a second Vitest `start` and `run`.

- **One selected file:** the template evaluated the file's modules with no mutant
  active. The child runs with `isolate: false`, so only the test file and its
  setup files are evaluated again; every other module is inherited copy-on-write.
- **Several selected files:** each file must start from fresh modules, so the
  template only leaves fetched code and loaded externals behind; modules are
  evaluated in the child as usual.

Mutants evaluated while a module loads would never see their mutation in an
inherited module, so they keep the ordinary zygote path:

- the instrumenter classifies each mutant (`loadTime`): true unless the mutated
  expression is inside a function body that runs only when called. Immediately
  invoked functions, functions passed as arguments, class field initializers,
  static blocks and computed keys are load time; unknown is load time. The rule
  is syntactic and cannot see a top-level call into a function declared elsewhere;
- selection must be `files`, without the reason `outside-test-execution-files`. A mutant
  the baseline probes saw evaluated outside any test (module load, collection,
  including through calls from other modules) selects the full suite or carries that
  reason (which by itself excludes the precollect path, whatever the static `loadTime`
  classification said);
- test or setup files using `vi.mock`, `vi.hoisted`, fake timers, `vi.stubEnv`
  and similar load-time Vitest APIs keep the ordinary path.

Top-level code also runs once in the template, so whatever it leaves behind is
shared by every concurrent fork: a directory from `mkdtemp`, an open server or
socket, a child process, a timer, a request in flight. A quiescence guard
(`zygote/quiescence.cjs`) watches the template's collect only and makes the
template **ineligible** when collect

- left active handles or requests beyond those it started with
  (`process.getActiveResourcesInfo()` before and after),
- left a timer pending (including unref'd ones; timeouts that fired and cleared
  intervals do not count),
- wrote, created or removed files or directories (`fs` and `fs.promises` write,
  append, `mkdir`, `mkdtemp`, `rename`, `copyFile`, `cp`, `rm`, `unlink`, links,
  `createWriteStream`, `open` for writing), or
- started a child process (`spawn`, `exec`, `execFile`, `fork` and their sync forms).

An ineligible template is dropped and its mutants take the ordinary zygote path,
which is still correct, only slower. The run reports it as
`zygote precollect: N templates ineligible (active handles: ..., fs writes: ...)`
and the timeline trace has a `template_ineligible` event with the details.
`OXIMUT_ZYGOTE_PRECOLLECT_GUARD=off` disables the guard, for measuring its cost.

Known deviations: a test file's top-level code runs once in the template and
again in the child. A template (one per selected file set) is a live process, tens
of MiB, so a rolling batch retires each one as soon as the last lane that needs it
has finished and its exit has been reaped; on Linux the two most recent stay for a following
batch that selects the same files, on macOS none do. The diagnostics report how many mutants were
eligible.

## Gated templates (load-time mutants)

A mutant evaluated while a module loads cannot use a precollected template: the template
evaluated the mutated module already, with no mutant active. Each such mutant used to fork from
the plain zygote and import the first test file's whole module graph again. For es-toolkit's
`src/string/deburr.ts` (162 mutants whose selection names 15 files, all with the reason
`outside-test-execution-files`) that was about 178 ms of collecting `template.spec.ts` per mutant,
84% of the 415 modules of its graph evaluated before `deburr.ts` is.

A *gated* template is a template for these mutants. It runs the first selected test file's collect
as an ordinary Vitest run with no mutant active, and stops it at the first evaluation of the
mutated module: a wrapper of the module evaluator (`lane-runner.mjs`) throws just before the
module's code runs, and the collect ends by itself, with that file failing to import, in a process
nobody reads results from. A worker forked from it runs the whole lane normally (a second Vitest
`start` and `run`, its own mutant, its own environment). Only one thing differs from a fresh worker:
when Vitest has reset the modules for the first file, the lane runner puts back the modules the
template had *completed* before the gate, exactly as they were (promise, exports, importers). The
mutated module, the chain of importers that led to it (the test file included) and every module
after it were not evaluated, so the worker imports them afresh, in the order a fresh worker would,
with the mutant active. Later files of the lane start from fresh modules as always: Vitest resets
them per file, and the lane runner restores the prefix once, for the first file only.

Why this is the same as a fresh run: the mutant's switches are in the mutated module and nowhere
else, so no module evaluated before it has read the mutant; evaluation is deterministic post-order,
so the prefix is what a fresh run would have evaluated before reaching the module, in the same
order; and the modules left unevaluated are exactly the ones whose evaluation had begun but not
finished, which run again from their import statements. The cases where that does not hold make the
template **ineligible** at the gate, and its mutants take the ordinary zygote path:

- the gate was never reached (the first file does not import the module while it collects);
- a module other than the importers of the mutated module was still loading (parallel or dynamic
  imports, a top-level await), or an RPC call was without its answer: what was evaluated so far
  would depend on timing;
- a completed module had imported one that was still evaluating (an import cycle through the
  chain): it would hold the half-built exports of a module that is evaluated again;
- everything the precollect guard above rejects, and one more thing, changes to `process.env`
  (a fork replaces the environment with its own, dropping what the collect set; `VITEST_*` and
  `SSR` are Vitest's own).

The template-unsafe rules above apply to every test and setup file of the lane. A gated template
collects the first file only, so the files after it are only fetched when the workers need them.
Like the other templates it shares what its modules left behind (state in memory is private to each
fork, but a directory, socket or timer is not, which the guard watches) and its modules ran in the
warm project's context, not the lane's: the same known deviations as above.

The key of a gated template is the mutated module and the file list, so lanes of one module with
one selection share one, and `group_by_helper` keeps them next to each other. A template is a
process of its own (about 0.8 s of CPU to build, as above), so it is built when the lanes of the
batch that share it save more than it costs: at least 6 lanes (`OXIMUT_PRECOLLECT_MIN_LANES`) and
`sum(gateMs) * 0.5 >= 1000 ms` (`OXIMUT_GATE_MIN_SAVING_MS`). `gateMs` is the largest time a selected
file takes besides its tests in the baseline (import, setup, collection), an upper bound of the
first file's collect, which Vitest's sequencer (it orders by earlier results) decides and Oximut
cannot know; half of it is assumed saved. The template cannot know before it is built how much
comes before the gate, so a module that is first in its graph (es-toolkit's `escape.ts` and
`template.ts`) still builds one that saves little; it costs one template.

## Memory

Where the peak goes is measured, not guessed: `benchmarks/memory_attribution.py` attributes a
run's peak Pss to the Rust CLI, the scheduler, the controller, the zygote, the templates and the
lanes (see [multi-project-benchmark.md](multi-project-benchmark.md)). Six things keep it down:

- the mutants of a switched file share one module and one source map instead of a copy each;
- a template is built when the slots come within three lanes per slot of the first lane that
  needs it, the slots take the lanes of a template together, and the template is retired once its
  last lane is done, so only the templates in use (and a short lookahead) are resident;
- the controller and the lane, template and zygote workers run with the V8 young generation capped
  at 8 MiB per semi-space (`--max-semi-space-size=8`). Node lets it grow to 31 MiB and keeps every
  page it touched; after a forced collection the controller's young generation was 62 MiB
  committed with nothing in it, out of 350 to 440 MiB resident. `OXIMUT_MAX_SEMI_SPACE_MIB`
  overrides the cap (0 leaves Node's default); a `--max-semi-space-size` of your own, on the
  process or in `NODE_OPTIONS`, is never overridden;
- the controller's old generation is kept near its live size (`--initial-old-space-size=16
  --heap-growing-percent=100`).
  V8 collects the old generation only after a floor and a growing factor tuned for throughput:
  on tslog and ufo the controller's old space reached 80 to 134 MiB with 27 to 45 MiB live before
  its first full collection, and the process kept that peak for seconds after it was freed,
  430 to 470 MiB Pss out of a 620 to 780 MiB peak. With the flags the controller peaks near
  300 MiB, at about 1% more CPU time (a growing percent of 40 saves a little more and costs 5% of
  wall time on `colord-scale`). `OXIMUT_INITIAL_OLD_SPACE_MIB` and `OXIMUT_HEAP_GROWING_PERCENT` override the values
  (0 leaves V8's own); a flag of the same name in `NODE_OPTIONS` is never overridden. Only the controller takes them: lanes are short-lived and their garbage
  collection would be paid per mutant;
- with rolling lanes, the controller runs a last-resort collection (`--expose-gc`) after a lane's
  result, at most every 2 s and for at most 1% of the time (0.25% after 1000 lanes), which
  compacts its heap and returns the pages;
- the controller avoids Node's TypeScript stripper, a WebAssembly parser of 25 to 30 MiB, while
  every adapter copy written at install time matches its source and the running Node version
  (the gate on `prestrip.mjs`); otherwise Node strips that module itself. [macos-performance.md](macos-performance.md#the-controller)
  has the measurements for both.

## Rolling lanes (automatic with two or more workers)

With the shared controller, mutants can run as batches of `width` lanes: a
batch ends when its slowest lane has finished, and every batch is one round trip
between the Rust scheduler and the controller. Rolling lanes remove both costs
for fork-based lanes. They are on whenever the shared controller is, and
`--no-rolling-lanes` restores barrier batches; an explicit `--rolling-lanes`
errors without the shared controller. They work with or without the zygote:

- The scheduler sends **one large batch**: up to 32 lanes per slot, bounded by the
  8 MiB request size and by lanes that share the very same resident module set (one
  allocation, which is what lets the batch carry it once). The batch is priced as it
  travels: the resident set once, and each lane without it, its mutation reduced to
  a reference (empty `code`, null `map`) to the resident module of its file, which
  the slot and the adapter resolve (lane encoding `run-shared-lane-resident-v2`; an
  older controller still gets the expanded request). The controller keeps
  `width` lanes busy through it. Each slot owns a stock Vitest pool in the shared
  context, so as soon as a slot's worker has exited and its result is attributed,
  the next queued mutant starts there. Nothing waits for the slowest lane.
  A batch of at most `width` lanes, a memory-limited batch and thread isolation
  keep the barrier behaviour. A batch is memory-limited when admission cannot fit
  `width` lanes. On macOS, a batch stays rolling without that check while the
  controller admitted at that width is still alive: part of what admission prices
  per lane is the controller and its templates, which are already resident. A first
  admission that fits fewer lanes than the workers still sets a smaller width.
  A Vitest build whose pool factory cannot be found
  runs the lanes in barrier rounds.
- Every mutant still runs in its own forked process, results are attributed per
  lane, and a resident or image change still drains every slot first, because a
  batch only holds lanes of one resident set.
- **Deadlines stay per lane.** A lane's timer starts when its slot takes it (after
  any wait for its template), not when the batch arrives. The batch's own deadline,
  which the scheduler and the coordinator enforce, is one lane deadline plus its
  1 s reporting time, times the number of rounds `ceil(lanes / width)`: it is an
  upper bound on a healthy batch and cannot fire before the last lane could finish.
  A controller that hangs is therefore noticed after that bound, not after one lane
  deadline.
- Unhandled errors carry no project. One that arrives while lanes run taints the
  lanes running at that moment, as the whole batch was tainted before; a pool error
  explained by that lane's own deadline or crash taints nobody.
- With `--zygote-precollect`, every template the batch needs is started when the
  batch arrives, in the order its lanes need them, and builds one after another
  while the first lanes already run. A lane whose template is still building waits
  for it; its deadline has not started.
- The zygote watchdog treats a lane like any job: a lane that times out under the
  zygote while its worker was idle (or without evidence) is rerun once on its own
  with the zygote bypassed; one whose worker was running keeps its verdict.

The timeline trace keeps its per-lane events. In rolling mode the batch-oriented
metrics (pool_run, lane tail skew, result to reply) do not apply; the analyzer
reports a rolling summary with the lane job time and the slot refill gap, and the
lane workers alive over time. The scheduler's `batch_built` event records why each
batch stopped growing (`capacity`, `bytes`, `queue_empty` or `resident_mismatch`).

## Status

The zygote, precollect and rolling lanes are on by default, and their flags,
prerequisites and diagnostics may still change. CI
(`.github/workflows/zygote.yml`, not a required check) runs it on Ubuntu 22.04
and 24.04, proves outcome parity against a normal run, and proves the Alpine
fallback.
