import { readFile } from 'node:fs/promises';
import { createRequire, getCompileCacheDir } from 'node:module';
import { resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { createVitest, version, type Reporter } from 'vitest/node';
import { type Request, type Result, restoreCoverageMaps, selectionMatches } from './protocol.ts';
import { ownTemporaryFiles } from './temp-dir.ts';
import { attachBaselineEvidence } from './baseline-evidence.ts';
import { bailLimit, observeCancellations, stoppedAtFirstFailure } from './bail.ts';
import { indexProbes, SelectionSupport, selectedSpecification } from './m3-selection.ts';

// Vitest's watchdog adds a process to every job and nothing here needs it; see vitest-watchdog.cjs.
createRequire(import.meta.url)('./vitest-watchdog.cjs').install();
const compileCacheFlush = fileURLToPath(new URL('./compile-cache.cjs', import.meta.url));

const selectionSupport = new SelectionSupport();

let vitest: Awaited<ReturnType<typeof createVitest>> | undefined;
let currentRun: Parameters<NonNullable<Reporter['onTestRunEnd']>> | undefined;
let busy = false;
let job: Request;
let coverageMaps: number | undefined;

function message(error: unknown): string {
  // Vitest 5 wraps project setup failures in an AggregateError; keep their causes.
  if (error instanceof AggregateError)
    return [error.message, ...error.errors.map(message)].join('\n');
  return error instanceof Error ? error.message : String(error);
}
function transformError(error: unknown): boolean {
  if (!error || typeof error !== 'object') return false;
  const item = error as Record<string, unknown>;
  return (
    (typeof item.plugin === 'string' &&
      /(?:oxc|esbuild|import-analysis|oximut)/i.test(item.plugin)) ||
    /(?:Transform failed|Parse failure|Failed to parse source|Expected.*but found|Unexpected token)/i.test(
      String(item.message ?? ''),
    )
  );
}
async function command(name: string, args: Request): Promise<unknown> {
  if (name === 'initialize') {
    job = args;
    coverageMaps = restoreCoverageMaps(job);
    if (vitest) throw new Error('Already initialized');
    if (version !== '5.1.2') throw new Error(`Unsupported Vitest ${version}; expected 5.1.2`);
    const mutation = args.mutation;
    const probes = indexProbes(job.collectCoverage);
    vitest = await createVitest(
      'test',
      {
        root: args.root,
        config: args.config,
        watch: false,
        pool: 'forks',
        maxWorkers: 1,
        maxConcurrency: 1,
        fileParallelism: false,
        isolate: true,
        // Mutation transforms vary without changing source bytes; disk cache keys do not.
        fsModuleCache: false,
        coverage: { enabled: false },
        reporters: [
          {
            onTestRunEnd(...run) {
              currentRun = run;
            },
          } satisfies Reporter,
        ],
      },
      {
        plugins: [
          {
            name: 'oximut-m1-mutation',
            enforce: 'pre',
            transform(_code, id) {
              if (!probes && !mutation) return;
              const file = resolve(id.split('?')[0]);
              const probe = probes?.get(file);
              if (probe) {
                selectionSupport.observed.add(file);
                return { code: probe.code, map: JSON.stringify(probe.map) };
              }
              if (mutation && file === resolve(mutation.file)) {
                return { code: mutation.code, map: JSON.stringify(mutation.map) };
              }
            },
          },
        ],
      },
    );
    ownTemporaryFiles(vitest);
    await vitest.standalone();
    // Fresh forks reuse compiled Vitest runtime code (see m2-worker.ts).
    if (getCompileCacheDir())
      for (const project of vitest.projects)
        project.config.execArgv = [...project.config.execArgv, '--require', compileCacheFlush];
    if (
      vitest.projects.length !== 1 ||
      vitest.projects.some(
        (project) =>
          project.config.fsModuleCache !== false ||
          project.config.pool !== 'forks' ||
          project.config.isolate !== true ||
          project.config.maxWorkers !== 1 ||
          project.config.maxConcurrency !== 1 ||
          project.config.environment !== 'node' ||
          project.config.browser?.enabled === true,
      )
    )
      throw new Error(
        'Unsupported resource configuration: one Node project, one fork, sequential files and tests, isolation, and disabled filesystem module caching are required',
      );
    return { versions: { node: process.version, vitest: version }, controllerPid: process.pid };
  }
  if (!vitest) throw new Error('Not initialized');
  if (name === 'close') {
    selectionSupport.close();
    await vitest.close();
    return { closed: true };
  }
  if (name !== 'run') throw new Error(`Unknown command: ${name}`);
  currentRun = undefined;
  selectionSupport.begin(vitest, job);
  const specifications = await vitest.globTestSpecifications();
  const selected =
    job.selection?.mode === 'files'
      ? specifications
          .filter((spec) => job.selection?.files.includes(resolve(spec.moduleId)))
          .map((spec) => selectedSpecification(spec, job.selection))
      : specifications;
  // Match the file pragma precedence and syntax in pinned Vitest 5.1.2.
  for (const spec of selected) {
    const content = await readFile(spec.moduleId, 'utf8');
    const environment =
      content.match(/@(?:vitest|jest)-environment\s+([\w-]+)\b/)?.[1] ??
      spec.project.config.environment;
    if (environment !== 'node')
      throw new Error(
        `Unsupported test environment ${environment} in ${spec.moduleId}; Node is required`,
      );
  }
  // Same stop-at-first-failure policy as the persistent path (see bail.ts). The fresh
  // controller serves exactly one job, so nothing needs restoring afterwards.
  const cancellations: string[] = [];
  observeCancellations(vitest, cancellations);
  for (const project of vitest.projects) project.config.bail = bailLimit(job.kind);
  await vitest.runTestSpecifications(selected, true);
  if (!currentRun) throw new Error('Missing onTestRunEnd event');
  const [modules, unhandled, reason] = currentRun as Parameters<
    NonNullable<Reporter['onTestRunEnd']>
  >;
  const tests = { passed: 0, failed: 0, skipped: 0 };
  const moduleErrors = modules.flatMap((module) => [
    ...module.errors(),
    ...[...module.children.allSuites()].flatMap((suite) => suite.errors()),
  ]);
  const errors = [...unhandled, ...moduleErrors];
  let pending = false;
  let hasTestError = false;
  for (const module of modules) {
    for (const test of module.children.allTests()) {
      const result = test.result();
      if (result.state === 'passed' || result.state === 'failed' || result.state === 'skipped')
        tests[result.state]++;
      else pending = true;
      if (result.state === 'failed') {
        hasTestError ||= Boolean(result.errors?.length);
        errors.push(...(result.errors ?? []));
      }
    }
  }
  const bailed = stoppedAtFirstFailure({
    kind: job.kind,
    reason,
    cancellations,
    failed: tests.failed,
    hasTestError,
  });
  const incomplete = (reason === 'interrupted' || pending || cancellations.length > 0) && !bailed;
  let outcome: Result['outcome'];
  const processFailure = errors.some((error) =>
    /process\.exit unexpectedly called/.test(String(error.message ?? '')),
  );
  const timedOut = errors.some((error) =>
    /(?:Test|Hook) timed out in \d+ms/.test(String(error.message ?? '')),
  );
  if (unhandled.length || incomplete || processFailure) outcome = 'infrastructure-error';
  else if (moduleErrors.some(transformError)) outcome = 'invalid';
  else if (timedOut) outcome = 'timeout';
  // Collection and hook errors thrown by the code under test fail like a test.
  else if (tests.failed || moduleErrors.length) outcome = 'failed';
  else if (tests.passed) outcome = 'passed';
  else outcome = 'skipped';
  if (job.selection && outcome === 'passed' && !selectionMatches(job.selection, tests)) {
    outcome = 'infrastructure-error';
    errors.push({ name: 'Error', message: 'Selected test inventory changed since baseline' });
  }
  const result: Result = {
    outcome,
    tests,
    errors: errors.slice(0, 8).map((error) => String(error.message ?? error).slice(0, 2048)),
  };
  // Vitest's own timeout, not the job deadline: the CLI judges the two apart.
  if (outcome === 'timeout') result.timeoutKind = 'test-timeout';
  if (coverageMaps !== undefined) result.coverageMaps = coverageMaps;
  result.coverage = selectionSupport.finish(vitest, job, modules, result);
  attachBaselineEvidence(job, modules, result);
  selectionSupport.close();
  return result;
}

process.on('message', async (input: unknown) => {
  const request = input as { protocol?: number; id?: number; command: string; args: Request };
  if (!request || request.protocol !== 1 || !Number.isSafeInteger(request.id)) return;
  if (busy) {
    process.send?.({ protocol: 1, id: request.id, error: 'Controller busy' });
    return;
  }
  busy = true;
  try {
    const result = await command(request.command, request.args);
    process.send?.({ protocol: 1, id: request.id, result });
  } catch (error) {
    process.send?.({ protocol: 1, id: request.id, error: message(error) });
  } finally {
    busy = false;
  }
});
process.once('disconnect', () => process.exit(0));
