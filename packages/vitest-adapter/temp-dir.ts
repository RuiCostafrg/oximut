import { tmpdir } from 'node:os';
import { join } from 'node:path';
import type { Vitest } from 'vitest/node';

/**
 * Where this adapter keeps temporary files: the slot's own directory, which the CLI removes once
 * the slot's processes are gone. A controller killed in the middle of a job (Ctrl-C, a deadline)
 * runs no cleanup of its own. Without the CLI it is the system's directory.
 */
export function temporaryRoot(): string {
  return process.env.OXIMUT_TEMP_DIR || tmpdir();
}

type Owner = { _transformService?: { tmpProjectDir?: unknown } };

let instances = 0;

/**
 * Moves the module copies Vitest 5.1.2 writes for its forks into `temporaryRoot()`. Call it right
 * after `createVitest`, before anything is transformed. Vitest has no option for it, and changing
 * TMPDIR instead would also change it for the user's config and tests.
 */
export function ownTemporaryFiles(vitest: Vitest): void {
  if (!process.env.OXIMUT_TEMP_DIR) return;
  const base = join(temporaryRoot(), `vitest-${process.pid}-${instances++}`);
  const move = (owner: object, field: string, directory: string) => {
    const service = (owner as Owner)._transformService;
    // Another layout: leave Vitest's own directory alone.
    if (typeof Reflect.get(owner, field) !== 'string' || typeof service?.tmpProjectDir !== 'string')
      return;
    Reflect.set(owner, field, directory);
    service.tmpProjectDir = directory;
  };
  move(vitest, '_tmpDir', join(base, 'root'));
  vitest.projects.forEach((project, index) => {
    move(project, 'tmpDir', join(base, String(index)));
  });
}
