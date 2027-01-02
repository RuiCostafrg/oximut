'use strict';
// Idle stop: a lane worker whose current test can provably never finish before its
// own timeout ends that test now, with the failure Vitest would have produced when the
// timeout fired (docs/deadlines.md, "Idle stop").
//
// A mutant that stops a promise from ever resolving leaves the worker blocked in the
// event loop's poll with nothing to wake it, until Vitest's test timer (unref'd, so it
// does not count as a ref'd resource) fires after `testTimeout`, 5 s by default. Nothing
// that happens in those seconds can change the result, so the seconds are skipped: the
// timer's own callback is run early.
//
// The claim "nothing else can happen before the deadline" is made from the process's own
// bookkeeping, not from a quiet period. All of these must hold at a probe, which runs in
// a timer callback of this module (so no JavaScript is queued behind it):
//
//   * the runner's current deadline is one Vitest timer, unref'd, with no tracked
//     operation pending, and the test is not concurrent;
//   * that timer is the only live timer of the process, ref'd or not, and no immediate
//     is queued (Node's own timer lists, read through `--expose-internals`);
//   * libuv has no request in flight, no timer, no pending or closing handle, no
//     delivered-but-unhandled async wake-up, and its poll would block forever
//     (`uv_backend_timeout() == -1`); every active handle is the IPC channel or was
//     there before any program code ran, and no handle of a kind that can deliver events
//     (socket, server, child process, watcher, signal, extra async handle such as a
//     worker thread or message port) is new;
//   * no request to the Vitest main process is waiting for its reply (the worker's IPC
//     traffic is tracked at `process._send` and 'message'; a message that is not
//     recognised disables the stop), so a dynamic import or any other RPC is never cut;
//   * the process never used an API whose completion no libuv handle shows: asynchronous
//     WebAssembly, `Atomics.waitAsync`, a `FinalizationRegistry` of the program's own;
//   * the same state, with no poll event and no IPC message in between, was seen at
//     STABLE_PROBES probes PROBE_MS apart, the first only after the test had run
//     ARM_MS. This is a margin on top of the conditions, not a replacement.
//
// Two more waits are watched the same way. A `beforeAll` or `afterAll` hook has a Vitest
// timer of its own (`hookTimeout`, 10 s by default), often later than the lane's deadline.
// Loading a test or setup file (a top-level await that never settles) has none, so the
// process may then hold no live timer at all, and what would end the wait is the lane's
// deadline: the load is failed with LOAD_TIMED_OUT, which the controller reads as a timeout.
//
// Because nothing can happen before the deadline, running the callback now and running it
// at the deadline differ only in the clock: everything after it (afterEach, onTestFailed,
// retries, later tests, `test.fails`) runs the same code in a world with no pending event.
// Anything not recognised means no stop: the test times out as it always did.
const { createRequire } = require('node:module');
const timers = require('node:timers');

// Taken now: fake timers replace the globals, and a test may too.
const realSetTimeout = timers.setTimeout;
// Fake timers replace `process.hrtime`, like the timers: keep the real clock too.
const realHrtime = process.hrtime.bigint;
// Opt-in diagnostic timeline (OXIMUT_TRACE_TIMELINE); see timeline.cjs.
const trace = process.env.OXIMUT_TRACE_TIMELINE ? require('./timeline.cjs') : undefined;
const realClearTimeout = timers.clearTimeout;

// What the zygote's worker is started with, besides `--expose-internals`. V8 schedules a memory
// clean-up this long after a collection, as a libuv timer that holds the stop back while it is
// due before the deadline. 30 s is Node 26's default. Node 24's is 8 s, which falls inside the
// timeout of many hung tests. Too late for v8.setFlagsFromString: start-up may collect.
const DELAY_FLAG = '--gc-memory-reducer-start-delay-ms=30000';
const WORKER_FLAGS = ['--expose-internals', DELAY_FLAG];

const ARM_MS = 500;
const PROBE_MS = 250;
const STABLE_PROBES = 3;
// A deadline closer than this ends by itself soon enough.
const MIN_REMAINING_MS = 1000;
// A libuv timer outside Node's JS timers must be due this long after the deadline.
const LATE_TIMER_MS = 1000;

