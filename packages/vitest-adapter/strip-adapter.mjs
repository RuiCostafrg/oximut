// Install step: writes the type-stripped copy of every TypeScript module of the adapter to
// native/build/stripped/, for prestrip.mjs. Stripping replaces types with blanks, so lines and
// columns in stack traces are those of the source.
import { createHash } from 'node:crypto';
import { mkdirSync, readdirSync, readFileSync, renameSync, rmSync, writeFileSync } from 'node:fs';
import { stripTypeScriptTypes } from 'node:module';

const adapter = new URL('./', import.meta.url);
const output = new URL('./native/build/stripped/', import.meta.url);
mkdirSync(output, { recursive: true });

let written = 0;
let failed = 0;
for (const name of readdirSync(adapter)) {
  if (!name.endsWith('.ts')) continue;
  const temporary = new URL(`.${name}.${process.pid}`, output);
  try {
    const bytes = readFileSync(new URL(name, adapter));
    const digest = createHash('sha256').update(bytes).digest('hex');
    writeFileSync(
      temporary,
      `${stripTypeScriptTypes(bytes.toString('utf8'))}\n// source ${process.versions.node} ${digest}\n`,
    );
    renameSync(temporary, new URL(`${name}.js`, output));
    written += 1;
  } catch (error) {
    rmSync(temporary, { force: true });
    failed += 1;
    console.error(`strip-adapter: skipped ${name}: ${error?.message ?? error}`);
  }
}
// A copy is optional per module: prestrip.mjs lets Node strip whatever is missing.
if (written === 0 && failed > 0) process.exitCode = 1;
