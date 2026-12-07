import assert from 'node:assert/strict';
import { execFile } from 'node:child_process';
import { copyFile, mkdtemp, readFile, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import test from 'node:test';
import { pathToFileURL } from 'node:url';
import { promisify } from 'node:util';

const run = promisify(execFile);

// Prints the module's export and whether Node had to load its TypeScript stripper.
const main = `
const { answer } = await import('./answer.ts');
const stripper = process.moduleLoadList.some((name) => name.includes('amaro'));
console.log(JSON.stringify({ answer, stripper }));
`;

test('the controller runs the stripped copies and never a stale one', async (t) => {
  // A space and a '#' in the path: the preload is named by URL.
  const directory = await mkdtemp(join(tmpdir(), 'oximut prestrip #-'));
  t.after(() => rm(directory, { recursive: true, force: true }));
  for (const name of ['prestrip.mjs', 'strip-adapter.mjs'])
    await copyFile(new URL(`../${name}`, import.meta.url), join(directory, name));
  await writeFile(join(directory, 'answer.ts'), 'export const answer: number = 42;\n');
  await writeFile(join(directory, 'main.mjs'), main);
  const load = async () => {
    const preload = pathToFileURL(join(directory, 'prestrip.mjs')).href;
    const { stdout } = await run(process.execPath, [
      `--import=${preload}`,
      join(directory, 'main.mjs'),
    ]);
    return JSON.parse(stdout);
  };

  assert.deepEqual(await load(), { answer: 42, stripper: true }, 'no copies yet');
  await run(process.execPath, ['--no-warnings', join(directory, 'strip-adapter.mjs')]);
  assert.deepEqual(await load(), { answer: 42, stripper: false });
  await writeFile(join(directory, 'answer.ts'), 'export const answer: number = 43;\n');
  assert.deepEqual(await load(), { answer: 43, stripper: true }, 'the copy is out of date');
  await run(process.execPath, ['--no-warnings', join(directory, 'strip-adapter.mjs')]);
  assert.deepEqual(await load(), { answer: 43, stripper: false }, 'a fresh copy again');
  const copy = join(directory, 'native', 'build', 'stripped', 'answer.ts.js');
  await writeFile(
    copy,
    (await readFile(copy, 'utf8')).replace(/\n\/\/ source [^\n]*\n$/, '\n// source 0.0.0 other\n'),
  );
  assert.deepEqual(await load(), { answer: 43, stripper: true }, 'the copy was made by another Node');
});
