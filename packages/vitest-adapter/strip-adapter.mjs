// Install step: writes the type-stripped copy of every TypeScript module of the adapter to
// native/build/stripped/, for prestrip.mjs. Stripping replaces types with blanks, so lines and
// columns in stack traces are those of the source.
import { createHash } from 'node:crypto';
import { mkdirSync, readdirSync, readFileSync, renameSync, writeFileSync } from 'node:fs';
import { stripTypeScriptTypes } from 'node:module';

const adapter = new URL('./', import.meta.url);
const output = new URL('./native/build/stripped/', import.meta.url);
mkdirSync(output, { recursive: true });

for (const name of readdirSync(adapter)) {
  if (!name.endsWith('.ts')) continue;
  const bytes = readFileSync(new URL(name, adapter));
  const digest = createHash('sha256').update(bytes).digest('hex');
  const temporary = new URL(`.${name}.${process.pid}`, output);
  writeFileSync(
    temporary,
    `${stripTypeScriptTypes(bytes.toString('utf8'))}\n// source ${process.versions.node} ${digest}\n`,
  );
  renameSync(temporary, new URL(`${name}.js`, output));
}
