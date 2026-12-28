import assert from 'node:assert/strict';
import { fork, spawnSync } from 'node:child_process';
import { existsSync } from 'node:fs';
import { mkdir, mkdtemp, readdir, readFile, rm, symlink, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import test from 'node:test';

const repository = resolve(import.meta.dirname, '../../..');
const builtAddon = join(repository, 'packages/vitest-adapter/native/build/zygote-fork.node');
const required = process.env.OXIMUT_REQUIRE_ZYGOTE_ADDON === '1';

// The real addon: the existing build output, else build it with the repository script.
function addonProblem() {
  if (process.platform !== 'linux' && process.platform !== 'darwin')
    return `zygote workers need Linux or macOS, not ${process.platform}`;
  if (!existsSync(builtAddon))
    spawnSync('python3', [join(repository, 'scripts/build-zygote-addon.py')], { stdio: 'ignore' });
  return existsSync(builtAddon) ? undefined : 'the zygote addon could not be built';
}
const problem = addonProblem();
// Tests that need the real addon skip without it, and fail when CI requires it.
function zygoteTest(name, options, body) {
  const skip = problem && !required ? problem : false;
  test(name, { ...options, skip }, async (t) => {
    if (problem) assert.fail(problem);
    await body(t);
  });
}
// Fake addons exercise failures without the real one, but still need a supported
// platform (Linux or macOS).
function supportedTest(name, options, body) {
  test(
    name,
    { ...options, skip: !['linux', 'darwin'].includes(process.platform) && 'Linux or macOS only' },
    body,
  );
}

const code = "export const enabled = process.env.OXIMUT_ACTIVE_MUTANT !== 'kill';";
const map = { version: 3, sources: ['subject.ts'], names: [], mappings: 'AAAA' };
async function fixture(t) {
  await mkdir(join(repository, '.oximut'), { recursive: true });
  const root = await mkdtemp(join(repository, '.oximut/zygote-'));
  await symlink(join(repository, 'node_modules'), join(root, 'node_modules'));
  t.after(() => rm(root, { recursive: true, force: true }));
  await mkdir(join(root, 'counters'));
  await writeFile(join(root, 'subject.ts'), 'export const enabled = true;');
  await writeFile(
    join(root, 'vitest.config.mjs'),
    "export default { test: { include: ['*.test.ts'] } };",
  );
  await writeFile(
    join(root, 'sample.test.ts'),
    `import { test, expect } from 'vitest';
import { appendFileSync } from 'node:fs';
import { enabled } from './subject';
appendFileSync(${JSON.stringify(join(root, 'events'))}, JSON.stringify({ pid: process.pid, ppid: process.ppid, active: process.env.OXIMUT_ACTIVE_MUTANT }) + '\\n');
test('enabled', () => expect(enabled).toBe(true));`,
  );
  await writeFile(join(root, 'events'), '');
  const job = (id) => ({
    resident: [{ id: '__resident__', file: join(root, 'subject.ts'), code, map }],
    protocol: 1,
    runId: 'zygote',
    jobId: id,
    generation: 1,
    kind: 'mutant',
    root,
    config: join(root, 'vitest.config.mjs'),
    deadlineMs: 60000,
    mutation: { id, file: join(root, 'subject.ts'), code, map },
  });
  return { root, job };
}

const evidence = (result) => ({ outcome: result.outcome, tests: result.tests });

/**
 * One controller (m2-worker.ts, as the CLI drives it) running mutants as
 * single jobs and then as a two-lane shared batch: five mutant workers in all.
 * `between` runs after the first job's reply, with all replies so far.
 */
async function scenario(t, environment, between = async () => {}) {
  const { root, job } = await fixture(t);
  const env = { ...process.env, OXIMUT_ZYGOTE_COUNTERS_DIR: join(root, 'counters') };
  for (const name of Object.keys(env)) if (name.startsWith('OXIMUT_ZYGOTE')) delete env[name];
  Object.assign(env, { OXIMUT_ZYGOTE_COUNTERS_DIR: join(root, 'counters'), ...environment });
  const child = fork(join(repository, 'packages/vitest-adapter/m2-worker.ts'), [], {
    stdio: ['ignore', 'pipe', 'pipe', 'ipc'],
    env,
  });
  let diagnostics = '';
  child.stderr.on('data', (data) => {
    diagnostics += data;
  });
  let sequence = 0;
  const exited = new Promise((resolve) => child.once('exit', resolve));
  t.after(async () => {
    child.kill('SIGKILL');
    await exited;
  });
  const command = (command, args) =>
    new Promise((resolve, reject) => {
      const id = ++sequence;
      const timer = setTimeout(() => reject(new Error(`IPC deadline: ${diagnostics}`)), 90000);
      child.once('message', (reply) => {
        clearTimeout(timer);
        if (reply.id !== id || reply.error) reject(new Error(JSON.stringify(reply) + diagnostics));
        else resolve(reply.result);
      });
      child.send({ protocol: 1, id, command, args });
    });
  await command('initialize', { ...job('init'), kind: 'baseline', mutation: null });
  const replies = [];
  for (const id of ['kill', 'survive', 'kill']) {
    replies.push(await command('run', { request: job(id) }));
    if (replies.length === 1) await between(replies);
  }
  const jobs = ['kill', 'survive'].map(job);
  replies.push(await command('run', { request: { ...jobs[0], lanes: jobs } }));
  await command('close', {});
  child.disconnect();
  await exited;
  const files = await readdir(join(root, 'counters'));
  const counters = files.length
    ? JSON.parse(await readFile(join(root, 'counters', files[0]), 'utf8'))
    : undefined;
  const events = (await readFile(join(root, 'events'), 'utf8')).trim().split('\n').map(JSON.parse);
  return {
    root,
    outcomes: replies.map((reply) => (reply.lanes ? reply.lanes.map(evidence) : evidence(reply))),
    helpers: replies.map((reply) => reply.residentHelpers),
    counterFiles: files,
    counters,
    events,
    diagnostics,
  };
}
const expected = [
  { outcome: 'failed', tests: { passed: 0, failed: 1, skipped: 0 } },
  { outcome: 'passed', tests: { passed: 1, failed: 0, skipped: 0 } },
  { outcome: 'failed', tests: { passed: 0, failed: 1, skipped: 0 } },
  [
    { outcome: 'failed', tests: { passed: 0, failed: 1, skipped: 0 } },
    { outcome: 'passed', tests: { passed: 1, failed: 0, skipped: 0 } },
  ],
];
const workers = 5;

test('without OXIMUT_ZYGOTE, replies carry no helpers and no zygote starts', {
  timeout: 240000,
}, async (t) => {
  const result = await scenario(t, {});
  assert.deepEqual(result.outcomes, expected);
  assert.deepEqual(result.helpers, Array(4).fill(undefined));
  assert.deepEqual(result.counterFiles, []);
  assert.equal(result.events.length, workers);
  assert.doesNotMatch(result.diagnostics, /zygote/);
});

zygoteTest(
  'zygote workers give the same outcomes, fork every mutant worker and report helpers',
  {
    timeout: 240000,
  },
  async (t) => {
    const result = await scenario(t, { OXIMUT_ZYGOTE: '1' });
    assert.deepEqual(result.outcomes, expected);
    assert.ok(result.counters.zygotes >= 1);
    assert.equal(result.counters.forks, workers);
    assert.equal(result.counters.exits, workers);
    assert.equal(result.counters.zygoteFailures, 0);
    assert.equal(result.counters.fallbacks, 0);
    // Unshared jobs stop their worker with a kill at its result, not Vitest's handshake.
    assert.ok(result.counters.fastExits > 0 && result.counters.fastExits <= workers);
    // Every reply after the first mutant names the live zygote(s).
    for (const helpers of result.helpers) {
      assert.ok(Array.isArray(helpers) && helpers.length >= 1);
      assert.ok(helpers.every(Number.isSafeInteger));
    }
    // Each mutant worker really is a child of a zygote, with its own PID.
    const zygotes = new Set(result.helpers.flat());
    assert.equal(new Set(result.events.map((event) => event.pid)).size, workers);
    for (const event of result.events) assert.ok(zygotes.has(event.ppid), JSON.stringify(event));
    for (const pid of zygotes) assert.throws(() => process.kill(pid, 0), { code: 'ESRCH' });
  },
);

zygoteTest(
  'OXIMUT_ZYGOTE_FAST_EXIT=off keeps the stock stop with the same outcomes and exits',
  { timeout: 240000 },
  async (t) => {
    const result = await scenario(t, { OXIMUT_ZYGOTE: '1', OXIMUT_ZYGOTE_FAST_EXIT: 'off' });
    assert.deepEqual(result.outcomes, expected);
    assert.equal(result.counters.forks, workers);
    assert.equal(result.counters.exits, workers);
    assert.equal(result.counters.fallbacks, 0);
    // No worker was killed at its result: every stop took Vitest's handshake.
    assert.equal(result.counters.fastExits, 0);
  },
);

zygoteTest('baseline workers stay stock under OXIMUT_ZYGOTE', { timeout: 120000 }, async (t) => {
  const { root, job } = await fixture(t);
  const env = {
    ...process.env,
    OXIMUT_ZYGOTE: '1',
    OXIMUT_ZYGOTE_COUNTERS_DIR: join(root, 'counters'),
  };
  const child = fork(join(repository, 'packages/vitest-adapter/m2-worker.ts'), [], {
    stdio: ['ignore', 'pipe', 'pipe', 'ipc'],
    env,
  });
  const exited = new Promise((resolve) => child.once('exit', resolve));
  t.after(async () => {
    child.kill('SIGKILL');
    await exited;
  });
  const command = (command, args) =>
    new Promise((resolve, reject) => {
      child.once('message', (reply) =>
        reply.error ? reject(new Error(reply.error)) : resolve(reply.result),
      );
      child.send({ protocol: 1, id: 1, command, args });
    });
  const baseline = { ...job('baseline'), kind: 'baseline', mutation: null };
  await command('initialize', baseline);
  const result = await command('run', { request: baseline });
  assert.equal(result.outcome, 'passed');
  assert.equal(result.residentHelpers, undefined);
  child.disconnect();
  await exited;
  assert.equal(
    JSON.parse(
      await readFile(join(root, 'counters', (await readdir(join(root, 'counters')))[0]), 'utf8'),
    ).zygotes,
    0,
  );
  const [event] = (await readFile(join(root, 'events'), 'utf8')).trim().split('\n').map(JSON.parse);
  assert.equal(event.ppid, child.pid);
});

supportedTest(
  'a missing addon means normal workers, one log line and no helpers',
  {
    timeout: 240000,
  },
  async (t) => {
    const result = await scenario(t, {
      OXIMUT_ZYGOTE: '1',
      OXIMUT_ZYGOTE_ADDON: '/nonexistent/zygote-fork.node',
    });
    assert.deepEqual(result.outcomes, expected);
    assert.deepEqual(result.helpers, Array(4).fill(undefined));
    assert.deepEqual(result.counters, {
      zygotes: 0,
      forks: 0,
      exits: 0,
      zygoteFailures: 0,
      fallbacks: 0,
      fastExits: 0,
    });
    assert.equal(result.diagnostics.match(/zygote workers unavailable/g).length, 1);
    assert.match(result.diagnostics, /addon not found at \/nonexistent\/zygote-fork\.node/);
  },
);

// A JS module can stand in for the addon: the controller only loads it, while
// the zygote preload loads it too and can be made to die or stall right there.
async function fakeAddon(root, source) {
  const file = join(root, 'fake-addon.cjs');
  await writeFile(file, source);
  return file;
}
const inZygote = "(process.argv[1] ?? '').endsWith('forks.js')";
async function failing(t, source, environment = {}) {
  await mkdir(join(repository, '.oximut'), { recursive: true });
  const root = await mkdtemp(join(repository, '.oximut/zygote-fake-'));
  t.after(() => rm(root, { recursive: true, force: true }));
  const file = await fakeAddon(root, source);
  return scenario(t, { OXIMUT_ZYGOTE: '1', OXIMUT_ZYGOTE_ADDON: file, ...environment });
}
function assertFellBack(result) {
  assert.deepEqual(result.outcomes, expected);
  assert.equal(result.counters.zygoteFailures, 1);
  assert.equal(result.counters.forks, 0);
  // The queued child and every later worker were served by a real fork.
  assert.equal(result.counters.fallbacks, workers);
  assert.equal(result.events.length, workers);
  assert.deepEqual(result.helpers, Array(4).fill(undefined));
  assert.equal(result.diagnostics.match(/zygote workers disabled/g).length, 1);
}

supportedTest(
  'a zygote killed before the first mutant fork falls back to real workers',
  {
    timeout: 240000,
  },
  async (t) => {
    assertFellBack(
      await failing(
        t,
        `if (${inZygote}) process.kill(process.pid, 'SIGKILL'); module.exports = {};`,
      ),
    );
  },
);

zygoteTest(
  'a zygote that dies on the first fork request falls back to real workers',
  {
    timeout: 240000,
  },
  async (t) => {
    assertFellBack(
      await failing(
        t,
        `const real = require(${JSON.stringify(builtAddon)});
module.exports = { ...real, fork() { if (${inZygote}) process.kill(process.pid, 'SIGKILL'); return real.fork(); } };`,
      ),
    );
  },
);

supportedTest(
  'a zygote that never reports ready is killed and replaced by real workers',
  {
    timeout: 240000,
  },
  async (t) => {
    assertFellBack(
      await failing(
        t,
        `if (${inZygote}) Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 120000); module.exports = {};`,
        { OXIMUT_ZYGOTE_READY_TIMEOUT_MS: '1500' },
      ),
    );
  },
);

zygoteTest(
  'a zygote killed between mutants disables itself and later workers are real',
  {
    timeout: 240000,
  },
  async (t) => {
    const result = await scenario(t, { OXIMUT_ZYGOTE: '1' }, async ([first]) => {
      assert.equal(first.residentHelpers.length, 1);
      process.kill(first.residentHelpers[0], 'SIGKILL');
      // Wait for the process to be gone so the controller has seen its exit.
      const until = Date.now() + 10000;
      while (Date.now() < until) {
        try {
          process.kill(first.residentHelpers[0], 0);
        } catch {
          break;
        }
        await new Promise((resolve) => setTimeout(resolve, 20));
      }
      await new Promise((resolve) => setTimeout(resolve, 200));
    });
    assert.deepEqual(result.outcomes, expected);
    assert.equal(result.counters.forks, 1);
    assert.equal(result.counters.zygoteFailures, 1);
    assert.equal(result.counters.fallbacks, workers - 1);
    assert.equal(result.events.length, workers);
    assert.ok(Array.isArray(result.helpers[0]));
    assert.deepEqual(result.helpers.slice(1), Array(3).fill(undefined));
    assert.equal(result.diagnostics.match(/zygote workers disabled/g).length, 1);
  },
);

zygoteTest(
  'bypassZygote serves exactly that job, single or lane, with real forks',
  { timeout: 240000 },
  async (t) => {
    const { root, job } = await fixture(t);
    const env = { ...process.env, OXIMUT_ZYGOTE: '1' };
    env.OXIMUT_ZYGOTE_COUNTERS_DIR = join(root, 'counters');
    const child = fork(join(repository, 'packages/vitest-adapter/m2-worker.ts'), [], {
      stdio: ['ignore', 'pipe', 'pipe', 'ipc'],
      env,
    });
    const exited = new Promise((resolve) => child.once('exit', resolve));
    t.after(async () => {
      child.kill('SIGKILL');
      await exited;
    });
    let sequence = 0;
    const command = (command, args) =>
      new Promise((resolve, reject) => {
        const id = ++sequence;
        child.once('message', (reply) =>
          reply.error ? reject(new Error(reply.error)) : resolve(reply.result),
        );
        child.send({ protocol: 1, id, command, args });
      });
    const events = async () =>
      (await readFile(join(root, 'events'), 'utf8'))
        .trim()
        .split('\n')
        .filter(Boolean)
        .map(JSON.parse);
    await command('initialize', { ...job('init'), kind: 'baseline', mutation: null });
    const [first] = [await command('run', { request: job('survive') })];
    assert.equal(first.residentHelpers.length, 1);
    const [zygote] = first.residentHelpers;
    const bypassed = await command('run', { request: { ...job('survive'), bypassZygote: true } });
    const after = await command('run', { request: job('survive') });
    const lanes = ['survive', 'kill'].map((id, index) => ({
      ...job(id),
      bypassZygote: index === 0 ? true : undefined,
    }));
    const batch = await command('run', { request: { ...lanes[0], lanes } });
    for (const reply of [first, bypassed, after]) assert.equal(reply.outcome, 'passed');
    assert.deepEqual(
      batch.lanes.map((lane) => lane.outcome),
      ['passed', 'failed'],
    );
    // The zygote survives its bypassed jobs, and still serves the others.
    for (const reply of [bypassed, after, batch]) assert.deepEqual(reply.residentHelpers, [zygote]);
    const seen = await events();
    assert.equal(seen.length, 5);
    const parents = seen.map((event) => event.ppid);
    // Run order: zygote, controller (bypassed), zygote, then the lanes in either order.
    assert.deepEqual(parents.slice(0, 3), [zygote, child.pid, zygote]);
    assert.deepEqual([...parents.slice(3)].sort(), [zygote, child.pid].sort());
    const bypassedLane = seen.slice(3).find((event) => event.ppid === child.pid);
    assert.equal(bypassedLane.active, 'survive');
    await command('close', {});
    child.disconnect();
    await exited;
    const [file] = await readdir(join(root, 'counters'));
    const counters = JSON.parse(await readFile(join(root, 'counters', file), 'utf8'));
    assert.equal(counters.forks, 3);
    assert.equal(counters.fallbacks, 0);
    assert.equal(counters.zygoteFailures, 0);
  },
);

// macOS: fork() does not copy V8's MAP_JIT code range and the child rebuilds it from
// the pages in use (zygote-fork.c). The child must run code the parent compiled,
// compile new code in the range and collect garbage; a wrong rebuild crashes it.
const jitChild = `
const addon = require(process.argv[1]);
if (process.argv[2]) require(process.argv[2]);
const compiled = Array.from({ length: 30 }, (_, k) =>
  new Function('n', 'let s = 0; for (let i = 0; i < n; i++) s += (i * ' + (k + 3) + ') % 7; return s;'));
for (const f of compiled) for (let i = 0; i < 200; i++) f(2000);
const expected = compiled.map((f) => f(2000));
const statuses = [];
const pages = [];
let left = 5;
(function next() {
  if (!left--) return console.log(JSON.stringify({ statuses, pages }));
  const pid = addon.fork();
  if (pid === 0) {
    if (compiled.some((f, i) => f(2000) !== expected[i])) addon._exitNow(3);
    for (let k = 0; k < 40; k++) {
      const g = new Function('n', 'let a = []; for (let i = 0; i < n; i++) a.push({ v: i + ' + k + ' }); return a.length;');
      for (let i = 0; i < 100; i++) if (g(300) !== 300) addon._exitNow(4);
    }
    addon._exitNow(0);
  }
  pages.push(addon.lastJitPages());
  (function wait() {
    const done = addon.waitpidNohang();
    if (!done) return setTimeout(wait, 2);
    statuses.push(done.signal ?? done.code);
    // Compile more in the parent, so a later fork finds new pages to copy.
    for (let i = 0; i < 300; i++) new Function('x', 'return x + ' + (left * 1000 + i))(1);
    next();
  })();
})();
`;
// A fork handler that maps memory in the child at the address of the code range when
// that is free. The system's malloc does so by itself, in about 1 process of 70.
const greedyForkHandler = `
#include <mach/mach.h>
#include <mach/mach_vm.h>
#include <pthread.h>
#include <sys/mman.h>
#include <unistd.h>
static mach_vm_address_t range;
static void Find(void) {
  mach_vm_address_t address = 0;
  range = 0;
  for (;;) {
    mach_vm_size_t size = 0;
    natural_t depth = 0;
    vm_region_submap_info_data_64_t info;
    mach_msg_type_number_t count = VM_REGION_SUBMAP_INFO_COUNT_64;
    if (mach_vm_region_recurse(mach_task_self(), &address, &size, &depth,
                               (vm_region_recurse_info_t)&info, &count) != KERN_SUCCESS)
      break;
    if (!info.is_submap && info.user_tag == 255 && info.protection == VM_PROT_ALL) range = address;
    address += size;
  }
  if (!range) write(2, "no code range\\n", 14);
}
static void Take(void) {
  mmap((void*)range, getpagesize(), PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANON, -1, 0);
  write(2, "handler ran\\n", 12);
}
// A Node-API module, because Node unloads any other library, handlers included.
void* napi_register_module_v1(void* env, void* exports) {
  (void)env;
  pthread_atfork(Find, NULL, Take);
  write(2, "handler ready\\n", 14);
  return exports;
}
`;
for (const { title, setting, greedy } of [
  { title: 'macOS fork does not copy the JIT code range' },
  { title: 'macOS fork keeps the JIT code range from other fork handlers', greedy: true },
  { title: 'macOS fork with OXIMUT_JIT_FORK=0 copies the JIT code range', setting: '0' },
]) {
  zygoteTest(title, { timeout: 60000 }, async (t) => {
    if (process.platform !== 'darwin' || process.arch !== 'arm64')
      return t.skip('Apple Silicon only');
    const env = { ...process.env };
    if (setting === undefined) delete env.OXIMUT_JIT_FORK;
    else env.OXIMUT_JIT_FORK = setting;
    const args = ['--single-threaded', '-e', jitChild, builtAddon];
    if (greedy) {
      const root = await mkdtemp(join(tmpdir(), 'oximut-fork-handler-'));
      t.after(() => rm(root, { recursive: true, force: true }));
      const library = join(root, 'handler.node');
      const built = spawnSync('cc', ['-bundle', '-x', 'c', '-o', library, '-'], {
        input: greedyForkHandler,
        encoding: 'utf8',
      });
      assert.equal(built.status, 0, built.stderr);
      args.push(library);
    }
    const result = spawnSync(process.execPath, args, { encoding: 'utf8', env, timeout: 30000 });
    assert.equal(result.signal ?? result.status, 0, `${result.signal} ${result.stderr}`);
    const { statuses, pages } = JSON.parse(result.stdout);
    assert.deepEqual(statuses, Array(5).fill(0), result.stderr);
    if (setting === '0') assert.deepEqual(pages, Array(5).fill(-1));
    else
      assert.ok(
        pages.every((count) => count > 0),
        `JIT pages ${pages}`,
      );
    // Every child ran the handler, and none was forked a second time.
    if (greedy) assert.equal(result.stderr, `handler ready\n${'handler ran\n'.repeat(5)}`);
  });
}
