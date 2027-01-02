import assert from 'node:assert/strict';
import { spawn, spawnSync } from 'node:child_process';
import { existsSync } from 'node:fs';
import { mkdir, mkdtemp, readFile, rm, symlink, writeFile } from 'node:fs/promises';
import { join, resolve } from 'node:path';
import test from 'node:test';

import idleStop from '../idle-stop.cjs';

const { WORKER_FLAGS } = idleStop;

// The lane runner's idle stop (idle-stop.cjs, docs/deadlines.md): a test that can provably
// never finish is failed at once with the timeout it would have had, and a test with
// anything left that could wake the event loop is never cut short. These run Vitest with the
// lane runner in a worker started with the zygote's flags, and need the built addon.
const repository = resolve(import.meta.dirname, '../../..');
const builtAddon = join(repository, 'packages/vitest-adapter/native/build/zygote-fork.node');
const required = process.env.OXIMUT_REQUIRE_ZYGOTE_ADDON === '1';

function addonProblem() {
  if (process.platform !== 'linux' && process.platform !== 'darwin')
    return `the idle stop needs Linux or macOS, not ${process.platform}`;
  if (!existsSync(builtAddon))
    spawnSync('python3', [join(repository, 'scripts/build-zygote-addon.py')], { stdio: 'ignore' });
  return existsSync(builtAddon) ? undefined : 'the zygote addon could not be built';
}
const problem = addonProblem();
function idleTest(name, options, body) {
  if (typeof options === 'function') return idleTest(name, {}, options);
  return test(name, { ...options, skip: problem && !required ? problem : false }, async (t) => {
    if (problem) assert.fail(problem);
    await body(t);
  });
}

const SLOW_MS = 2500;
const TIMEOUT_MS = 5000;

/**
 * Run one test body through Vitest with the lane runner and `--expose-internals`, as a
 * rolling lane of the zygote would, and report how it ended and how long it took.
 */
async function run(t, body, { environment = {}, prelude = '', suffix = '', timeout } = {}) {
  await mkdir(join(repository, '.oximut'), { recursive: true });
  const root = await mkdtemp(join(repository, '.oximut/idle-stop-'));
  t.after(() => rm(root, { recursive: true, force: true }));
  await symlink(join(repository, 'node_modules'), join(root, 'node_modules'));
  await writeFile(join(root, 'slow-dependency.mjs'), 'export const value = 1;\n');
  await writeFile(
    join(root, 'vitest.config.mjs'),
    `const slow = {
  name: 'slow-transform',
  async transform(code, id) {
    if (id.endsWith('slow-dependency.mjs')) await new Promise((done) => setTimeout(done, ${SLOW_MS}));
  },
};
export default {
  plugins: [slow],
  test: {
    include: ['*.test.mjs'],
    runner: ${JSON.stringify(join(repository, 'packages/vitest-adapter/lane-runner.mjs'))},
    pool: 'forks',
    execArgv: ${JSON.stringify(WORKER_FLAGS)},
    fileParallelism: false,
    testTimeout: ${timeout ?? TIMEOUT_MS},
  },
};
`,
  );
  await writeFile(
    join(root, 'sample.test.mjs'),
    `import { test, expect, afterEach, beforeEach, onTestFailed, vi } from 'vitest';
import { spawn } from 'node:child_process';
import { Worker } from 'node:worker_threads';
import fs from 'node:fs';
${prelude}
${body}
${suffix}`,
  );
  const started = Date.now();
  const child = spawn(
    process.execPath,
    [
      join(repository, 'node_modules/vitest/vitest.mjs'),
      'run',
      '--reporter=json',
      `--outputFile=${join(root, 'result.json')}`,
    ],
    {
      cwd: root,
      env: {
        ...process.env,
        OXIMUT_IDLE_STOP_ADDON: builtAddon,
        OXIMUT_IDLE_STOP_MARKER: join(root, 'marker'),
        ...environment,
      },
      stdio: ['ignore', 'pipe', 'pipe'],
    },
  );
  let output = '';
  child.stdout.on('data', (data) => {
    output += data;
  });
  child.stderr.on('data', (data) => {
    output += data;
  });
  await new Promise((done) => child.once('exit', done));
  const elapsedMs = Date.now() - started;
  const result = JSON.parse(await readFile(join(root, 'result.json'), 'utf8'));
  const tests = result.testResults.flatMap((file) => file.assertionResults);
  const marker = await readFile(join(root, 'marker'), 'utf8').catch(() => '');
  // How long the test itself took, as Vitest measured it, without the worker's start-up.
  return { tests, elapsedMs, marker, output, root, durationMs: tests[0]?.duration ?? 0 };
}