// How a stopped load fails. The controller (`TIMED_OUT` in shared-lanes.ts) knows its start.
const LOAD_TIMED_OUT = 'Module load timed out: nothing is left that could finish it';

const debug = process.env.OXIMUT_IDLE_STOP_DEBUG === '1';

// Handle kinds that deliver events from outside the loop while active. An active one that
// was not there before any program code ran is a wake-up source.
const WATCHED = new Set(['signal', 'process', 'fs_event', 'fs_poll', 'file', 'handle']);
// Handle kinds that only act while active (reading, listening, polling).
const STREAMS = new Set(['pipe', 'tcp', 'udp', 'tty', 'stream', 'poll']);
// Kinds the loop itself keeps; they cannot wake it from outside.
const LOOP_INTERNAL = new Set(['timer', 'check', 'prepare', 'idle']);

function loadInternals() {
  if (!process.execArgv.includes('--expose-internals')) return undefined;
  try {
    const internals = createRequire(__filename)('internal/timers');
    const { Timeout, timerListMap, immediateQueue } = internals;
    if (typeof Timeout !== 'function' || typeof timerListMap !== 'object') return undefined;
    if (typeof immediateQueue !== 'object') return undefined;
    return { Timeout, timerListMap, immediateQueue };
  } catch {
    return undefined;
  }
}

function loadAddon() {
  const addon = globalThis[Symbol.for('oximut.addon')];
  const path = process.env.OXIMUT_IDLE_STOP_ADDON;
  if (addon && typeof addon.loopCensus === 'function') return addon;
  if (!path) return undefined;
  try {
    const loaded = require(path);
    return typeof loaded.loopCensus === 'function' ? loaded : undefined;
  } catch {
    return undefined;
  }
}

/** Every live timer of the process, ref'd or not, and every queued immediate. */
function pendingJs(internals) {
  const timersLive = [];
  for (const key of Object.keys(internals.timerListMap)) {
    const list = internals.timerListMap[key];
    for (let timer = list._idleNext; timer && timer !== list; timer = timer._idleNext)
      if (!timer._destroyed) timersLive.push(timer);
  }
  let immediates = 0;
  for (let item = internals.immediateQueue.head; item; item = item._idleNext)
    if (!item._destroyed) immediates++;
  return { timers: timersLive, immediates };
}

/**
 * Tracks the worker's requests to the main process. Returns undefined when the process
 * has no IPC channel to track. Messages are birpc's: a query `{t: 'q', i}` waits for a
 * reply `{t: 's', i}`; a query without an `i` is an event. Vitest's own lifecycle messages
 * carry `__vitest_worker_response__`. Anything else is not understood: the stop is off.
 */
function trackRpc() {
  if (typeof process.send !== 'function' || typeof process._send !== 'function') return undefined;
  const state = { pending: new Set(), traffic: 0, understood: true };
  const note = (message) => {
    state.traffic++;
    if (message && typeof message === 'object') {
      if (message.t === 'q') {
        if (message.i !== undefined && message.i !== null) state.pending.add(message.i);
        return;
      }
      if (message.t === 's' || message.__vitest_worker_response__ === true) return;
    }
    state.understood = false;
  };
  // A fork() child sets its channel up again, which assigns `_send` anew: keep the hook.
  const hook = (send) =>
    function oximutSend(message, ...rest) {
      note(message);
      return Reflect.apply(send, this, [message, ...rest]);
    };
  let hooked = hook(process._send);
  Object.defineProperty(process, '_send', {
    configurable: true,
    enumerable: false,
    get: () => hooked,
    set: (value) => {
      hooked = hook(value);
    },
  });
  process.prependListener('message', (message) => {
    state.traffic++;
    if (message && typeof message === 'object' && message.t === 's')
      state.pending.delete(message.i);
  });
  return state;
}

/** Keep a wrapper looking like the function it stands in for. */
function disguise(wrapper, original) {
  Object.defineProperty(wrapper, 'name', { value: original.name, configurable: true });
  Object.defineProperty(wrapper, 'length', { value: original.length, configurable: true });
  return wrapper;
}

