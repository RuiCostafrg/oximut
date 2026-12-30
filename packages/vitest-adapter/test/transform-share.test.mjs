import assert from 'node:assert/strict';
import { mkdtemp, readFile, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import test from 'node:test';

import { DiskVersions } from '../disk-versions.ts';
import { fingerprint, TransformShare } from '../transform-share.ts';

const environment = { name: 'node' };
const root = '/repo';
const subject = '/repo/src/a.ts';

function lane(share, options = {}) {
  const { ns = 'lane', prefixes = [root], produce } = options;
  const calls = [];
  const service = {
    async fetch(url, importer, env, makeTmpCopies, opts) {
      calls.push({ url, importer, env, makeTmpCopies, options: opts });
      if (produce) return produce(calls.length);
      return {
        id: subject,
        file: subject,
        url,
        invalidate: false,
        code: 'shared',
        ...options.result,
      };
    },
  };
  share.wrap(service, ns, prefixes);
  return { service, calls };
}

test('one transform serves three concurrent lanes', async () => {
  const share = new TransformShare();
  const lanes = [lane(share), lane(share), lane(share)];
  const results = await Promise.all(
    lanes.map((candidate) => candidate.service.fetch('/src/a.ts', undefined, environment, true)),
  );
  assert.equal(
    lanes.reduce((total, candidate) => total + candidate.calls.length, 0),
    1,
  );
  assert.deepEqual(share.stats, { hits: 2, misses: 1, bypasses: 0 });
  assert.equal(new Set(results).size, 3);
  for (const result of results) assert.equal(result.file, subject);
});

test('only plain requests are shared', async () => {
  const share = new TransformShare();
  const first = lane(share);
  await first.service.fetch('/src/a.ts', undefined, environment, true);
  await first.service.fetch('/src/a.ts', undefined, environment, true, { cached: true });
  await first.service.fetch('/src/a.ts', undefined, environment, true, {
    cached: false,
    other: true,
  });
  assert.equal(first.calls.length, 3);
  assert.deepEqual(share.stats, { hits: 0, misses: 1, bypasses: 2 });
  // A different offset is a different transform request, not a bypass.
  const second = lane(share);
  await second.service.fetch('/src/a.ts', undefined, environment, true, { startOffset: 5 });
  assert.equal(second.calls.length, 1);
  assert.equal(share.stats.misses, 2);
});

test('a failed computation is not shared and waiters fall back', async () => {
  const share = new TransformShare();
  const failing = lane(share, { produce: () => Promise.reject(new Error('boom')) });
  const healthy = lane(share);
  const [failed, ok] = await Promise.allSettled([
    failing.service.fetch('/src/a.ts', undefined, environment, true),
    healthy.service.fetch('/src/a.ts', undefined, environment, true),
  ]);
  assert.equal(failed.status, 'rejected');
  assert.match(String(failed.reason.message), /boom/);
  assert.equal(ok.status, 'fulfilled');
  assert.equal(ok.value.file, subject);
  assert.equal(healthy.calls.length, 1);
  assert.deepEqual(share.stats, { hits: 0, misses: 1, bypasses: 1 });
  // The rejected entry is gone: the next lane transforms for itself, and that
  // successful retry is what lanes after it are served.
  const later = lane(share);
  const after = lane(share);
  await later.service.fetch('/src/a.ts', undefined, environment, true);
  assert.equal(later.calls.length, 1);
  const hit = await after.service.fetch('/src/a.ts', undefined, environment, true);
  assert.equal(after.calls.length, 0);
  assert.equal(hit.file, subject);
  assert.equal(share.stats.hits, 1);
});

test('a hit whose tmp copy disappeared is refetched', async (t) => {
  const directory = await mkdtemp(join(tmpdir(), 'transform-share-'));
  t.after(() => rm(directory, { recursive: true, force: true }));
  const tmp = join(directory, 'a.js');
  await writeFile(tmp, 'export {}');
  const produce = () => ({ id: tmp, file: tmp, tmp, invalidate: false });
  const share = new TransformShare();
  const first = lane(share, { prefixes: [directory], produce });
  const second = lane(share, { prefixes: [directory], produce });
  await first.service.fetch(tmp, undefined, environment, true);
  await rm(tmp);
  const result = await second.service.fetch(tmp, undefined, environment, true);
  assert.equal(second.calls.length, 1);
  assert.equal(result.tmp, tmp);
  assert.equal(share.stats.hits, 0);
  assert.equal(share.stats.bypasses, 1);
});

// A lane with a server of its own, which keeps a module until it is told that the file changed.
function server(versions, share, file) {
  const plugin = versions.plugin();
  let kept;
  const env = {
    name: 'node',
    moduleGraph: {
      onFileChange(changed) {
        assert.equal(changed, file);
        kept = undefined;
      },
    },
  };
  const service = {
    loads: 0,
    async fetch(url) {
      if (!kept) {
        plugin.load.handler.call({ environment: env }, file);
        kept = await readFile(file, 'utf8');
        service.loads++;
      }
      return { id: file, file, url, invalidate: true, code: kept };
    },
  };
  versions.refresh(service);
  share?.wrap(service, 'lane', [dirname(file)]);
  return {
    service,
    async code(options) {
      const result = await service.fetch('/a.js', undefined, env, false, options);
      assert.equal(result.invalidate, false, 'a worker never evaluates a module again');
      return result.code;
    },
  };
}

test('a file that changed on disk is loaded again, by every lane', async (t) => {
  const directory = await mkdtemp(join(tmpdir(), 'transform-share-'));
  t.after(() => rm(directory, { recursive: true, force: true }));
  const file = join(directory, 'a.js');
  const versions = new DiskVersions();
  const share = new TransformShare(versions);
  const first = server(versions, share, file);
  const second = server(versions, share, file);
  const loads = () => [first.service.loads, second.service.loads];
  await writeFile(file, 'one');
  assert.deepEqual([await first.code(), await second.code()], ['one', 'one']);
  assert.deepEqual(loads(), [1, 0]);
  // A `cached` request bypasses the share, so both servers hold the old module.
  assert.equal(await second.code({ cached: true }), 'one');
  assert.deepEqual(loads(), [1, 1]);
  await writeFile(file, 'two');
  assert.deepEqual([await first.code(), await second.code()], ['two', 'two']);
  assert.deepEqual([await first.code(), await second.code()], ['two', 'two']);
  const settled = loads();
  assert.deepEqual([await first.code(), await second.code()], ['two', 'two']);
  assert.deepEqual(loads(), settled, 'an unchanged file is not loaded again');
  await rm(file);
  await assert.rejects(first.code(), { code: 'ENOENT' });
});

test('a changed file is noticed without sharing, except for a module already evaluated', async (t) => {
  const directory = await mkdtemp(join(tmpdir(), 'transform-share-'));
  t.after(() => rm(directory, { recursive: true, force: true }));
  const file = join(directory, 'a.js');
  const only = server(new DiskVersions(), undefined, file);
  await writeFile(file, 'one');
  assert.equal(await only.code(), 'one');
  await writeFile(file, 'two');
  assert.equal(await only.code({ cached: true }), 'one');
  assert.equal(await only.code(), 'two');
});

test('clear during an in-flight computation does not repopulate the new map', async () => {
  const share = new TransformShare();
  let release;
  const gate = new Promise((resolve) => {
    release = resolve;
  });
  const first = lane(share, {
    produce: async () => {
      await gate;
      return { id: subject, file: subject, invalidate: false };
    },
  });
  const second = lane(share);
  const pending = first.service.fetch('/src/a.ts', undefined, environment, true);
  assert.equal(share.generation, 0);
  share.clear();
  assert.equal(share.generation, 1);
  release();
  await pending;
  await second.service.fetch('/src/a.ts', undefined, environment, true);
  assert.equal(first.calls.length, 1);
  assert.equal(second.calls.length, 1);
  assert.equal(share.stats.hits, 0);
});

test('results another lane cannot use are not stored', async () => {
  const cases = [
    [
      'externalized',
      () => ({
        id: subject,
        file: subject,
        externalize: '/repo/node_modules/x.js',
        type: 'module',
      }),
    ],
    ['cache sentinel', () => ({ id: subject, file: subject, cache: true })],
    ['virtual file', () => ({ id: 'virtual:thing', file: 'virtual:thing' })],
    ['outside the prefixes', () => ({ id: '/elsewhere/a.ts', file: '/elsewhere/a.ts' })],
    [
      'inside node_modules',
      () => ({ id: '/repo/node_modules/x/a.js', file: '/repo/node_modules/x/a.js' }),
    ],
    ['a relative file', () => ({ id: 'a.ts', file: 'a.ts' })],
  ];
  for (const [label, produce] of cases) {
    const share = new TransformShare();
    const first = lane(share, { produce });
    const second = lane(share, { produce });
    await first.service.fetch('/src/a.ts', undefined, environment, true);
    await second.service.fetch('/src/a.ts', undefined, environment, true);
    assert.equal(second.calls.length, 1, label);
    assert.equal(share.stats.hits, 0, label);
    assert.equal(share.stats.misses, 2, label);
  }
});

test('a hit is a shallow copy of the stored result', async () => {
  const share = new TransformShare();
  const first = lane(share);
  const second = lane(share);
  const third = lane(share);
  const miss = await first.service.fetch('/src/a.ts', undefined, environment, true);
  // The lane that computed the result gets a detached copy as well.
  miss.code = 'mutated by the first lane';
  const one = await second.service.fetch('/src/a.ts', undefined, environment, true);
  const two = await third.service.fetch('/src/a.ts', undefined, environment, true);
  assert.notEqual(one, two);
  one.code = 'mutated';
  one.file = '/tmp/elsewhere.ts';
  const again = await second.service.fetch('/src/a.ts', undefined, environment, true);
  assert.equal(again.code, 'shared');
  assert.equal(again.file, subject);
});

test('different fingerprints never share', async () => {
  const share = new TransformShare();
  const first = lane(share, { ns: 'one' });
  const second = lane(share, { ns: 'two' });
  await first.service.fetch('/src/a.ts', undefined, environment, true);
  await second.service.fetch('/src/a.ts', undefined, environment, true);
  assert.equal(first.calls.length, 1);
  assert.equal(second.calls.length, 1);
  assert.equal(share.stats.hits, 0);
});

test('wrapping a service twice throws', () => {
  const share = new TransformShare();
  const { service } = lane(share);
  assert.throws(() => share.wrap(service, 'lane', [root]), /already wrapped/);
});

function project() {
  return {
    vite: {
      config: {
        root,
        cacheDir: '/repo/node_modules/.vite/vitest/one',
        webSocketToken: 'token-one',
        plugins: [{ name: 'count' }],
        resolve: { alias: { '@': '/repo/src' } },
        test: {
          name: 'oximut-lane-0',
          env: {},
          pool: { name: 'oximut-lane-forks' },
          runner: '/repo/lane-runner.mjs',
          sequence: { seed: 1, hooks: 'stack' },
          cache: { dir: '/repo/.cache/one' },
        },
        inlineConfig: {
          test: {
            name: 'oximut-lane-0',
            pool: { name: 'oximut-lane-forks' },
            runner: '/repo/lane-runner.mjs',
          },
        },
      },
    },
    config: {
      name: 'oximut-lane-0',
      env: { OXIMUT_ACTIVE_MUTANT: undefined },
      pool: { name: 'oximut-lane-forks' },
      runner: '/repo/lane-runner.mjs',
      execArgv: ['--require', '/repo/compile-cache.cjs'],
      sequence: { seed: 2, hooks: 'stack' },
      cache: { dir: '/repo/.cache/one' },
      testTimeout: 300,
    },
  };
}

test('fingerprints ignore only runtime identity and storage locations', () => {
  const first = project();
  const second = project();
  second.vite.config.test.name = 'oximut-lane-1';
  second.vite.config.test.env = { OXIMUT_ACTIVE_MUTANT: 'm2' };
  second.vite.config.test.pool = {};
  second.vite.config.test.runner = '/repo/other-runner.mjs';
  second.vite.config.inlineConfig.test.name = 'oximut-lane-1';
  second.vite.config.cacheDir = '/repo/node_modules/.vite/vitest/two';
  second.vite.config.webSocketToken = 'token-two';
  second.vite.config.test.sequence.seed = 3;
  second.vite.config.test.cache.dir = '/repo/.cache/two';
  second.config.name = 'oximut-lane-1';
  second.config.env = { OXIMUT_ACTIVE_MUTANT: 'm2' };
  second.config.pool = {};
  second.config.runner = '/repo/other-runner.mjs';
  second.config.execArgv = [];
  second.config.sequence.seed = 4;
  second.config.cache.dir = '/repo/.cache/two';
  assert.equal(fingerprint(first), fingerprint(second));
});

test('fingerprints change with anything that shapes transformed output', () => {
  const base = project();
  const plugin = project();
  plugin.vite.config.plugins = [{ name: 'different' }];
  assert.notEqual(fingerprint(base), fingerprint(plugin));
  // Same plugin name, different transform behavior or options.
  const left = project();
  const right = project();
  left.vite.config.plugins = [{ name: 'count', transform: (source) => `${source}a` }];
  right.vite.config.plugins = [{ name: 'count', transform: (source) => `${source}b` }];
  assert.notEqual(fingerprint(left), fingerprint(right));
  const options = project();
  options.vite.config.plugins = [{ name: 'count', options: { mode: 'strict' } }];
  assert.notEqual(fingerprint(base), fingerprint(options));
  const alias = project();
  alias.vite.config.resolve.alias = { '@': '/repo/other' };
  assert.notEqual(fingerprint(base), fingerprint(alias));
  assert.notEqual(
    fingerprint(base),
    fingerprint({ ...base, config: { ...base.config, testTimeout: 301 } }),
  );
});

test('cyclic and unserializable configs cannot crash the fingerprint', () => {
  const cyclic = project();
  cyclic.config.self = cyclic.config;
  cyclic.vite.config.cycle = cyclic.vite.config;
  const digest = fingerprint(cyclic);
  assert.match(digest, /^[a-f0-9]{64}$/);
});

test('a config too deep to fingerprint is refused, not truncated', () => {
  const deep = project();
  let node = deep.vite.config;
  for (let level = 0; level < 100; level++) {
    node.next = { level };
    node = node.next;
  }
  assert.throws(() => fingerprint(deep), /too deep/);
});

test('a config that repeats its objects too often is refused, not walked for minutes', () => {
  const wide = project();
  let node = { leaf: true };
  for (let level = 0; level < 35; level++) node = { left: node, right: node };
  wide.vite.config.plugins = [node];
  assert.throws(() => fingerprint(wide), /too large/);
});

test('values JSON cannot tell apart have their own fingerprints', () => {
  const digest = (value) => {
    const candidate = project();
    candidate.vite.config.plugins = [{ name: 'p', options: { value } }];
    return fingerprint(candidate);
  };
  const values = [null, NaN, Infinity, -Infinity, {}, new Date(1), new Date(2)];
  values.push(new URL('file:///a'), new URL('file:///b'));
  assert.equal(new Set(values.map(digest)).size, values.length);
});

test('no result asks a lane to evaluate a module again', async () => {
  const share = new TransformShare();
  const fresh = { result: { invalidate: true } };
  const [first, second] = [lane(share, fresh), lane(share, fresh)];
  const fetch = ({ service }, options) =>
    service.fetch('/src/a.ts', undefined, environment, true, options);
  assert.equal((await fetch(first)).invalidate, false);
  // A hit: the second lane's server never transforms the module, so it would report one
  // the worker already evaluated as new.
  assert.equal((await fetch(second)).invalidate, false);
  assert.equal(second.calls.length, 0);
  const again = await fetch(second, { cached: true });
  assert.equal(second.calls.length, 1);
  assert.equal(again.invalidate, false);
  assert.equal(again.code, 'shared');
});
