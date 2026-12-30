import { type BigIntStats, statSync } from 'node:fs';
import type { TransformEnvironment, TransformService } from './transform-share.ts';

/** The part of a Vite module graph a changed file is dropped from. */
interface ModuleGraph {
  onFileChange(file: string): void;
}

/**
 * Remembers which version of its file each module was loaded from. Tests can write a module
 * and import it; the lanes' servers do not watch the disk and outlive the mutant that wrote
 * it, so without this the next mutant would be served the previous one's module.
 */
export class DiskVersions {
  private loads = new WeakMap<TransformEnvironment, Map<string, string>>();

  /**
   * A Vite plugin that notes the version of every file about to be loaded. It reads the version
   * before Vite reads the file: a write in between makes the module look changed, never current.
   * Every project that shares transforms needs it, because the plugins are part of the
   * fingerprint.
   */
  plugin() {
    const note = (environment: TransformEnvironment, id: string) => this.note(environment, id);
    return {
      name: 'oximut-disk-versions',
      load: {
        // Before the project's own plugins: the first one that returns code ends the hook.
        order: 'pre' as const,
        handler(this: { environment: TransformEnvironment }, id: string): undefined {
          note(this.environment, id);
        },
      },
    };
  }

  private note(environment: TransformEnvironment, id: string): void {
    const version = diskVersion(id.split('?')[0]);
    let loads = this.loads.get(environment);
    if (!loads) {
      loads = new Map();
      this.loads.set(environment, loads);
    }
    // A virtual module has no file.
    if (version === undefined) loads.delete(id);
    else loads.set(id, version);
  }

  /** The version of its file that `environment` last loaded module `id` from, if it has one. */
  of(environment: TransformEnvironment, id: string): string | undefined {
    return this.loads.get(environment)?.get(id);
  }

  /**
   * Make a transform service load a module again once its file has changed. This also covers
   * the modules that are not shared between lanes.
   */
  refresh(service: TransformService): void {
    const original = service.fetch.bind(service) as TransformService['fetch'];
    service.fetch = async (url, importer, environment, makeTmpCopies, options, otelCarrier) => {
      const fetch = () => original(url, importer, environment, makeTmpCopies, options, otelCarrier);
      const result = await fetch();
      // `cached` asks about a module this worker has evaluated: importing it again must not
      // evaluate it again, as in an ordinary Vitest run.
      if (options?.cached || typeof result !== 'object' || result === null) return result;
      const { id, file } = result as { id?: unknown; file?: unknown };
      if (typeof id !== 'string' || typeof file !== 'string') return result;
      if (isCurrent(file, this.of(environment, id))) return result;
      (environment as { moduleGraph?: ModuleGraph }).moduleGraph?.onFileChange(file);
      return fetch();
    };
  }
}

/** Whether `file` still is the version a module was loaded from. An unknown version is. */
export function isCurrent(file: string, version: string | undefined): boolean {
  return version === undefined || diskVersion(file) === version;
}

function diskVersion(file: string): string | undefined {
  let stats: BigIntStats | undefined;
  try {
    stats = statSync(file, { bigint: true, throwIfNoEntry: false });
  } catch {
    // Not a path, or one that cannot be read: the load reports it.
  }
  // The change time also moves when a write keeps the size and the modification time.
  return stats && `${stats.ino}:${stats.size}:${stats.mtimeNs}:${stats.ctimeNs}`;
}