/**
 * Remember that something happened that no libuv handle can show: asynchronous
 * WebAssembly, `Atomics.waitAsync`, a `FinalizationRegistry` of the program's own. Only
 * what a program reaches through the globals is seen, so this runs before any of its code.
 * The functions are replaced by ones that note the call and forward it; the registry is
 * left alone and its `register` is the one replaced, so `FinalizationRegistry` itself,
 * `instanceof` and `.constructor` are untouched.
 */
function watchPlatformApis(platform) {
  const mark = (what) => {
    platform.used ??= what;
  };
  const WebAssemblyApi = globalThis.WebAssembly;
  for (const name of ['compile', 'instantiate', 'compileStreaming', 'instantiateStreaming']) {
    const original = WebAssemblyApi?.[name];
    if (typeof original !== 'function') continue;
    WebAssemblyApi[name] = disguise(function (...args) {
      mark(`WebAssembly.${name}`);
      return Reflect.apply(original, this, args);
    }, original);
  }
  const waitAsync = globalThis.Atomics?.waitAsync;
  if (typeof waitAsync === 'function') {
    Atomics.waitAsync = disguise(function (...args) {
      mark('Atomics.waitAsync');
      return Reflect.apply(waitAsync, this, args);
    }, waitAsync);
  }
  const register = globalThis.FinalizationRegistry?.prototype?.register;
  if (typeof register === 'function') {
    FinalizationRegistry.prototype.register = disguise(function (...args) {
      // Node's own registries (undici's, for streams nobody holds any more) and Vitest's mock
      // registry (its callback only forgets a mock's bookkeeping) cannot be what a test waits
      // for; the caller's file tells them apart.
      if (!platform.used && !calledFromInert()) mark('FinalizationRegistry');
      return Reflect.apply(register, this, args);
    }, register);
  }
}

const INERT_CALLER = /[\\/]node_modules[\\/](?:@vitest[\\/]spy|vitest[\\/]dist)[\\/]/;

/**
 * Whether the function that called our caller is Node's own code or Vitest's mock registry,
 * whose finalizer does nothing a test can observe. Cheap: no source maps.
 */
function calledFromInert() {
  const { prepareStackTrace, stackTraceLimit } = Error;
  try {
    Error.stackTraceLimit = 3;
    Error.prepareStackTrace = (_, sites) => sites;
    const holder = {};
    Error.captureStackTrace(holder, calledFromInert);
    // [0] is the replaced `register`, [1] its caller.
    const site = holder.stack?.[1];
    const file = String(site?.getFileName?.() ?? '');
    return file.startsWith('node:internal/') || INERT_CALLER.test(file);
  } catch {
    return false;
  } finally {
    Error.prepareStackTrace = prepareStackTrace;
    Error.stackTraceLimit = stackTraceLimit;
  }
}

const handleKey = (row) => `${row[0]}|${row[6]}|${row[4]}|${row[7]}`;

let prepared;

/**
 * Everything that must be true of the process before any of the program's code runs, once
 * per process: Node's timer lists, the addon, the handles that exist (by identity, not
 * count), the platform API watch. The zygote calls it before it forks, so a lane worker,
 * whose every millisecond is a mutant's cost, finds it done and no test code is ahead of it.
 * The flags it needed (WORKER_FLAGS) are then hidden: removed from `process.execArgv` (so
 * a `fork` or `Worker` of the program does not inherit them) and `require('internal/...')`
 * is refused again.
 */
function prepare() {
  if (prepared) return prepared;
  const internals = loadInternals();
  const addon = internals ? loadAddon() : undefined;
  prepared = { internals, addon, platform: { used: undefined }, baseline: new Set() };
  if (!internals || !addon) return prepared;
  prepared.rpc = trackRpc();
  watchPlatformApis(prepared.platform);
  for (const row of addon.loopCensus().handles) prepared.baseline.add(handleKey(row));
  for (const flag of WORKER_FLAGS) {
    const index = process.execArgv.indexOf(flag);
    if (index !== -1) process.execArgv.splice(index, 1);
  }
  const Module = require('node:module');
  const load = Module._load;
  Module._load = function (request, ...rest) {
    if (typeof request === 'string' && request.startsWith('internal/')) {
      const error = new Error(`Cannot find module '${request}'`);
      error.code = 'MODULE_NOT_FOUND';
      throw error;
    }
    return Reflect.apply(load, this, [request, ...rest]);
  };
  globalThis[Symbol.for('oximut.idleStop')] = module.exports;
  return prepared;
}

