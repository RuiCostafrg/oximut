'use strict';
// Opt-in zygote workers (OXIMUT_ZYGOTE=1, Linux only). Serve Vitest's fork
// workers for mutants from one warm zygote per launch shape instead of booting
// a fresh `node` per worker. Every worker is still its own OS process (fork()
// of the zygote) with its own IPC socket, its own environment and Vitest's
// unmodified worker code. worker.cjs is the zygote side.
//
// install() scopes a patch of child_process.fork to Vitest's fork entry with
// OXIMUT_ACTIVE_MUTANT in its env, so baseline and coverage workers stay stock.
// A mutant must never fail because of the zygote: if it is unavailable, dies or
// stalls, children not yet attached are served by a real fork and the zygote
// is disabled for the rest of this controller's life.
const assert = require('node:assert/strict');
const childProcess = require('node:child_process');
const { EventEmitter } = require('node:events');
const fs = require('node:fs');
const { syncBuiltinESMExports } = require('node:module');
const path = require('node:path');
const v8 = require('node:v8');

// Opt-in diagnostic timeline (OXIMUT_TRACE_TIMELINE); see ../timeline.cjs.
const trace = process.env.OXIMUT_TRACE_TIMELINE ? require('../timeline.cjs') : undefined;

const FORKS_ENTRY = '/vitest/dist/workers/forks.js';
const preload = path.join(__dirname, 'worker.cjs');
const defaultAddon = path.resolve(__dirname, '../native/build/zygote-fork.node');
const zygotes = new Map();
// Experimental precollect: one pre-warmed zygote per selected set of test files (see TemplateHandle).
const templates = new Map();
const counters = {
  zygotes: 0,
  forks: 0,
  exits: 0,
  zygoteFailures: 0,
  fallbacks: 0,
  // Workers killed at their result instead of taking Vitest's stop handshake.
  fastExits: 0,
};
// Experimental precollect, reported only when it was used.
const precollect = { templates: 0, templated: 0, ineligible: 0 };
// Templates whose collect was not quiescent (see quiescence.cjs), not yet reported.
let ineligible = [];
// Set by install(): { addon, original, disabled }.
let state;
// Mutant ids whose workers must be real forks while their job runs (the CLI's
// zygote watchdog). Nothing else changes: the zygote and its other children stay.
let bypassed = new Set();

// OXIMUT_ZYGOTE_PRECOLLECT_GUARD=off keeps every template, whatever its collect left
// behind. For measuring what the guard costs; never needed for correctness.
function guardEnabled() {
  return process.env.OXIMUT_ZYGOTE_PRECOLLECT_GUARD !== 'off';
}

function readyTimeoutMs() {
  // The override exists for tests; the default is the contract.
  const value = Number(process.env.OXIMUT_ZYGOTE_READY_TIMEOUT_MS);
  return Number.isInteger(value) && value > 0 ? value : 10_000;
}

function log(message) {
  process.stderr.write(`oximut: ${message}\n`);
}

// Node's `advanced` IPC framing: a 4-byte big-endian length, then a V8
// serialization whose host objects carry a tag (0: ArrayBufferView, 1: other).
class Serializer extends v8.DefaultSerializer {
  _writeHostObject(object) {
    if (ArrayBuffer.isView(object)) {
      this.writeUint32(0);
      return super._writeHostObject(object);
    }
    this.writeUint32(1);
    this.writeValue({ ...object });
  }
}
class Deserializer extends v8.DefaultDeserializer {
  _readHostObject() {
    const tag = this.readUint32();
    if (tag === 0) return super._readHostObject();
    assert.equal(tag, 1, 'unknown IPC host object tag');
    return this.readValue();
  }
}
function encode(message) {
  const serializer = new Serializer();
  serializer.writeRawBytes(Buffer.alloc(4));
  serializer.writeHeader();
  serializer.writeValue(message);
  const buffer = serializer.releaseBuffer();
  buffer.writeUInt32BE(buffer.length - 4, 0);
  return buffer;
}
function* decode(pending, chunk) {
  pending.buffer = pending.buffer.length ? Buffer.concat([pending.buffer, chunk]) : chunk;
  while (pending.buffer.length >= 4) {
    const size = pending.buffer.readUInt32BE(0) + 4;
    if (pending.buffer.length < size) return;
    const deserializer = new Deserializer(pending.buffer.subarray(4, size));
    pending.buffer = pending.buffer.subarray(size);
    deserializer.readHeader();
    yield deserializer.readValue();
  }
}