const TIMED_OUT = /Test timed out in 5000ms/;

// A promise nothing will ever resolve.
const hang = "test('hang', async () => { await new Promise(() => {}); });";

idleTest('a test that can never finish fails at once with its own timeout', async (t) => {
  const stopped = await run(t, hang);
  assert.equal(stopped.tests[0].status, 'failed');
  assert.match(stopped.tests[0].failureMessages.join('\n'), TIMED_OUT);
  assert.ok(stopped.durationMs < 2500, `took ${stopped.durationMs} ms`);

  // The same failure, as the test timeout itself gives it.
  const waited = await run(t, hang, { environment: { OXIMUT_IDLE_STOP: 'off' } });
  assert.equal(waited.tests[0].status, 'failed');
  assert.match(waited.tests[0].failureMessages.join('\n'), TIMED_OUT);
  assert.ok(waited.durationMs >= 4900, `took ${waited.durationMs} ms`);
  assert.equal(
    stopped.tests[0].failureMessages[0].split('\n')[0],
    waited.tests[0].failureMessages[0].split('\n')[0],
  );
});

idleTest('a hook that can never finish fails with the hook timeout', async (t) => {
  const result = await run(
    t,
    `beforeEach(async () => { await new Promise(() => {}); }, 4000);
test('never starts', () => {});`,
  );
  assert.equal(result.tests[0].status, 'failed');
  assert.match(result.tests[0].failureMessages.join('\n'), /Hook timed out in 4000ms/);
  assert.ok(result.durationMs < 2500, `took ${result.durationMs} ms`);
});

idleTest('what runs after the timeout still runs, in the same order', async (t) => {
  const body = `const note = (text) => fs.appendFileSync(process.env.OXIMUT_IDLE_STOP_MARKER, text + '\\n');
afterEach(() => note('afterEach'));
test('hang', async () => {
  onTestFailed(() => note('onTestFailed'));
  await new Promise(() => {});
});`;
  const stopped = await run(t, body);
  const waited = await run(t, body, { environment: { OXIMUT_IDLE_STOP: 'off' } });
  assert.equal(stopped.marker, 'afterEach\nonTestFailed\n');
  assert.equal(waited.marker, stopped.marker);
  assert.equal(stopped.tests[0].status, waited.tests[0].status);
  assert.ok(stopped.durationMs < 2500, `took ${stopped.durationMs} ms`);
});

// Eight attempts take about 8 s: a clean-up that V8 schedules within that time, as Node 24 does
// by default, holds some of them back (WORKER_FLAGS in idle-stop.cjs).
idleTest('every retry of a hanging test is stopped the same way', async (t) => {
  const result = await run(
    t,
    `test('hang', { retry: 7 }, async () => {
  fs.appendFileSync(process.env.OXIMUT_IDLE_STOP_MARKER, 'attempt\\n');
  await new Promise(() => {});
});`,
  );
  assert.equal(result.tests[0].status, 'failed');
  assert.equal(result.marker, 'attempt\n'.repeat(8));
  assert.ok(result.durationMs < 11000, `took ${result.durationMs} ms`);
});

