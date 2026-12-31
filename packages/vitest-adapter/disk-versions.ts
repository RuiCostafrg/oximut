import { type BigIntStats, statSync } from 'node:fs';
import type { TransformEnvironment, TransformService } from './transform-share.ts';

interface GraphModule {
  id: string | null;
  url: string;
  file: string | null;
  importedModules: Set<GraphModule>;
  /** `dynamicDeps` are the urls of `import()`; Vitest adds the `vi.mock` calls it found. */
  transformResult?: {
    deps?: string[];
    dynamicDeps?: string[];
    __vitestStaticMocks?: unknown;
  } | null;
}

/** The parts of a Vite module graph used here. */
interface ModuleGraph {
  onFileChange(file: string): void;
  getModulesByFile(file: string): Set<GraphModule> | undefined;
}

/** The parts of a pool worker and its project that `guardSnapshot` uses. */
interface SnapshotWorker {
  send(message: never): void;
  deserialize(data: unknown): unknown;
}
interface SnapshotProject {
  vite: { environments: Record<string, unknown> };
  config: { setupFiles: string[] };
}

/**
 * Remembers which version of its file each module was loaded from. Tests can write a module
 * and import it; the lanes' servers do not watch the disk and outlive the mutant that wrote
 * it, so without this the next mutant would be served the previous one's module.
 */
export class DiskVersions {
  private loads = new WeakMap<TransformEnvironment, Map<string, string>>();
  private readonly started = Date.now();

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
      const fetch = async () =>
        evaluatedOnce(
          await original(url, importer, environment, makeTmpCopies, options, otelCarrier),
        );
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

  /**
   * A forked worker asks once, at its first import, for every transform its server has, and
   * then loads those modules without asking again. A module that a test may write after that
   * must not be in the answer, so that the worker fetches it when it is imported. See
   * `settledModules` for the ones that stay.
   */
  guardSnapshot(worker: SnapshotWorker, project: SnapshotProject): void {
    const deserialize = worker.deserialize.bind(worker);
    const send = worker.send.bind(worker) as (message: unknown) => void;
    const requests = new Map<unknown, [environment: string, files: string[]]>();
    worker.deserialize = (data) => {
      const message = deserialize(data);
      const call = message as { m?: string; i?: unknown; a?: [string, string[]] } | undefined;
      if (call?.m === 'fetchWarmModules' && call.a) requests.set(call.i, call.a);
      return message;
    };
    worker.send = (message: unknown) => {
      const reply = message as { t?: string; i?: unknown; r?: Record<string, { id?: string }> };
      const request = reply?.t === 's' ? requests.get(reply.i) : undefined;
      if (!request) return send(message);
      requests.delete(reply.i);
      const [environment, files] = request;
      const settled = this.settledModules(
        project.vite.environments[environment] as TransformEnvironment,
        [...files, ...project.config.setupFiles],
      );
      const kept = Object.entries(reply.r ?? {}).filter(
        // An externalized module has no id: Node loads it.
        ([, { id }]) => id === undefined || settled.has(id),
      );
      return send({ ...reply, r: Object.fromEntries(kept) });
    };
  }

  /**
   * The ids of the modules that `files` import before any test runs, and whose files nothing
   * has written since the lanes started. A test's `import()` can follow a write by that test.
   * Vitest turns every import of a file with `vi.mock` into `import()`; there the two cannot be
   * told apart, and only the time of the write counts.
   */
  private settledModules(environment: TransformEnvironment, files: string[]): Set<string> {
    const graph = (environment as unknown as { moduleGraph: ModuleGraph }).moduleGraph;
    const settled = new Set<string>();
    const seen = new Set<GraphModule>();
    const queue = files.flatMap((file) => [...(graph.getModulesByFile(file) ?? [])]);
    for (let node = queue.pop(); node; node = queue.pop()) {
      if (seen.has(node)) continue;
      seen.add(node);
      const { id, file, transformResult: result } = node;
      if (id !== null && this.isSettled(file, this.of(environment, id))) settled.add(id);
      // Without its transform, how it imports the others is not known.
      if (!result) continue;
      const dynamic = result.__vitestStaticMocks ? [] : (result.dynamicDeps ?? []);
      const deferred = new Set(dynamic.filter((dep) => !result.deps?.includes(dep)));
      for (const child of node.importedModules) if (!deferred.has(child.url)) queue.push(child);
    }
    return settled;
  }

  private isSettled(file: string | null, version: string | undefined): boolean {
    if (file === null || version === undefined) return true;
    const stats = diskStats(file);
    return stats !== undefined && versionOf(stats) === version && stats.ctimeMs < this.started;
  }
}

/**
 * `invalidate` tells a worker to evaluate again a module it already evaluated, because this
 * server had not transformed it yet: a file changed in watch mode. A lane's server also lacks
 * a transform it was served from the share, or one it dropped when a file changed, so there
 * the flag would evaluate a module twice. Every lane runs in a new worker that no file change
 * can reach, so it never applies.
 */
export function evaluatedOnce(result: unknown): unknown {
  return typeof result === 'object' &&
    (result as { invalidate?: unknown } | null)?.invalidate === true
    ? { ...result, invalidate: false }
    : result;
}

/** Whether `file` still is the version a module was loaded from. An unknown version is. */
export function isCurrent(file: string, version: string | undefined): boolean {
  return version === undefined || diskVersion(file) === version;
}

function diskVersion(file: string): string | undefined {
  const stats = diskStats(file);
  return stats && versionOf(stats);
}

function diskStats(file: string): BigIntStats | undefined {
  try {
    return statSync(file, { bigint: true, throwIfNoEntry: false });
  } catch {
    // Not a path, or one that cannot be read: the load reports it.
    return undefined;
  }
}

function versionOf(stats: BigIntStats): string {
  // The change time also moves when a write keeps the size and the modification time.
  return `${stats.ino}:${stats.size}:${stats.mtimeNs}:${stats.ctimeNs}`;
}
