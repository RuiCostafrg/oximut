import assert from 'node:assert/strict';
import { execFile, fork, spawnSync } from 'node:child_process';
import { existsSync } from 'node:fs';
import { mkdir, mkdtemp, readdir, readFile, rm, symlink, writeFile } from 'node:fs/promises';
import { join, resolve } from 'node:path';
import test from 'node:test';

// Gated templates: a load-time mutant's worker forks from a process that ran the first
// selected test file with no mutant active, up to the mutated module and no further.
// Needs the real fork addon.
const repository = resolve(import.meta.dirname, '../../..');
const builtAddon = join(repository, 'packages/vitest-adapter/native/build/zygote-fork.node');
const required = process.env.OXIMUT_REQUIRE_ZYGOTE_ADDON === '1';

function addonProblem() {
  if (process.platform !== 'linux' && process.platform !== 'darwin')
    return `zygote workers need Linux or macOS, not ${process.platform}`;
  if (!existsSync(builtAddon))
    spawnSync('python3', [join(repository, 'scripts/build-zygote-addon.py')], { stdio: 'ignore' });
  return existsSync(builtAddon) ? undefined : 'the zygote addon could not be built';
}
const problem = addonProblem();
function zygoteTest(name, options, body) {
  const skip = problem && !required ? problem : false;
  test(name, { ...options, skip }, async (t) => {
    if (problem) assert.fail(problem);
    await body(t);
  });
}
void execFile;

const map = { version: 3, sources: ['subject.ts'], names: [], mappings: 'AAAA' };

/**
 * The module graph of a sample test file: `before.ts` (evaluated before the mutated module),
 * `subject.ts` (the mutated module: its `top` is read while it loads, `fn` when a test calls it)
 * and `after.ts` (evaluated after it). Every module appends one line to `events` when it is
 * evaluated, which the template guard would reject, so those runs turn it off.
 */
async function fixture(t, { sampleImports, extraFiles = {}, observe = true, hitSwitch = false, setup = false }) {
  await mkdir(join(repository, '.oximut'), { recursive: true });
  const root = await mkdtemp(join(repository, '.oximut/gate-'));
  await symlink(join(repository, 'node_modules'), join(root, 'node_modules'));
  t.after(() => rm(root, { recursive: true, force: true }));
  await mkdir(join(root, 'counters'));
  await writeFile(join(root, 'events'), '');
  const events = join(root, 'events');
  const log = (what) =>
    observe
      ? `import { appendFileSync as __append } from 'node:fs';
__append(${JSON.stringify(events)}, JSON.stringify({ what: ${JSON.stringify(what)}, pid: process.pid, active: process.env.OXIMUT_ACTIVE_MUTANT ?? null }) + '\\n');
`
      : '';
  const write = (name, content) => writeFile(join(root, name), content);
  await write(
    'vitest.config.mjs',
    `export default { test: { include: ['*.test.ts'], pool: 'forks'${setup ? ", setupFiles: ['./setup.ts']" : ''} } };`,
  );
  await write(
    'before.ts',
    `${log('before')}let n = 0;\nexport const bump = () => ++n;\nexport const before = 1;\n`,
  );
  await write('after.ts', `${log('after')}export const after = 1;\n`);
  await write('subject.ts', 'export const top = 1;\nexport function fn() { return 1; }\n');
  for (const [name, content] of Object.entries(extraFiles)) await write(name, content(log));
  if (setup) await write('setup.ts', `${log('setup')}export {};\n`);
  // The switch the instrumenter emits counts a hit each time the mutated branch is taken.
  const topSwitch = hitSwitch
    ? "(process.env.OXIMUT_ACTIVE_MUTANT === 'top' && (globalThis.__oximut_active__hit?.(), true))"
    : "process.env.OXIMUT_ACTIVE_MUTANT === 'top'";
  const code = `${log('subject')}const first = ${topSwitch};\nexport const top = ${topSwitch} || first ? 2 : 1;
export function fn() { return process.env.OXIMUT_ACTIVE_MUTANT === 'fn' ? 2 : 1; }`;
  const testFile = join(root, 'sample.test.ts');
  await write(
    'sample.test.ts',
    `import { test, expect } from 'vitest';
${log('sample')}${sampleImports}
test('top', () => expect(top).toBe(1));
test('fn', () => expect(fn()).toBe(1));
test('state', () => expect(bump()).toBe(1));
`,
  );
  const otherFile = join(root, 'other.test.ts');
  await write(
    'other.test.ts',
    `import { test, expect } from 'vitest';
${log('other')}import { before } from './before';
import { fn, top } from './subject';
test('other', () => expect(fn() + top + before).toBe(3));
`,
  );
  const job = (id, extra = {}) => ({
    resident: [{ id: '__resident__', file: join(root, 'subject.ts'), code, map }],
    protocol: 1,
    runId: 'gate',
    jobId: id,
    generation: 1,
    kind: 'mutant',
    root,
    config: join(root, 'vitest.config.mjs'),
    deadlineMs: 60000,
    mutation: { id, file: join(root, 'subject.ts'), code, map },
    selection: {
      mode: 'files',
      files: [testFile],
      selectedTests: 3,
      totalTests: 3,
      expectedSkipped: 0,
      reasons: [],
    },
    // A load-time mutant: never an ordinary template's, a gated one's when enough lanes share it.
    precollect: false,
    gate: true,
    gateMs: 5000,
    ...extra,
  });
  return { root, job, testFile, otherFile };
}

