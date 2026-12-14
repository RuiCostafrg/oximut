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
//     there when the runner was created, and no handle of a kind that can deliver events
//     (socket, server, child process, watcher, signal, extra async handle such as a
//     worker thread or message port) is new;
//   * no request to the Vitest main process is waiting for its reply (the worker's IPC
//     traffic is tracked at `process._send` and 'message'; a message that is not
//     recognised disables the stop), so a dynamic import or any other RPC is never cut;
//   * the process never used an API whose completion no libuv handle shows: asynchronous
//     WebAssembly, `Atomics.waitAsync`, `FinalizationRegistry`;
//   * the same state, with no poll event and no IPC message in between, was seen at
//     STABLE_PROBES probes PROBE_MS apart, the first only after the test had run
//     ARM_MS. This is a margin on top of the conditions, not a replacement.
//
// Because nothing can happen before the deadline, running the callback now and running it
// at the deadline differ only in the clock: everything after it (afterEach, onTestFailed,
// retries, later tests, `test.fails`) runs the same code in a world with no pending event.
// Anything not recognised means no stop: the test times out as it always did.
const { createRequire } = require('node:module');
const timers = require('node:timers');

// Taken now: fake timers replace the globals, and a test may too.
const realSetTimeout = timers.setTimeout;
// Opt-in diagnostic timeline (OXIMUT_TRACE_TIMELINE); see timeline.cjs.
const trace = process.env.OXIMUT_TRACE_TIMELINE ? require('./timeline.cjs') : undefined;
const realClearTimeout = timers.clearTimeout;

const ARM_MS = 500;
const PROBE_MS = 250;
const STABLE_PROBES = 3;
// A deadline closer than this ends by itself soon enough.
const MIN_REMAINING_MS = 1000;
// A libuv timer outside Node's JS timers must be due this long after the deadline.
const LATE_TIMER_MS = 1000;

const debug = process.env.OXIMUT_IDLE_STOP_DEBUG === '1';

// Handle kinds that deliver events from outside the loop while active. An active one that
// was not there when the runner was created is a wake-up source.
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