// What is left running makes the loop alive, and the test is not stopped: it finishes by
// itself after SLOW_MS and passes.
const alive = [
  [
    'a ref timer',
    `test('x', async () => { await new Promise((done) => setTimeout(done, ${SLOW_MS})); });`,
  ],
  [
    'an unref timer',
    `test('x', async () => { await new Promise((done) => setTimeout(done, ${SLOW_MS}).unref()); });`,
  ],
  [
    'an unref interval',
    `test('x', async () => { await new Promise((done) => { setInterval(done, ${SLOW_MS}).unref(); }); });`,
  ],
  [
    'a child process',
    `test('x', async () => {
  const child = spawn('sleep', ['2'], { stdio: 'ignore' });
  child.unref();
  await new Promise((done) => child.once('exit', done));
});`,
  ],
  [
    'a worker thread',
    `test('x', async () => {
  const worker = new Worker('setTimeout(() => require("node:worker_threads").parentPort.postMessage(1), 2000)', { eval: true });
  worker.unref();
  await new Promise((done) => worker.once('message', done));
  await worker.terminate();
});`,
  ],
  [
    'a dynamic import waiting for the main process',
    "test('x', async () => { await import('./slow-dependency.mjs'); });",
  ],
  [
    'a file system request in flight',
    // The writer is a detached grandchild, so no handle of this process stays behind.
    `test('x', async () => {
  const path = process.env.OXIMUT_IDLE_STOP_MARKER + '.fifo';
  const { execSync } = await import('node:child_process');
  execSync('mkfifo ' + path + '; (sleep 2; echo hi > ' + path + ') >/dev/null 2>&1 &', { stdio: 'ignore' });
  await fs.promises.readFile(path);
});`,
  ],
  [
    'a socket',
    `test('x', async () => {
  const net = await import('node:net');
  const { execSync } = await import('node:child_process');
  const server = net.createServer((socket) => socket.end('hi'));
  await new Promise((done) => server.listen(0, '127.0.0.1', done));
  const { port } = server.address();
  server.unref();
  execSync('(sleep 2; exec 3<>/dev/tcp/127.0.0.1/' + port + ') >/dev/null 2>&1 &', { shell: '/bin/bash', stdio: 'ignore' });
  await new Promise((done) => server.once('connection', done));
});`,
  ],
];

for (const [name, body] of alive) {
  idleTest(`${name} keeps the test from being stopped`, { timeout: 60000 }, async (t) => {
    const result = await run(t, body);
    assert.equal(result.tests[0].status, 'passed', result.output);
    assert.ok(result.durationMs >= 1800, `took ${result.durationMs} ms`);
  });
}

// APIs whose completion no libuv handle shows: once the process has used one, the stop is off
// for the rest of its life, and the hang waits for its timeout.
const platform = [
  ['Atomics.waitAsync', 'Atomics.waitAsync(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 10);'],
  [
    'WebAssembly.compile',
    'await WebAssembly.compile(new Uint8Array([0, 97, 115, 109, 1, 0, 0, 0]));',
  ],
  ['a FinalizationRegistry', 'new FinalizationRegistry(() => {}).register({}, 1);'],
];
for (const [name, use] of platform) {
  idleTest(`${name} used by the test keeps the hang from being stopped`, async (t) => {
    const result = await run(
      t,
      `test('hang', async () => { ${use} await new Promise(() => {}); });`,
    );
    assert.equal(result.tests[0].status, 'failed');
    assert.match(result.tests[0].failureMessages.join('\n'), TIMED_OUT);
    assert.ok(result.durationMs >= 4900, `took ${result.durationMs} ms`);
  });
}

idleTest('a hang behind fake timers is stopped like any other', async (t) => {
  const hung = await run(
    t,
    "test('hang', async () => { vi.useFakeTimers(); await new Promise((done) => setTimeout(done, 100000)); });",
  );
  assert.match(hung.tests[0].failureMessages.join('\n'), TIMED_OUT);
  assert.ok(hung.durationMs < 2500, `took ${hung.durationMs} ms`);
});

// The same through the shared controller's rolling lanes on zygote workers, where
// the CLI uses it: the lane that hangs ends as a `timeout` with Vitest's own message and no
// later than a second or two after its test started, and an unhung lane is untouched.
const subjectCode = `export function fn() {
  return process.env.OXIMUT_ACTIVE_MUTANT === 'hang' ? new Promise(() => {}) : Promise.resolve(1);
}`;
const subjectMap = { version: 3, sources: ['subject.ts'], names: [], mappings: 'AAAA' };