/**
 * The slice of ChildProcess that Vitest's ForksPoolWorker uses. It starts as a
 * zygote child (a forked process reached over a socket the zygote passed us)
 * and may instead adopt a real ChildProcess if the zygote fails first.
 */
class ZygoteChild extends EventEmitter {
  // Lets the lane pool tell a zygote child from a real process (shared-lanes.ts).
  oximutZygote = true;
  pid = undefined;
  exitCode = null;
  signalCode = null;
  stdout = null;
  stderr = null;
  connected = true;
  attachTimer = undefined;
  mutant = undefined;
  templated = false;
  #launch;
  #socket;
  #real;
  #queue = [];
  #pendingSignal;
  #pendingDisconnect = false;
  #status;
  #ended = false;
  #keepModules;
  // Runs and collects sent to the worker and not yet answered, and whether any file
  // finished: what decides that a worker has nothing left that could change a result.
  #unanswered = 0;
  #answered = false;
  #killed = false;

  // keepModules: the worker inherits one test file's evaluated modules.
  constructor(launch, keepModules = false) {
    super();
    this.#launch = launch;
    this.#keepModules = keepModules;
  }

  get attached() {
    return this.#socket !== undefined;
  }

  attach(pid, socket) {
    this.pid = pid;
    this.#socket = socket;
    const pending = { buffer: Buffer.alloc(0) };
    socket.on('data', (chunk) => {
      for (const message of decode(pending, chunk)) {
        if (message?.__vitest_worker_response__ && message.type === 'testfileFinished') {
          this.#unanswered--;
          this.#answered = true;
        }
        this.emit('message', message);
      }
    });
    // Like Node's channel, a failed read is a disconnect, not an error.
    socket.on('error', (error) => {
      if (error.syscall !== 'read') this.emit('error', error);
    });
    socket.on('close', () => {
      this.#ended = true;
      this.connected = false;
      this.emit('disconnect');
      this.#maybeExit();
    });
    for (const message of this.#queue) socket.write(encode(message));
    this.#queue = [];
    if (this.#pendingDisconnect) socket.end();
    if (this.#pendingSignal) this.kill(this.#pendingSignal);
  }

  // The zygote failed before this child attached: serve it with a real fork.
  fallBack() {
    const { entry, args, options } = this.#launch;
    let real;
    try {
      real = Reflect.apply(state.original, childProcess, [entry, args, options]);
    } catch (error) {
      this.connected = false;
      process.nextTick(() => {
        this.emit('error', error);
        this.exited(1, null);
      });
      return;
    }
    this.#real = real;
    this.pid = real.pid;
    // The zygote's children inherit its stdio, which the pool already pipes.
    real.stdout?.pipe(process.stdout, { end: false });
    real.stderr?.pipe(process.stderr, { end: false });
    real.on('message', (...rest) => this.emit('message', ...rest));
    real.on('error', (error) => this.emit('error', error));
    real.on('disconnect', () => {
      this.connected = false;
      this.emit('disconnect');
    });
    real.on('exit', (code, signal) => {
      this.exitCode = code;
      this.signalCode = signal;
      this.emit('exit', code, signal);
    });
    real.on('close', (code, signal) => this.emit('close', code, signal));
    for (const message of this.#queue) real.send(message);
    this.#queue = [];
    if (this.#pendingDisconnect) real.disconnect();
    if (this.#pendingSignal) real.kill(this.#pendingSignal);
  }

  // The zygote died after this child attached. Its exit status is lost with
  // the zygote that reaped it, so end the child and report a killed worker.
  abandon() {
    if (this.#real || this.#status) return;
    try {
      process.kill(this.pid, 'SIGKILL');
    } catch {}
    this.exited(null, 'SIGKILL');
    this.#socket?.destroy();
  }

  // Node reports exit after the IPC messages a child wrote before exiting.
  exited(code, signal) {
    this.#status = { code, signal };
    this.#maybeExit();
  }

  #maybeExit() {
    if (!this.#status || (!this.#ended && this.#socket)) return;
    if (this.exitCode !== null || this.signalCode !== null) return;
    counters.exits++;
    this.exitCode = this.#status.code;
    this.signalCode = this.#status.signal;
    this.emit('exit', this.exitCode, this.signalCode);
    this.emit('close', this.exitCode, this.signalCode);
  }

  send(message, ...rest) {
    if (message?.__vitest_worker_request__) {
      if (message.type === 'run' || message.type === 'collect') this.#unanswered++;
      else if (message.type === 'stop' && this.#killAtResult()) {
        const callback = rest.find((value) => typeof value === 'function');
        if (callback) process.nextTick(callback, null);
        return true;
      }
    }
    // A child of a single-file template already holds that file's modules,
    // evaluated once by the template: tell the worker not to reset them before
    // the file (isolate false evaluates only the invalidated test file again).
    // A template of several files only leaves fetched code behind, and every
    // file still starts from fresh modules.
    if (this.#keepModules && message?.type === 'start' && message.context?.config)
      message = {
        ...message,
        context: { ...message.context, config: { ...message.context.config, isolate: false } },
      };
    if (this.#real) return this.#real.send(message, ...rest);
    const callback = rest.find((value) => typeof value === 'function');
    if (!this.connected) {
      const error = Object.assign(new Error('Channel closed'), { code: 'ERR_IPC_CHANNEL_CLOSED' });
      if (callback) process.nextTick(callback, error);
      else process.nextTick(() => this.emit('error', error));
      return false;
    }
    if (this.#socket) return this.#socket.write(encode(message), callback);
    this.#queue.push(message);
    if (callback) process.nextTick(callback, null);
    return true;
  }

  // Vitest stops a worker once its file is reported: it asks for the teardown, waits for
  // the answer, signals, and waits for the exit. Every run and collect the worker was sent
  // is answered, so none of that can change a result: kill the worker at once and answer
  // the stop ourselves. The zygote still reaps it and the owner still sees its exit. Forks
  // that fell back to a real process, unattached children and any run still unanswered keep
  // the stock stop.
  // The worker's compile-cache flush (compile-cache.cjs) runs on that stop, so it no longer
  // runs here, as it never did for shared lane workers killed at their result; a forked
  // worker only has what it compiled after the fork to write (see docs/lane-latency-2026-12-06.md).
  #killAtResult() {
    if (process.env.OXIMUT_ZYGOTE_FAST_EXIT === 'off') return false;
    if (this.#real || !this.attached || !this.#answered || this.#unanswered !== 0) return false;
    if (this.#status || !this.kill('SIGKILL')) return false;
    this.#killed = true;
    counters.fastExits++;
    process.nextTick(() =>
      this.emit('message', { type: 'stopped', __vitest_worker_response__: true }),
    );
    return true;
  }

  kill(signal = 'SIGTERM') {
    if (this.#real) return this.#real.kill(signal);
    if (this.#killed) return false;
    if (this.exitCode !== null || this.signalCode !== null || this.#status) return false;
    if (this.pid === undefined) {
      this.#pendingSignal = signal;
      return true;
    }
    try {
      process.kill(this.pid, signal);
      return true;
    } catch {
      return false;
    }
  }

  disconnect() {
    if (this.#real) this.#real.disconnect();
    else if (this.#socket) this.#socket.end();
    else this.#pendingDisconnect = true;
  }

  ref() {
    this.#real?.ref();
  }

  unref() {
    this.#real?.unref();
  }
}

/**
 * ChildProcess stand-in over a template zygote's own channel, so a Vitest pool
 * worker can drive it (start, collect) like any forked worker. Vitest's messages
 * pass untouched in both directions; the zygote protocol's are tagged. Stopping
 * the pool worker must not stop the zygote: the owner releases it by dropping
 * the template.
 */
class TemplateHandle extends EventEmitter {
  // Lets the pool worker driving it tell it from a real process.
  oximutTemplate = true;
  exitCode = null;
  signalCode = null;
  stdout = null;
  stderr = null;
  connected = true;
  #zygote;

  constructor(zygote) {
    super();
    this.#zygote = zygote;
    this.pid = zygote.process.pid;
  }

  send(message, ...rest) {
    const callback = rest.find((value) => typeof value === 'function');
    const zygote = this.#zygote;
    if (zygote.failed) {
      const error = Object.assign(new Error('Channel closed'), { code: 'ERR_IPC_CHANNEL_CLOSED' });
      if (callback) process.nextTick(callback, error);
      return false;
    }
    if (!zygote.ready) {
      zygote.held.push(message);
      if (callback) process.nextTick(callback, null);
      return true;
    }
    return zygote.process.send(message, callback);
  }

  kill() {
    dropTemplate(this.#zygote.template);
    return true;
  }

  disconnect() {}
  ref() {}
  unref() {}
}

/**
 * Kill a template's zygote and settle what it owed. Resolves once the zygote process has
 * exited (at once if it already had), so a caller can tell the CLI no helper is dying.
 */
function dropTemplate(name) {
  const zygote = templates.get(name);
  if (!zygote) return Promise.resolve();
  const gone = new Promise((resolve) => {
    if (zygote.process.exitCode !== null || zygote.process.signalCode !== null) resolve();
    else zygote.process.once('exit', () => resolve());
  });
  templates.delete(name);
  zygote.failed = true;
  clearTimeout(zygote.readyTimer);
  try {
    zygote.process.kill('SIGKILL');
  } catch {}
  for (const child of zygote.children.values()) {
    clearTimeout(child.attachTimer);
    if (child.attached) child.abandon();
    else {
      counters.fallbacks++;
      child.fallBack();
    }
  }
  zygote.children.clear();
  return gone;
}

// One failure ends the zygote for this controller: disable it, kill it, and
// settle every child it still owed us.
function fail(zygote, reason) {
  if (zygote.failed) return;
  zygote.failed = true;
  clearTimeout(zygote.readyTimer);
  counters.zygoteFailures++;
  if (!state.disabled) {
    state.disabled = true;
    log(`zygote workers disabled after a zygote failure (${reason}); using normal workers`);
  }
  try {
    zygote.process.kill('SIGKILL');
  } catch {}
  const children = [...zygote.children.values()];
  zygote.children.clear();
  zygote.waiting = [];
  for (const child of children) {
    clearTimeout(child.attachTimer);
    if (child.attached) {
      child.abandon();
    } else {
      counters.fallbacks++;
      child.fallBack();
    }
  }
}

function request(zygote, child, message) {
  if (trace) trace.emit('pool', 'spawn_sent', { id: message.id, mutant: child.mutant });
  // A zygote that never answers a spawn request is as bad as one that died.
  child.attachTimer = setTimeout(
    () => fail(zygote, `no worker attached within ${readyTimeoutMs()} ms`),
    readyTimeoutMs(),
  );
  child.attachTimer.unref();
  zygote.process.send(message, (error) => {
    if (error) fail(zygote, `cannot reach the zygote: ${error.message}`);
  });
}

function startZygote(entry, args, options, template) {
  const env = { ...options.env, OXIMUT_ZYGOTE_ADDON: state.addon };
  env.NODE_OPTIONS = `${env.NODE_OPTIONS ?? ''} --require=${JSON.stringify(preload)}`.trim();
  const process_ = Reflect.apply(state.original, childProcess, [
    entry,
    args,
    {
      ...options,
      env,
      stdio: 'pipe',
      serialization: 'advanced',
      execArgv: [...(options.execArgv ?? []), '--single-threaded'],
    },
  ]);
  counters.zygotes++;
  if (trace) trace.emit('pool', 'zygote_start', { zygotePid: process_.pid });
  // Children inherit the zygote's stdio, so their output arrives here.
  process_.stdout.pipe(process.stdout, { end: false });
  process_.stderr.pipe(process.stderr, { end: false });
  const zygote = {
    process: process_,
    ready: false,
    failed: false,
    nextId: 0,
    waiting: [],
    children: new Map(),
    readyTimer: undefined,
    // Set for a template: the test-file set it pre-collected, its handle, and the
    // Vitest messages sent before it was ready.
    template,
    handle: undefined,
    held: [],
    warm: false,
    // The template's own report of whether its collect left shared state behind.
    quiescence: undefined,
    // A gated template's report that its collect stopped at the mutated module, and whether
    // what it evaluated before may be kept (lane-runner.mjs).
    gate: undefined,
  };
  zygote.readyTimer = setTimeout(
    () => fail(zygote, `not ready within ${readyTimeoutMs()} ms`),
    readyTimeoutMs(),
  );
  zygote.readyTimer.unref();
  process_.on('message', (message, handle) => {
    const kind = message?.__oximut_zygote__;
    if (kind === undefined) {
      // Not ours: a template's Vitest worker talking to its pool worker.
      zygote.handle?.emit('message', message, handle);
    } else if (kind === 'ready') {
      clearTimeout(zygote.readyTimer);
      zygote.ready = true;
      if (trace) trace.emit('pool', 'zygote_ready', { zygotePid: process_.pid });
      for (const held of zygote.held.splice(0)) process_.send(held);
      const waiting = zygote.waiting;
      zygote.waiting = [];
      for (const { child, message: pending } of waiting) request(zygote, child, pending);
    } else if (kind === 'gate') {
      zygote.gate = {
        reached: message.reached === true,
        clean: message.clean === true,
        reason: message.reason,
        prefixMs: message.prefixMs,
      };
    } else if (kind === 'quiescence') {
      zygote.quiescence = { eligible: message.eligible === true, reasons: message.reasons ?? {} };
    } else if (kind === 'spawned') {
      const child = zygote.children.get(message.id);
      if (!child) {
        // The zygote failed first: nobody owns this worker any more.
        handle?.destroy();
        try {
          process.kill(message.pid, 'SIGKILL');
        } catch {}
        return;
      }
      clearTimeout(child.attachTimer);
      if (!handle) return fail(zygote, 'a spawned worker carried no IPC socket');
      counters.forks++;
      if (trace)
        trace.emit('pool', 'spawned', {
          id: message.id,
          mutant: child.mutant,
          workerPid: message.pid,
          templated: child.templated,
        });
      if (trace && child.templated)
        trace.emit('pool', 'template_fork_attached', { id: message.id, mutant: child.mutant });
      child.attach(message.pid, handle);
    } else if (kind === 'exit') {
      const child = zygote.children.get(message.id);
      zygote.children.delete(message.id);
      if (trace)
        trace.emit('pool', 'child_exit', {
          id: message.id,
          mutant: child?.mutant,
          workerPid: message.pid,
          code: message.code,
          signal: message.signal,
        });
      child?.exited(message.code, message.signal);
    }
  });
  process_.on('error', (error) => fail(zygote, `cannot start: ${error.message}`));
  process_.on('exit', (code, signal) => {
    fail(zygote, `exited ${code}/${signal}`);
    if (zygote.handle) {
      zygote.handle.exitCode = code;
      zygote.handle.signalCode = signal;
      zygote.handle.emit('exit', code, signal);
    }
  });
  return zygote;
}

// The least evaluation time before the gate that makes a gated template worth keeping.
// Measured in the template, where every module is fetched cold, so it is an upper bound of
// what a worker saves. OXIMUT_GATE_MIN_PREFIX_MS overrides it.
function minGatePrefixMs() {
  const value = Number(process.env.OXIMUT_GATE_MIN_PREFIX_MS);
  return Number.isFinite(value) && value >= 0 ? value : 25;
}

// A template key is the JSON list of the test files it collected, or, for a gated template
// (shared-lanes.ts), an object naming the files and the module it stopped at.
// A fork from a template of one file keeps that file's modules; a gated one keeps them for
// the first file only, which lane-runner.mjs arranges, so Vitest still resets them per file.
function keepsModules(key) {
  const files = JSON.parse(key);
  return Array.isArray(files) && files.length === 1;
}

function zygoteFork(entry, args, options) {
  if (state.disabled) {
    counters.fallbacks++;
    return Reflect.apply(state.original, childProcess, [entry, args, options]);
  }
  // A mutant whose test file has a warm template is forked from that template.
  let zygote = templates.get(options.env.OXIMUT_ZYGOTE_TEMPLATE);
  const templated = zygote?.warm === true && !zygote.failed;
  if (!templated) {
    const key = JSON.stringify([entry, args, options.execArgv ?? [], options.cwd ?? null]);
    zygote = zygotes.get(key);
    if (!zygote) {
      zygote = startZygote(entry, args, options);
      zygotes.set(key, zygote);
    }
  }
  if (templated) precollect.templated++;
  const id = zygote.nextId++;
  const child = new ZygoteChild(
    { entry, args, options },
    templated && keepsModules(zygote.template),
  );
  zygote.children.set(id, child);
  if (trace) {
    child.mutant = options.env.OXIMUT_ACTIVE_MUTANT;
    child.templated = templated;
    trace.emit('pool', 'spawn_requested', {
      id,
      mutant: child.mutant,
      queued: !zygote.ready,
      templated,
      template: templated ? zygote.template : undefined,
    });
    // A mutant's worker forked from a warm template (precollect).
    if (templated) trace.emit('pool', 'template_fork_requested', { id, mutant: child.mutant });
  }
  const message = { __oximut_zygote__: 'spawn', id, env: options.env };
  if (zygote.ready) request(zygote, child, message);
  else zygote.waiting.push({ child, message });
  return child;
}

// A Vitest pool worker for the template of one set of test files: the zygote itself.
function templateFork(entry, args, options) {
  const name = options.env.OXIMUT_ZYGOTE_TEMPLATE;
  dropTemplate(name);
  precollect.templates++;
  if (trace) trace.emit('pool', 'template_zygote_start', { template: name });
  // The controller's mutant, if it has one, is not the template's.
  const env = { ...options.env, OXIMUT_ACTIVE_MUTANT: '' };
  const zygote = startZygote(entry, args, { ...options, env }, name);
  zygote.handle = new TemplateHandle(zygote);
  templates.set(name, zygote);
  return zygote.handle;
}

function unavailableReason(addon) {
  if (process.platform !== 'linux' && process.platform !== 'darwin')
    return `unsupported platform ${process.platform}`;
  if (!fs.existsSync(addon)) return `addon not found at ${addon}`;
  try {
    require(addon);
  } catch (error) {
    return `addon failed to load: ${error.message}`;
  }
  return undefined;
}

/**
 * Serve mutant Vitest fork workers from a zygote. Returns whether the patch
 * was installed; when the zygote cannot work here, one stderr line names why
 * and workers stay stock. Call once per controller.
 */
function install() {
  if (state) return !state.disabled;
  const addon = path.resolve(process.env.OXIMUT_ZYGOTE_ADDON || defaultAddon);
  const countersDir = process.env.OXIMUT_ZYGOTE_COUNTERS_DIR;
  if (countersDir) {
    process.on('exit', () => {
      try {
        fs.writeFileSync(
          path.join(countersDir, `zygote-${process.pid}.json`),
          JSON.stringify(precollect.templates ? { ...counters, ...precollect } : counters),
        );
      } catch {}
    });
  }
  const reason = unavailableReason(addon);
  if (reason) {
    state = { addon, original: undefined, disabled: true };
    log(`zygote workers unavailable (${reason}); using normal workers`);
    return false;
  }
  const original = childProcess.fork;
  state = { addon, original, disabled: false };
  childProcess.fork = function oximutZygoteFork(entry, args, options) {
    if (typeof entry === 'string' && entry.endsWith(FORKS_ENTRY) && Array.isArray(args)) {
      const env = options?.env;
      // The controller's own environment may name a mutant too, so the warm
      // project says what it is explicitly.
      if (env?.OXIMUT_ZYGOTE_WARM && env.OXIMUT_ZYGOTE_TEMPLATE && !state.disabled)
        return templateFork(entry, args, options);
      if (env?.OXIMUT_ACTIVE_MUTANT && !bypassed.has(env.OXIMUT_ACTIVE_MUTANT))
        return zygoteFork(entry, args, options);
    }
    return Reflect.apply(original, this, [entry, args, options]);
  };
  // Vitest imports `fork` by name; refresh the live ESM binding.
  syncBuiltinESMExports();
  process.on('exit', () => {
    for (const zygote of [...zygotes.values(), ...templates.values()])
      zygote.process.kill('SIGKILL');
  });
  return true;
}

// Live zygote PIDs. They outlive a job on purpose; the CLI must admit them.
function residentHelpers() {
  return [...zygotes.values(), ...templates.values()]
    .filter(
      ({ failed, process: zygote }) =>
        !failed && zygote.exitCode === null && zygote.signalCode === null,
    )
    .map(({ process: zygote }) => zygote.pid);
}

/** Serve workers of exactly these mutants with real forks until changed. */
function bypass(mutantIds) {
  bypassed = new Set(mutantIds);
}

/**
 * Whether a template for this set of test files exists and its pre-collection
 * finished; mutants selecting exactly those files are forked from it from now on.
 */
function templateReady(name) {
  const zygote = templates.get(name);
  if (!zygote || zygote.failed || !zygote.ready) return false;
  // A gated template is only a template if its collect stopped at the module and could
  // keep what it had evaluated by then; the guard still applies below.
  const gated = !Array.isArray(JSON.parse(name));
  // What came before the gate is all a lane saves: with too little of it the template does not
  // pay for the process it holds (it is dropped; the build was the cost).
  const shortPrefix = gated && zygote.gate?.clean && !(zygote.gate.prefixMs >= minGatePrefixMs());
  if (gated && (!(zygote.gate?.reached && zygote.gate.clean) || shortPrefix)) {
    const why = shortPrefix
      ? `${Math.round(zygote.gate.prefixMs)} ms evaluated before the module, under ${minGatePrefixMs()} ms`
      : zygote.gate?.reached
        ? (zygote.gate.reason ?? 'unclean')
        : 'the collect never reached the module';
    precollect.ineligible++;
    ineligible.push({
      template: name,
      reasons: { handles: [], timers: [], fsWrites: [], children: [], gate: [why] },
    });
    if (trace)
      trace.emit('pool', 'template_ineligible', {
        template: name,
        zygotePid: zygote.process.pid,
        reasons: { gate: [why] },
      });
    return false;
  }
  if (guardEnabled()) {
    // No report means the guard did not run: treat that as not quiescent.
    const report = zygote.quiescence ?? {
      eligible: false,
      reasons: { handles: [], timers: [], fsWrites: [], children: ['no quiescence report'] },
    };
    if (!report.eligible) {
      precollect.ineligible++;
      ineligible.push({ template: name, reasons: report.reasons });
      if (trace)
        trace.emit('pool', 'template_ineligible', {
          template: name,
          zygotePid: zygote.process.pid,
          reasons: report.reasons,
        });
      return false;
    }
  }
  zygote.warm = true;
  if (trace)
    trace.emit('pool', 'template_ready', { template: name, zygotePid: zygote.process.pid });
  return true;
}

/** Templates found ineligible since the last call: `{ template, reasons }` each. */
function takeIneligible() {
  const taken = ineligible;
  ineligible = [];
  return taken;
}

/**
 * Kill every general zygote that has no worker and no pending spawn, resolving once it has
 * exited. The next mutant that needs one starts it again, like the first.
 */
function dropZygotes() {
  const gone = [];
  for (const [key, zygote] of zygotes) {
    if (zygote.failed || zygote.children.size || zygote.waiting.length) continue;
    zygotes.delete(key);
    zygote.failed = true;
    clearTimeout(zygote.readyTimer);
    if (zygote.process.exitCode === null && zygote.process.signalCode === null)
      gone.push(new Promise((resolve) => zygote.process.once('exit', () => resolve())));
    try {
      zygote.process.kill('SIGKILL');
    } catch {}
  }
  return Promise.all(gone).then(() => {});
}

/** Forget every template (their modules are stale), killing the zygotes. */
function dropTemplates() {
  for (const name of [...templates.keys()]) dropTemplate(name);
}

module.exports = {
  install,
  residentHelpers,
  bypass,
  templateReady,
  takeIneligible,
  dropTemplate,
  dropTemplates,
  dropZygotes,
  counters,
};