function count(rows, type, active) {
  let total = 0;
  for (const row of rows) if (row[0] === type && (!active || row[1])) total++;
  return total;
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

/** Remember that something happened that no libuv handle can show. */
function watchPlatformApis(state) {
  const mark = (what) => {
    state.platform ??= what;
  };
  const WebAssemblyApi = globalThis.WebAssembly;
  for (const name of ['compile', 'instantiate', 'compileStreaming', 'instantiateStreaming']) {
    const original = WebAssemblyApi?.[name];
    if (typeof original !== 'function') continue;
    WebAssemblyApi[name] = function oximutWebAssembly(...args) {
      mark(`WebAssembly.${name}`);
      return Reflect.apply(original, this, args);
    };
  }
  const waitAsync = globalThis.Atomics?.waitAsync;
  if (typeof waitAsync === 'function') {
    Atomics.waitAsync = function oximutWaitAsync(...args) {
      mark('Atomics.waitAsync');
      return Reflect.apply(waitAsync, this, args);
    };
  }
  const Registry = globalThis.FinalizationRegistry;
  if (typeof Registry === 'function') {
    globalThis.FinalizationRegistry = new Proxy(Registry, {
      construct(target, args, newTarget) {
        // Node's own (undici's, for streams nobody holds any more) cannot be what a test
        // waits for; any other registry might be.
        const caller = new Error().stack?.split('\n')[2] ?? '';
        if (!caller.includes('node:internal/')) mark('FinalizationRegistry');
        return Reflect.construct(target, args, newTarget);
      },
    });
  }
}

let prepared;

/**
 * Load this file's inputs once per process: Node's timer lists and the addon. The zygote
 * calls it before it forks, so a lane worker, whose every millisecond is a mutant's cost,
 * finds both ready.
 */
function prepare() {
  if (!prepared) {
    const internals = loadInternals();
    prepared = { internals, addon: internals ? loadAddon() : undefined };
  }
  return prepared;
}

/**
 * Install the idle stop on a lane runner, or return undefined when this process cannot
 * support it (no `--expose-internals`, no addon, no IPC channel, switched off).
 */
function create(runner) {
  if (process.env.OXIMUT_IDLE_STOP === 'off') return undefined;
  const { internals, addon } = prepare();
  if (!internals || !addon) return undefined;
  const rpc = trackRpc();
  if (!rpc) return undefined;
  const state = { platform: undefined };
  watchPlatformApis(state);
  const baseline = addon.loopCensus().handles;

  let test;
  let timer;
  let stable = 0;
  let last;
  let stopped = 0;

  /** Why the worker is not provably idle, or undefined together with its signature. */
  function inspect() {
    if (test?.mode !== 'run' || test.result?.state !== 'run') return ['no running test'];
    if (test.concurrent) return ['concurrent test'];
    if (state.platform) return [`${state.platform} used`];
    if (!rpc.understood) return ['unrecognised IPC message'];
    if (rpc.pending.size) return ['request to the main process pending'];
    const deadline = runner._deadline;
    const own = deadline?.timer;
    if (!own || own.constructor !== internals.Timeout) return ['no Vitest deadline timer'];
    if (own._destroyed || own.hasRef() || typeof own._onTimeout !== 'function')
      return ["deadline timer not a pending unref'd timer"];
    if (!(deadline.operations instanceof Set) || deadline.operations.size)
      return ['deadline tracks an operation'];
    if (typeof deadline.remaining !== 'function' || deadline.remaining() < MIN_REMAINING_MS)
      return ['deadline too close'];
    const js = pendingJs(internals);
    if (js.timers.length !== 1 || js.timers[0] !== own) return [`${js.timers.length} live timers`];
    if (js.immediates) return ['immediate queued'];
    const census = addon.loopCensus();
    if (census.activeReqs !== 0) return ['request in flight'];
    // A libuv timer that is not Node's own JS timer belongs to the V8 platform (delayed
    // tasks such as the memory reducer) or an addon. Nothing it does can happen before the
    // deadline when it is due well after it; the APIs that use it to run script
    // (`Atomics.waitAsync`, asynchronous WebAssembly, `FinalizationRegistry`) were ruled out.
    const slack = deadline.remaining() + LATE_TIMER_MS;
    if (census.backendTimeout !== -1 && census.backendTimeout < slack)
      return [`poll would wake in ${census.backendTimeout} ms`];
    const ipcFd = process.channel?.fd;
    if (typeof ipcFd !== 'number') return ['no IPC channel'];
    const rows = census.handles;
    // Node's own async handles (platform tasks, inspector) are all there when the runner is
    // created, before any test code; a worker thread, message port or thread-safe function
    // adds one. (A fork() child may have closed some of its parent's.)
    if (count(rows, 'async') > count(baseline, 'async')) return ['new async handle'];
    for (const row of rows) {
      const [type, active, , closing, fd, wakeup] = row;
      if (closing) return ['handle closing'];
      if (type === 'async') {
        if (wakeup) return ['async wake-up pending'];
      } else if (LOOP_INTERNAL.has(type)) {
        // checked through the poll timeout above
      } else if (STREAMS.has(type)) {
        if (active && !(type === 'pipe' && fd === ipcFd)) return [`active ${type} handle`];
      } else if (WATCHED.has(type)) {
        if (active && count(rows, type, true) > count(baseline, type, true))
          return [`new active ${type} handle`];
      } else {
        return [`unknown handle type ${type}`];
      }
    }
    return [undefined, `${census.events}|${rpc.traffic}`];
  }

  function tick() {
    timer = undefined;
    if (!test) return;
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

  function fire() {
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
    test = undefined;
    // The callback Vitest gave its timer: it fails the test with "Test timed out in Nms".
    callback.call(own);
  }

  return {
    /** A test attempt starts: probe once it has run for a while. */
    begin(task) {
      this.end();
      test = task;
      stable = 0;
      last = undefined;
      timer = realSetTimeout(tick, ARM_MS);
      timer.unref();
    },
    end() {
      test = undefined;
      if (timer) realClearTimeout(timer);
      timer = undefined;
    },
    get stopped() {
      return stopped;
    },
  };
}

module.exports = { create, prepare, ARM_MS, PROBE_MS, STABLE_PROBES };