async function lanes(t, ids, environment = {}, options = {}) {
  await mkdir(join(repository, '.oximut'), { recursive: true });
  const root = await mkdtemp(join(repository, '.oximut/idle-lanes-'));
  t.after(() => rm(root, { recursive: true, force: true }));
  await symlink(join(repository, 'node_modules'), join(root, 'node_modules'));
  await writeFile(join(root, 'subject.ts'), 'export function fn() { return Promise.resolve(1); }');
  await writeFile(
    join(root, 'vitest.config.mjs'),
    `export default { test: { include: ['*.test.ts'], testTimeout: 5000${options.setup ? ", setupFiles: ['./setup.ts']" : ''} } };`,
  );
  if (options.setup) await writeFile(join(root, 'setup.ts'), options.setup);
  const testFile = join(root, 'sample.test.ts');
  await writeFile(
    testFile,
    options.source ??
      `import { test, expect } from 'vitest';
import { fn } from './subject';
test('fn', async () => expect(await fn()).toBe(1));`,
  );
  const job = (id) => ({
    resident: [
      { id: '__resident__', file: join(root, 'subject.ts'), code: subjectCode, map: subjectMap },
    ],
    protocol: 1,
    runId: 'idle-stop',
    jobId: id,
    generation: 1,
    kind: 'mutant',
    root,
    config: join(root, 'vitest.config.mjs'),
    deadlineMs: options.deadlineMs ?? 60000,
    ...(options.precollect ? { precollect: true } : {}),
    mutation: { id, file: join(root, 'subject.ts'), code: subjectCode, map: subjectMap },
    selection: {
      mode: 'files',
      files: [testFile],
      selectedTests: 1,
      totalTests: 1,
      expectedSkipped: 0,
      reasons: [],
    },
  });
  const env = {
    ...process.env,
    OXIMUT_ZYGOTE: '1',
    ...(options.precollect ? { OXIMUT_PRECOLLECT_MIN_LANES: '1' } : {}),
    ...environment,
  };
  const child = spawn(
    process.execPath,
    [join(repository, 'packages/vitest-adapter/m2-worker.ts')],
    {
      stdio: ['ignore', 'pipe', 'pipe', 'ipc'],
      env,
    },
  );
  let diagnostics = '';
  child.stderr.on('data', (data) => {
    diagnostics += data;
  });
  const exited = new Promise((done) => child.once('exit', done));
  t.after(async () => {
    child.kill('SIGKILL');
    await exited;
  });
  let sequence = 0;
  const command = (name, args) =>
    new Promise((resolveReply, reject) => {
      const id = ++sequence;
      const timer = setTimeout(() => reject(new Error(`IPC deadline: ${diagnostics}`)), 90000);
      child.once('message', (reply) => {
        clearTimeout(timer);
        if (reply.id !== id || reply.error) reject(new Error(JSON.stringify(reply) + diagnostics));
        else resolveReply(reply.result);
      });
      child.send({ protocol: 1, id, command: name, args });
    });
  await command('initialize', {
    ...job('init'),
    selection: undefined,
    kind: 'baseline',
    mutation: null,
  });
  const started = Date.now();
  const reply = await command('run', {
    request: { ...job(ids[0]), workers: 1, lanes: ids.map(job) },
  });
  const elapsedMs = Date.now() - started;
  await command('close', {});
  child.disconnect();
  await exited;
  return { lanes: reply.lanes, elapsedMs, diagnostics };
}

idleTest(
  'a hanging lane times out early with the same result as waiting for Vitest',
  { timeout: 120000 },
  async (t) => {
    const stopped = await lanes(t, ['none', 'hang']);
    const waited = await lanes(t, ['none', 'hang'], { OXIMUT_IDLE_STOP: 'off' });
    for (const result of [stopped, waited]) {
      assert.deepEqual(
        result.lanes.map((lane) => lane.outcome),
        ['passed', 'timeout'],
        result.diagnostics,
      );
      assert.match(result.lanes[1].errors.join('\n'), TIMED_OUT);
      assert.equal(result.lanes[1].timeoutKind, 'test-timeout');
    }
    assert.deepEqual(stopped.lanes[1].tests, waited.lanes[1].tests);
    assert.ok(waited.elapsedMs >= 5000, `took ${waited.elapsedMs} ms`);
    assert.ok(
      stopped.elapsedMs < waited.elapsedMs - 1500,
      `${stopped.elapsedMs} ms against ${waited.elapsedMs} ms`,
    );
  },
);

