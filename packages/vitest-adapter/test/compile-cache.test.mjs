import assert from 'node:assert/strict';
import { fork } from 'node:child_process';
import { once } from 'node:events';
import { mkdir, mkdtemp, readdir, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import test from 'node:test';

const preload = resolve(import.meta.dirname, '../compile-cache.cjs');

/** Fork `entry` with the preload, optionally send Vitest's stop, then SIGTERM it. */
async function run(t, entry, stop) {
  const root = await mkdtemp(join(tmpdir(), 'oximut-compile-cache-'));
  t.after(() => rm(root, { recursive: true, force: true }));
  const cache = join(root, 'cache');
  const script = join(root, entry);
  await mkdir(resolve(script, '..'), { recursive: true });
  // Listeners run in registration order, so this acknowledgement follows the
  // preload's synchronous flush. Then idle like a worker until signalled.
  await writeFile(
    script,
    `require('node:assert');
process.on('message', (message) => { if (message?.type === 'stop') process.send('stopped'); });
process.send('ready'); setInterval(() => {}, 1000);`,
  );
  const child = fork(script, [], {
    execArgv: ['--require', preload],
    env: { ...process.env, NODE_COMPILE_CACHE: cache },
    stdio: ['ignore', 'ignore', 'ignore', 'ipc'],
  });
  const exited = once(child, 'exit');
  const failed = once(child, 'error');
  t.after(async () => {
    // A child that never spawned has no pid and emits 'error', not 'exit'.
    if (child.pid !== undefined && child.exitCode === null && child.signalCode === null)
      child.kill('SIGKILL');
    await Promise.race([exited, failed]);
  });
  /** The next message, failing on child errors, early exit or a timeout. */
  const next = (expected) =>
    Promise.race([
      once(child, 'message', { signal: AbortSignal.timeout(10000) }).then(([message]) => {
        assert.equal(message, expected);
      }),
      exited.then(([code, signal]) => {
        throw new Error(`child exited before ${expected} (${code}, ${signal})`);
      }),
      // A fork that cannot start emits 'error' and may never emit 'exit'.
      failed.then(([error]) => {
        throw error;
      }),
    ]);
  await next('ready');
  if (stop) {
    const stopped = next('stopped');
    child.send({ type: 'stop', __vitest_worker_request__: true });
    await stopped;
  }
  child.kill('SIGTERM');
  await exited;
  // Node creates the versioned directory at startup; entries are files.
  const entries = await readdir(cache, { recursive: true, withFileTypes: true }).catch(() => []);
  return entries.filter((entry) => entry.isFile()).length;
}

test('Vitest fork workers flush the compile cache on the stop request', {
  timeout: 30000,
}, async (t) => {
  assert.ok((await run(t, 'node_modules/vitest/dist/workers/forks.js', true)) > 0);
});

test('without the stop request a signalled fork writes no cache', { timeout: 30000 }, async (t) => {
  assert.equal(await run(t, 'node_modules/vitest/dist/workers/forks.js', false), 0);
});

test('other processes inheriting the preload never listen or flush', {
  timeout: 30000,
}, async (t) => {
  assert.equal(await run(t, 'user/child.js', true), 0);
});

test('a start request sent while the fork worker still loads reaches it', {
  timeout: 30000,
}, async (t) => {
  const root = await mkdtemp(join(tmpdir(), 'oximut-compile-cache-'));
  t.after(() => rm(root, { recursive: true, force: true }));
  const script = join(root, 'node_modules/vitest/dist/workers/forks.js');
  await mkdir(resolve(script, '..'), { recursive: true });
  // Like Vitest's own entry point: it listens only after its imports, here a slow one.
  await writeFile(
    script,
    `setTimeout(() => {
  process.on('message', (message) => process.send(message.type));
}, 500);`,
  );
  const child = fork(script, [], {
    execArgv: ['--require', preload],
    env: { ...process.env, NODE_COMPILE_CACHE: join(root, 'cache') },
    stdio: ['ignore', 'ignore', 'ignore', 'ipc'],
  });
  const exited = once(child, 'exit');
  t.after(async () => {
    child.kill('SIGKILL');
    await exited;
  });
  child.send({ type: 'start', __vitest_worker_request__: true });
  const [reply] = await once(child, 'message', { signal: AbortSignal.timeout(10000) });
  assert.equal(reply, 'start');
});