const defaultImports = `import { before } from './before';
import { top, fn } from './subject';
import { after } from './after';
import { bump } from './before';
void before; void after;`;

/** One controller, one initialize, then one batch of lanes through two slots. */
async function scenario(t, ids, options = {}) {
  const { environment = {}, selection, fixtureOptions = {}, observe = true, jobExtra = {} } = options;
  const { root, job, testFile, otherFile } = await fixture(t, {
    sampleImports: defaultImports,
    observe,
    ...fixtureOptions,
  });
  const files = selection === 'two' ? [testFile, otherFile] : [testFile];
  const chosen = {
    mode: 'files',
    files,
    selectedTests: files.length === 1 ? 3 : 4,
    totalTests: files.length === 1 ? 3 : 4,
    expectedSkipped: 0,
    reasons: [],
  };
  const env = { ...process.env };
  for (const name of Object.keys(env))
    if (name.startsWith('OXIMUT_ZYGOTE') || name.startsWith('OXIMUT_GATE')) delete env[name];
  Object.assign(env, {
    OXIMUT_ZYGOTE: '1',
    OXIMUT_PRECOLLECT_MIN_LANES: '1',
    OXIMUT_GATE_MIN_SAVING_MS: '0',
    OXIMUT_GATE_MIN_PREFIX_MS: '0',
    OXIMUT_ZYGOTE_COUNTERS_DIR: join(root, 'counters'),
    ...(observe ? { OXIMUT_ZYGOTE_PRECOLLECT_GUARD: 'off' } : {}),
    ...environment,
  });
  const child = fork(join(repository, 'packages/vitest-adapter/m2-worker.ts'), [], {
    stdio: ['ignore', 'pipe', 'pipe', 'ipc'],
    env,
  });
  let diagnostics = '';
  child.stderr.on('data', (data) => {
    diagnostics += data;
  });
  let sequence = 0;
  const exited = new Promise((done) => child.once('exit', done));
  t.after(async () => {
    child.kill('SIGKILL');
    await exited;
  });
  const command = (name, args) =>
    new Promise((resolveCommand, reject) => {
      const id = ++sequence;
      const timer = setTimeout(() => reject(new Error(`IPC deadline: ${diagnostics}`)), 90000);
      child.once('message', (reply) => {
        clearTimeout(timer);
        if (reply.id !== id || reply.error) reject(new Error(JSON.stringify(reply) + diagnostics));
        else resolveCommand(reply.result);
      });
      child.send({ protocol: 1, id, command: name, args });
    });
  await command('initialize', {
    ...job('init', { selection: undefined, precollect: undefined, gate: undefined }),
    kind: 'baseline',
    mutation: null,
  });
  const jobs = ids.map((id) => job(id, { selection: chosen, ...jobExtra }));
  const reply = await command('run', { request: { ...jobs[0], workers: 2, lanes: jobs } });
  await command('close', {});
  child.disconnect();
  await exited;
  const counterFiles = await readdir(join(root, 'counters'));
  const counters = counterFiles.length
    ? JSON.parse(await readFile(join(root, 'counters', counterFiles[0]), 'utf8'))
    : undefined;
  const events = (await readFile(join(root, 'events'), 'utf8'))
    .split('\n')
    .filter(Boolean)
    .map(JSON.parse);
  return {
    outcomes: reply.lanes.map((lane) => lane.outcome),
    ineligible: reply.precollectIneligible ?? [],
    counters,
    events,
    diagnostics,
  };
}

const count = (events, what) => events.filter((event) => event.what === what);