// A hang outside any test: in a suite's own hook, whose timeout (10 s here) is later than many
// lanes' deadline, and while the file loads, which Vitest does not time at all.
const outside = [
  [
    'a beforeAll hook',
    /Hook timed out in 10000ms/,
    `beforeAll(async () => { value = await fn(); });
afterAll(() => {});
test('fn', () => expect(value).toBe(1));`,
  ],
  [
    'an afterAll hook of a nested suite',
    /Hook timed out in 10000ms/,
    `describe('nested', () => {
  afterAll(async () => { await fn(); });
  test('fn', () => {});
});`,
  ],
  [
    'the load of the test file',
    /^Module load timed out: /,
    `value = await fn();
test('fn', () => expect(value).toBe(1));`,
  ],
];
for (const [where, message, body] of outside) {
  for (const precollect of [false, true]) {
    idleTest(
      `a hang in ${where} is stopped early${precollect ? ', forked from a template' : ''}`,
      { timeout: 120000 },
      async (t) => {
        const source = `import { afterAll, beforeAll, describe, expect, test } from 'vitest';
import { fn } from './subject';
let value;
${body}`;
        // A real deadline of a small project. Loading has no other limit, and a deadline past
        // V8's memory clean-up (30 s after a collection) would hold the stop back until then.
        const result = await lanes(
          t,
          ['none', 'hang'],
          {},
          { source, precollect, deadlineMs: 15000 },
        );
        assert.deepEqual(
          result.lanes.map((lane) => lane.outcome),
          ['passed', 'timeout'],
          result.diagnostics + JSON.stringify(result.lanes),
        );
        assert.match(result.lanes[1].errors[0], message);
        assert.equal(result.lanes[1].timeoutKind, 'test-timeout');
        assert.ok(result.elapsedMs < 8000, `took ${result.elapsedMs} ms`);
      },
    );
  }
}

// What can still finish is never cut: a quiet wait longer than the three checks.
for (const [where, body] of [
  [
    'a beforeAll hook',
    `beforeAll(async () => { await new Promise((done) => setTimeout(done, ${SLOW_MS}).unref()); });
test('x', () => {});`,
  ],
  [
    'the load of the test file',
    `await new Promise((done) => setTimeout(done, ${SLOW_MS}));
test('x', () => {});`,
  ],
  [
    'an import the load waits for',
    `await import('./slow-dependency.mjs');
test('x', () => {});`,
  ],
]) {
  idleTest(`a slow wait in ${where} is not stopped`, { timeout: 60000 }, async (t) => {
    const result = await run(t, body, {
      prelude: "import { beforeAll } from 'vitest';",
      environment: { OXIMUT_LANE_DEADLINE_MS: '20000' },
    });
    assert.equal(result.tests[0]?.status, 'passed', result.output);
    assert.ok(result.elapsedMs >= SLOW_MS, `took ${result.elapsedMs} ms`);
  });
}

// Vitest's mock registry registers every `vi.fn()` with a FinalizationRegistry whose callback
// only forgets bookkeeping: it must not count as a program's registry.
idleTest(
  'a hanging lane that used vi.fn() is still stopped early',
  { timeout: 120000 },
  async (t) => {
    const source = `import { test, expect, vi } from 'vitest';
import { fn } from './subject';
const spy = vi.fn();
test('fn', async () => {
  spy();
  expect(spy).toHaveBeenCalled();
  expect(await fn()).toBe(1);
});`;
    const stopped = await lanes(t, ['none', 'hang'], {}, { source });
    assert.deepEqual(
      stopped.lanes.map((lane) => lane.outcome),
      ['passed', 'timeout'],
      stopped.diagnostics,
    );
    assert.ok(stopped.elapsedMs < 4500, `took ${stopped.elapsedMs} ms`);
  },
);

