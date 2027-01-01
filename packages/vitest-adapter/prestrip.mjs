// Preload of the controller (`node --import`): serves the adapter's TypeScript modules from the
// type-stripped copies the install step wrote (strip-adapter.mjs), so Node never loads its
// TypeScript stripper. That is a WebAssembly parser which stays resident for the life of the
// process: about 25 to 30 MiB of the controller (docs/macos-performance.md).
//
// A copy is used only while it was made from the source's exact bytes. It is plain JavaScript, so
// the copies that a release makes with one supported Node also serve the other. Anything else (no build,
// an edited source) falls through to Node's own stripping.
import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { registerHooks } from 'node:module';
import { fileURLToPath } from 'node:url';

const directory = new URL('./', import.meta.url).href;
const copies = new URL('./native/build/stripped/', import.meta.url);

/** The stripped copy of one adapter module, when it matches the source. */
function stripped(url) {
  const name = url.slice(directory.length);
  if (!url.startsWith(directory) || !name.endsWith('.ts') || name.includes('/')) return;
  let copy;
  try {
    copy = readFileSync(new URL(`${name}.js`, copies), 'utf8');
  } catch (error) {
    // Without a copy, Node strips the module itself. Anything else is a real failure.
    if (error?.code === 'ENOENT') return;
    throw error;
  }
  const digest = createHash('sha256').update(readFileSync(fileURLToPath(url))).digest('hex');
  if (copy.endsWith(`\n// source ${digest}\n`)) return copy;
}

registerHooks({
  load(url, context, nextLoad) {
    const source = stripped(url);
    if (source === undefined) return nextLoad(url, context);
    return { format: 'module', source, shortCircuit: true };
  },
});