zygoteTest(
  'a gated template gives each load-time mutant its mutation and keeps the modules before the gate',
  { timeout: 240000 },
  async (t) => {
    const result = await scenario(t, ['top', 'fn', 'none', 'other']);
    // The mutant read while the module loads is killed, and the unmutated ones are not.
    assert.deepEqual(result.outcomes, ['failed', 'failed', 'passed', 'passed']);
    assert.equal(result.counters.templates, 1);
    assert.equal(result.counters.templated, 4);
    assert.equal(result.counters.zygoteFailures, 0);
    assert.equal(result.counters.fallbacks, 0);
    assert.deepEqual(result.ineligible, []);
    // What comes before the gate ran once, in the template, with no mutant: the four workers
    // reuse it. What comes after it, the mutated module included, ran in each worker.
    const before = count(result.events, 'before');
    assert.equal(before.length, 1);
    assert.equal(before[0].active, '');
    for (const what of ['subject', 'after', 'sample']) {
      const evaluations = count(result.events, what);
      assert.equal(evaluations.length, 4, what);
      assert.deepEqual(evaluations.map((event) => event.active).sort(), [
        'fn',
        'none',
        'other',
        'top',
      ]);
      assert.equal(new Set(evaluations.map((event) => event.pid)).size, 4);
      assert.ok(!evaluations.some((event) => event.pid === before[0].pid));
    }
  },
);

zygoteTest(
  'state evaluated before the gate is private to each worker, not shared between them',
  { timeout: 240000 },
  async (t) => {
    // `bump` counts in a module the template evaluated: each of the four workers must see its
    // own copy at 0, so each test of it passes.
    const result = await scenario(t, ['a', 'b', 'c', 'd']);
    assert.deepEqual(result.outcomes, ['passed', 'passed', 'passed', 'passed']);
    assert.equal(result.counters.templated, 4);
  },
);

zygoteTest(
  'later files still start from fresh modules, the mutated one included',
  { timeout: 240000 },
  async (t) => {
    const result = await scenario(t, ['top', 'none', 'fn'], { selection: 'two' });
    assert.deepEqual(result.outcomes, ['failed', 'passed', 'failed']);
    assert.equal(result.counters.templated, 3);
    // The template evaluated `before` for the first file; each worker evaluated it again for the
    // second, and the mutated module twice (once per file), each time with its own mutant.
    // A lane that fails in the first file does not import the second (only `none` does).
    assert.equal(count(result.events, 'before').length, 1 + 1);
    const subject = count(result.events, 'subject');
    assert.equal(subject.filter((event) => event.active === 'none').length, 2);
    assert.equal(subject.filter((event) => event.active === 'top').length, 1);
    assert.equal(subject.filter((event) => event.active === 'fn').length, 1);
  },
);

zygoteTest(
  'a template whose collect left a timer behind is dropped and its mutants run as before',
  { timeout: 240000 },
  async (t) => {
    const result = await scenario(t, ['top', 'none', 'fn'], {
      observe: false,
      fixtureOptions: {
        extraFiles: {
          'before.ts': () =>
            `let n = 0;\nexport const bump = () => ++n;\nexport const before = 1;\nsetInterval(() => {}, 100000).unref();\n`,
        },
      },
    });
    assert.deepEqual(result.outcomes, ['failed', 'passed', 'failed']);
    assert.equal(result.counters.templated ?? 0, 0);
    assert.equal(result.ineligible.length, 1);
    assert.deepEqual(result.ineligible[0].reasons.timers, ['setInterval']);
  },
);

zygoteTest(
  'a template whose collect never reaches the mutated module is dropped',
  { timeout: 240000 },
  async (t) => {
    const result = await scenario(t, ['top', 'none', 'fn'], {
      observe: false,
      fixtureOptions: {
        // The file imports the module only in a test, so its load is not in the collect.
        sampleImports: `import { before } from './before';
import { bump } from './before';
const loaded = () => import('./subject');
const top = 1; const fn = () => 1; void before; void loaded;`,
      },
    });
    assert.deepEqual(result.outcomes, ['passed', 'passed', 'passed']);
    assert.equal(result.counters.templated ?? 0, 0);
    assert.equal(result.ineligible.length, 1);
    assert.match(result.ineligible[0].reasons.gate[0], /never reached/);
  },
);

zygoteTest(
  'a collect that was loading another module at the gate is dropped',
  { timeout: 240000 },
  async (t) => {
    // The test file starts two imports at once: the sibling's chain is not the mutated
    // module's, so what was evaluated so far depends on timing and is not kept.
    const result = await scenario(t, ['top', 'none', 'fn'], {
      observe: false,
      fixtureOptions: {
        // `after` is still loading (a top-level await) when the other import reaches `subject`.
        extraFiles: {
          'after.ts': () =>
            `await new Promise((done) => setTimeout(done, 300));\nexport const after = 1;\n`,
        },
        sampleImports: `import { before } from './before';
import { bump } from './before';
const [, { top, fn }] = await Promise.all([import('./after'), import('./subject')]);
void before;`,
      },
    });
    assert.deepEqual(result.outcomes, ['failed', 'passed', 'failed']);
    assert.equal(result.counters.templated ?? 0, 0);
    assert.equal(result.ineligible.length, 1);
    assert.ok(result.ineligible[0].reasons.gate?.[0], JSON.stringify(result.ineligible));
  },
);