// User code that runs before the test (module load, a setup file, in a precollected template,
// which evaluates the file before the fork) must not be able to hide a wake-up source from
// the stop: the handles that exist and the APIs that were used are taken before any of it.
const wake = `import { test, expect } from 'vitest';
import { execSync } from 'node:child_process';
globalThis.__oximutWake = undefined;
process.on('SIGHUP', () => globalThis.__oximutWake?.());
test('x', async () => {
  await new Promise((done) => {
    globalThis.__oximutWake = done;
    execSync('(sleep 2; kill -HUP ' + process.pid + ') >/dev/null 2>&1 &', { stdio: 'ignore' });
  });
});`;
const captured = `import { test } from 'vitest';
const instantiate = WebAssembly.instantiate;
test('hang', async () => {
  await instantiate(new Uint8Array([0, 97, 115, 109, 1, 0, 0, 0]));
  await new Promise(() => {});
});`;
for (const [how, precollect, extra] of [
  ['an ordinary lane', false, {}],
  ['a precollected template', true, {}],
]) {
  idleTest(
    `${how}: a signal handler set at module load keeps the test alive`,
    { timeout: 120000 },
    async (t) => {
      const result = await lanes(t, ['a'], {}, { precollect, source: wake, ...extra });
      assert.equal(result.lanes[0].outcome, 'passed', result.diagnostics);
    },
  );
  idleTest(
    `${how}: WebAssembly.instantiate captured at module load still counts`,
    { timeout: 120000 },
    async (t) => {
      const result = await lanes(t, ['a'], {}, { precollect, source: captured });
      assert.equal(result.lanes[0].outcome, 'timeout', result.diagnostics);
      assert.ok(result.elapsedMs >= 4900, `took ${result.elapsedMs} ms`);
    },
  );
}

idleTest(
  'a setup file cannot hide a wake-up source or an API it used',
  { timeout: 120000 },
  async (t) => {
    const handler = await lanes(
      t,
      ['a'],
      {},
      {
        source: wake.replace("process.on('SIGHUP', () => globalThis.__oximutWake?.());", ''),
        setup: "process.on('SIGHUP', () => globalThis.__oximutWake?.());",
      },
    );
    assert.equal(handler.lanes[0].outcome, 'passed', handler.diagnostics);
    const used = await lanes(
      t,
      ['a'],
      {},
      {
        source:
          "import { test } from 'vitest';\ntest('hang', async () => { await new Promise(() => {}); });",
        setup: 'await WebAssembly.instantiate(new Uint8Array([0, 97, 115, 109, 1, 0, 0, 0]));',
      },
    );
    assert.equal(used.lanes[0].outcome, 'timeout');
    assert.ok(used.elapsedMs >= 4900, `took ${used.elapsedMs} ms`);
  },
);

idleTest('the program sees no sign of the idle stop', { timeout: 120000 }, async (t) => {
  const result = await lanes(
    t,
    ['a'],
    {},
    {
      source: `import { test, expect } from 'vitest';
import { fork } from 'node:child_process';
import { createRequire } from 'node:module';
test('x', () => {
  expect(process.execArgv).not.toContain('--expose-internals');
  expect(process.execArgv.join()).not.toContain('memory-reducer');
  expect(() => createRequire(import.meta.url)('internal/timers')).toThrow(/Cannot find module/);
  const registry = new FinalizationRegistry(() => {});
  expect(registry instanceof FinalizationRegistry).toBe(true);
  expect(registry.constructor).toBe(FinalizationRegistry);
  expect(FinalizationRegistry.name).toBe('FinalizationRegistry');
  expect(WebAssembly.instantiate.name).toBe('instantiate');
  expect(WebAssembly.instantiate.length).toBe(1);
  expect(Atomics.waitAsync.name).toBe('waitAsync');
  expect(typeof fork).toBe('function');
});`,
    },
  );
  assert.equal(
    result.lanes[0].outcome,
    'passed',
    result.diagnostics + JSON.stringify(result.lanes[0]),
  );
});
