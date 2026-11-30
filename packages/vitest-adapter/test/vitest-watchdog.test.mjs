import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { mkdtemp, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import test from 'node:test';

const module = join(import.meta.dirname, '../vitest-watchdog.cjs');

// The patch is process-wide, so each case runs in a process of its own.
async function inFreshProcess(body) {
  const directory = await mkdtemp(join(tmpdir(), 'oximut-watchdog-'));
  try {
    const script = join(directory, 'case.mjs');
    await writeFile(
      script,
      `import { fork } from 'node:child_process';
import { createRequire } from 'node:module';
const { install } = createRequire(import.meta.url)(${JSON.stringify(module)});
install();
install();
${body}`,
    );
    const result = spawnSync(process.execPath, [script], { encoding: 'utf8', timeout: 30000 });
    assert.equal(result.status, 0, result.stderr + result.stdout);
    return result.stdout;
  } finally {
    await rm(directory, { recursive: true, force: true });
  }
}

test('Vitest watchdog fork is answered by an inert stand-in and starts no process', async () => {
  const output = await inFreshProcess(`
// The file does not exist: a real fork would fail or start a process.
const child = fork('/project/node_modules/vitest/dist/workers/watchdog.js', [], { stdio: 'ignore' });
const events = [];
child.on('error', () => events.push('error'));
child.once('exit', () => events.push('exit'));
child.unref();
child.channel?.unref();
console.log(JSON.stringify({
  connected: child.connected,
  pid: child.pid ?? null,
  sent: child.send({ type: 'watch', pid: 1 }),
}));
child.disconnect();
await new Promise((resolve) => setTimeout(resolve, 100));
console.log(JSON.stringify(events));`);
  const [state, events] = output.trim().split('\n').map(JSON.parse);
  assert.deepEqual(state, { connected: false, pid: null, sent: false });
  assert.deepEqual(events, []);
});

test('every other fork still starts a real process', async () => {
  const output = await inFreshProcess(`
import { writeFileSync } from 'node:fs';
import { join, dirname } from 'node:path';
import { fileURLToPath } from 'node:url';
const target = join(dirname(fileURLToPath(import.meta.url)), 'child.mjs');
writeFileSync(target, "process.send({ pid: process.pid }); process.disconnect();");
const child = fork(target, [], { stdio: 'ignore' });
const message = await new Promise((resolve) => child.once('message', resolve));
console.log(JSON.stringify({ real: message.pid === child.pid && child.pid !== process.pid }));`);
  assert.deepEqual(JSON.parse(output.trim()), { real: true });
});