zygoteTest(
  'a completed module that imported one still evaluating is not kept',
  { timeout: 240000 },
  async (t) => {
    // `mid` imports `before`, which imports `mid` back (an import cycle) and completes with
    // `mid`'s half-built exports; `mid` is evaluated again in each worker, so what `before`
    // holds would be a module nobody fills in.
    const result = await scenario(t, ['top', 'none', 'fn'], {
      observe: false,
      fixtureOptions: {
        extraFiles: {
          'mid.ts': () =>
            `import { before } from './before';\nexport { top, fn } from './subject';\nexport { bump } from './before';\nexport const mid = before;\n`,
          'before.ts': () =>
            `import * as mid from './mid';\nlet n = 0;\nexport const bump = () => ++n;\nexport const before = typeof mid;\n`,
        },
        sampleImports: `import { top, fn, bump } from './mid';`,
      },
    });
    assert.deepEqual(result.outcomes, ['failed', 'passed', 'failed']);
    assert.equal(result.counters.templated ?? 0, 0);
    assert.equal(result.ineligible.length, 1);
    assert.match(result.ineligible[0].reasons.gate?.[0] ?? '', /was evaluated while/);
  },
);

zygoteTest(
  'an importer that imports dynamically could catch the gate, so the template is dropped',
  { timeout: 240000 },
  async (t) => {
    // `mid` loads the mutated module with a caught dynamic import: a fresh run never sees
    // the stop, so the handler would run in the template only.
    const result = await scenario(t, ['top', 'none', 'fn'], {
      observe: false,
      fixtureOptions: {
        extraFiles: {
          'mid.ts': () =>
            `export let caught = false;\nconst m = await import('./subject').catch(() => { caught = true; return { top: 1, fn: () => 1 }; });\nexport const { top, fn } = m;\n`,
        },
        sampleImports: `import { top, fn } from './mid';\nimport { bump } from './before';`,
      },
    });
    assert.deepEqual(result.outcomes, ['failed', 'passed', 'failed']);
    assert.equal(result.counters.templated ?? 0, 0);
    assert.match(result.ineligible[0].reasons.gate?.[0] ?? '', /imports dynamically/);
  },
);

zygoteTest(
  'a template with too little before the gate is dropped',
  { timeout: 240000 },
  async (t) => {
    const result = await scenario(t, ['top', 'none', 'fn'], {
      environment: { OXIMUT_GATE_MIN_PREFIX_MS: '100000' },
    });
    assert.deepEqual(result.outcomes, ['failed', 'passed', 'failed']);
    assert.equal(result.counters.templated ?? 0, 0);
    assert.match(result.ineligible[0].reasons.gate?.[0] ?? '', /evaluated before the module/);
  },
);

zygoteTest(
  'a worker counts the hits of its mutant from zero, as on the ordinary path',
  { timeout: 240000 },
  async (t) => {
    // `top` is taken twice while the module loads. A limit of two lets it through, a limit of one
    // stops it: the counter is the worker's own, started after the template's collect.
    const run = (limit) =>
      scenario(t, ['top', 'none', 'fn'], {
        jobExtra: { hitLimit: limit },
        fixtureOptions: { hitSwitch: true },
      });
    const twice = await run(2);
    assert.deepEqual(twice.outcomes, ['failed', 'passed', 'failed']);
    assert.equal(twice.counters.templated, 3);
    const once = await run(1);
    assert.deepEqual(once.outcomes, ['timeout', 'passed', 'failed']);
    assert.equal(once.counters.templated, 3);
  },
);

zygoteTest(
  'setup files run in the template and again in each worker, as for a precollected template',
  { timeout: 240000 },
  async (t) => {
    const result = await scenario(t, ['top', 'none', 'fn'], { fixtureOptions: { setup: true } });
    assert.deepEqual(result.outcomes, ['failed', 'passed', 'failed']);
    assert.equal(result.counters.templated, 3);
    const setup = count(result.events, 'setup');
    assert.equal(setup.length, 1 + 3);
    assert.ok(!setup[0].active);
  },
);

zygoteTest(
  'lanes that save less than a template costs build none',
  { timeout: 240000 },
  async (t) => {
    const result = await scenario(t, ['top', 'none', 'fn'], {
      environment: { OXIMUT_GATE_MIN_SAVING_MS: '1000000' },
    });
    assert.deepEqual(result.outcomes, ['failed', 'passed', 'failed']);
    assert.equal(result.counters.templates, undefined);
  },
);