/**
 * Install the idle stop on a lane runner, or return undefined when this process cannot
 * support it (no `--expose-internals`, no addon, no IPC channel, switched off).
 */
function create(runner, onStop) {
  if (process.env.OXIMUT_IDLE_STOP === 'off') return undefined;
  const { internals, addon, platform, baseline, rpc } = prepare();
  if (!internals || !addon || !rpc) return undefined;
  // A custom environment is program code that runs before the runner exists.
  if (globalThis.__vitest_worker__?.ctx?.environment?.name !== 'node') return undefined;
  // The channel was hooked in the zygote; what it has seen so far is the zygote's own talk.
  rpc.pending.clear();
  rpc.traffic = 0;
  rpc.understood = true;

  let test;
  // The suites being run, outermost first, and the file loads not settled yet.
  const suites = [];
  const loads = new Set();
  let timer;
  let stable = 0;
  let last;
  let began = 0n;
  let stopped = 0;

  const inHook = ({ result }) =>
    result?.hooks?.beforeAll === 'run' || result?.hooks?.afterAll === 'run';

  /**
   * Why Vitest's deadline timer is not the one thing the process waits for, or undefined
   * together with the timer and the time until it fires.
   */
  function inspectDeadline() {
    const task = test ?? suites.findLast(inHook);
    if (!task) return ['no running test or hook'];
    if (test && (test.mode !== 'run' || test.result?.state !== 'run')) return ['no running test'];
    if (task.concurrent) return ['concurrent test'];
    const deadline = runner._deadline;
    const own = deadline?.timer;
    if (!own || own.constructor !== internals.Timeout) return ['no Vitest deadline timer'];
    if (own._destroyed || own.hasRef() || typeof own._onTimeout !== 'function')
      return ["deadline timer not a pending unref'd timer"];
    if (!(deadline.operations instanceof Set) || deadline.operations.size)
      return ['deadline tracks an operation'];
    if (typeof deadline.remaining !== 'function' || deadline.remaining() < MIN_REMAINING_MS)
      return ['deadline too close'];
    return [undefined, own, deadline.remaining()];
  }

  /** The same for a file load, which only the lane's own deadline ends. */
  function inspectLoad() {
    if (test || runner._deadline) return ['load during a test or hook'];
    // Read here, not when the runner is built: a template builds it before the fork.
    const deadline = Number(process.env.OXIMUT_LANE_DEADLINE_MS);
    return deadline > 0 ? [undefined, undefined, deadline] : ['no lane deadline'];
  }

  /** Why the worker is not provably idle, or undefined together with its signature. */
  function inspect() {
    const [waiting, own, remaining] = loads.size ? inspectLoad() : inspectDeadline();
    if (waiting) return [waiting];
    if (platform.used) return [`${platform.used} used`];
    if (!rpc.understood) return ['unrecognised IPC message'];
    if (rpc.pending.size) return ['request to the main process pending'];
    const js = pendingJs(internals);
    if (js.timers.length !== (own ? 1 : 0) || js.timers[0] !== own)
      return [`${js.timers.length} live timers`];
    if (js.immediates) return ['immediate queued'];
    const census = addon.loopCensus();
    if (census.activeReqs !== 0) return ['request in flight'];
    // A libuv timer that is not Node's own JS timer belongs to the V8 platform (delayed
    // tasks such as the memory reducer) or an addon. Nothing it does can happen before the
    // deadline when it is due well after it; the APIs that use it to run script
    // (`Atomics.waitAsync`, asynchronous WebAssembly, `FinalizationRegistry`) were ruled out.
    const slack = remaining + LATE_TIMER_MS;
    if (census.backendTimeout !== -1 && census.backendTimeout < slack)
      return [`poll would wake in ${census.backendTimeout} ms`];
    const ipcFd = process.channel?.fd;
    if (typeof ipcFd !== 'number') return ['no IPC channel'];
    // Every handle is one the process started with, or cannot deliver an event: a worker
    // thread, message port or thread-safe function is a new async handle, a server, socket,
    // child process, watcher or signal handler a new active one. Identity, not count: the
    // key is the handle's address with its kind, descriptor and callback or signal number.
    for (const row of census.handles) {
      const [type, active, , closing, fd, wakeup] = row;
      if (closing) return ['handle closing'];
      const known = baseline.has(handleKey(row));
      if (type === 'async') {
        if (wakeup) return ['async wake-up pending'];
        if (!known) return ['new async handle'];
      } else if (LOOP_INTERNAL.has(type)) {
        // checked through the poll timeout above
      } else if (STREAMS.has(type)) {
        if (active && !known && !(type === 'pipe' && fd === ipcFd))
          return [`active ${type} handle`];
      } else if (WATCHED.has(type)) {
        if (active && !known) return [`new active ${type} handle`];
      } else {
        return [`unknown handle type ${type}`];
      }
    }
    return [undefined, `${census.events}|${rpc.traffic}`];
  }

  function tick() {
    timer = undefined;
    if (!test && !suites.length && !loads.size) return;
    // The timer is armed once and left running between tests, so that a test that ends in
    // a few milliseconds costs no timer operation; a test that began recently waits its turn.
    const waited = Number(realHrtime() - began) / 1e6;
    if (waited < ARM_MS) {
      timer = realSetTimeout(tick, Math.ceil(ARM_MS - waited));
      timer.unref();
      return;
    }
    const [why, signature] = inspect();
    if (why !== undefined) {
      if (debug) process.stderr.write(`oximut idle stop: not idle (${why})\n`);
      stable = 0;
      last = undefined;
    } else if (signature === last) {
      stable++;
    } else {
      stable = 1;
      last = signature;
    }
    if (stable >= STABLE_PROBES) return fire();
    timer = realSetTimeout(tick, PROBE_MS);
    timer.unref();
  }

  /** Start the wait afresh: something began or ended just now. */
  function watch() {
    stable = 0;
    last = undefined;
    began = realHrtime();
    if (!timer) {
      timer = realSetTimeout(tick, ARM_MS);
      timer.unref();
    }
  }

  function fireLoad() {
    stopped++;
    trace?.emit('worker', 'idle_stop', { mutant: process.env.OXIMUT_ACTIVE_MUTANT, load: true });
    if (debug) process.stderr.write('oximut idle stop: failing the file load now\n');
    onStop?.();
    const waiting = [...loads];
    loads.clear();
    for (const reject of waiting) reject(new Error(LOAD_TIMED_OUT));
  }

  function fire() {
    if (loads.size) return fireLoad();
    const deadline = runner._deadline;
    const own = deadline.timer;
    const callback = own._onTimeout;
    realClearTimeout(own);
    stopped++;
    trace?.emit('worker', 'idle_stop', {
      mutant: process.env.OXIMUT_ACTIVE_MUTANT,
      remainingMs: Math.round(deadline.remaining()),
    });
    if (debug) process.stderr.write('oximut idle stop: running the test timeout now\n');
    if (!test) {
      onStop?.();
      // The suite's `afterAll` still runs, and may hang as well.
      watch();
    }
    test = undefined;
    // The callback Vitest gave its timer: it fails the test with "Test timed out in Nms".
    callback.call(own);
  }

  return {
    /** A test attempt starts: probe once it has run for a while. */
    begin(task) {
      test = task;
      watch();
    },
    end() {
      test = undefined;
      if (suites.length) watch();
    },
    /** A suite (or a file) starts: its `beforeAll` and `afterAll` hooks are watched. */
    beginSuite(suite) {
      if (suite.mode === 'skip' || suite.mode === 'todo' || suite.result?.state === 'fail') return;
      suites.push(suite);
      watch();
    },
    endSuite(suite) {
      const index = suites.lastIndexOf(suite);
      if (index !== -1) suites.splice(index, 1);
      if (suites.length) watch();
    },
    /** A test or setup file is imported: the same promise, rejected once it cannot settle. */
    load(importing) {
      return new Promise((resolve, reject) => {
        loads.add(reject);
        watch();
        importing.then(
          (value) => {
            loads.delete(reject);
            resolve(value);
          },
          (error) => {
            loads.delete(reject);
            reject(error);
          },
        );
      });
    },
    get stopped() {
      return stopped;
    },
  };
}

module.exports = { create, prepare, WORKER_FLAGS, ARM_MS, PROBE_MS, STABLE_PROBES };
