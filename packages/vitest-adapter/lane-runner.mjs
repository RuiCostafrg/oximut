import { createRequire } from 'node:module';
import { performance } from 'node:perf_hooks';
import { isMainThread } from 'node:worker_threads';
import { TestRunner } from 'vitest';

// The exit code the controller reads as a hit-limit stop (`HIT_LIMIT_EXIT` in
// shared-lanes.ts). Not imported, so that a lane fetches no extra module.
const HIT_LIMIT_EXIT = 87;

/**
 * A lane that has taken its mutated branch more often than its hit limit is stopped, as
 * StrykerJS stops one: the switch counts through this hook (crates/instrument,
 * `COUNT_HIT`), and the process exits at once, past any `catch` or exit handler, with a
 * code the controller reads as a timeout. Only a forked worker can: in a thread this
 * would end the controller.
 *
 * The hook is installed whatever the limit: a precollected template builds its runner
 * before the fork gives the lane its environment, so the limit is read from
 * `OXIMUT_HIT_LIMIT` on the first hit, in the lane's own process (a worker without one
 * never stops). The exit is looked up when it happens, as a zygote child replaces
 * `process.reallyExit` with its own `_exit` after this module has loaded.
 */
function installHitLimit() {
  if (!isMainThread) return;
  let limit;
  let hits = 0;
  globalThis.__oximut_active__hit = () => {
    if (limit === undefined) {
      const value = Number(process.env.OXIMUT_HIT_LIMIT);
      limit = Number.isSafeInteger(value) && value >= 1 ? value : Number.POSITIVE_INFINITY;
    }
    if (++hits > limit) process.reallyExit(HIT_LIMIT_EXIT);
  };
}

// Opt-in diagnostic timeline (OXIMUT_TRACE_TIMELINE); see timeline.cjs. Unset, the
// runner below is unchanged.
const trace = process.env.OXIMUT_TRACE_TIMELINE
  ? createRequire(import.meta.url)('./timeline.cjs')
  : undefined;

// bail must remain zero: stock bail cancels every project in the controller.
export default class LaneRunner extends TestRunner {
  constructor(config) {
    super(config);
    installHitLimit();
    if (!trace) return;
    // Vitest-side phases of one lane worker: runner built, collection (importing
    // and registering the test files), execution of the collected tests.
    const mark = (event) =>
      trace.emit('worker', event, {
        mutant: process.env.OXIMUT_ACTIVE_MUTANT,
        // The precollect template's own collect has no mutant and is warm; a
        // mutant's worker forked from a template is templated (its second start).
        warm: process.env.OXIMUT_ZYGOTE_WARM === '1',
        templated: !!process.env.OXIMUT_ZYGOTE_TEMPLATE && process.env.OXIMUT_ZYGOTE_WARM !== '1',
      });
    mark('runner_created');
    this.onBeforeCollect = () => mark('collect_begin');
    this.onCollected = () => mark('collect_end');
    const counts = { passed: 0, failed: 0, filesStarted: 0, failedAfterMs: null, firstFile: null };
    let begun = 0;
    this.oximutCounts = counts;
    this.onBeforeRunFiles = (files) => {
      begun = performance.now();
      const total = [];
      for (const file of files ?? []) {
        let n = 0;
        const walk = (t) => {
          if (t.type === 'test') n += t.mode === 'run' ? 1 : 0;
          else for (const c of t.tasks ?? []) walk(c);
        };
        walk(file);
        total.push(n);
      }
      trace.emit('worker', 'execute_begin', {
        mutant: process.env.OXIMUT_ACTIVE_MUTANT,
        warm: process.env.OXIMUT_ZYGOTE_WARM === '1',
        templated: !!process.env.OXIMUT_ZYGOTE_TEMPLATE && process.env.OXIMUT_ZYGOTE_WARM !== '1',
        fileCount: total.length,
        testsPerFile: total,
        file: files?.[0]?.filepath,
      });
    };
    const beforeSuite = this.onBeforeRunSuite?.bind(this);
    this.onBeforeRunSuite = (suite) => {
      if (suite.filepath) counts.filesStarted++;
      return beforeSuite?.(suite);
    };
    const after = this.onAfterRunFiles.bind(this);
    this.onAfterRunFiles = (...rest) => {
      try {
        return after(...rest);
      } finally {
        mark('execute_end');
        trace.emit('worker', 'execute_stats', {
          mutant: process.env.OXIMUT_ACTIVE_MUTANT,
          passed: counts.passed,
          filesStarted: counts.filesStarted,
        });
      }
    };
  }

  // A lane's job ends at its first failing test, and Vitest's worker loop still takes the
  // lane's remaining files one by one: it sets up and imports each, only to skip every
  // test of it (`cancelRun`). Their imports and setup files are what a killed mutant
  // pays for after its verdict, so they are not imported. A file without tests would
  // fail as "No test suite found"; it is skipped, as the cancelled run skips its tests.
  stopAfterFailure() {
    this.oximutStopped = true;
    this.config.passWithNoTests = true;
  }

  async importFile(filepath, source) {
    if (this.oximutStopped) return undefined;
    return super.importFile(filepath, source);
  }

  onAfterRunTask(task) {
    super.onAfterRunTask(task);
    if (task.result?.state === 'fail') {
      if (trace && this.oximutCounts && this.oximutCounts.failedAfterMs === null) {
        this.oximutCounts.failedAfterMs = performance.now();
        trace.emit('worker', 'first_failure', {
          mutant: process.env.OXIMUT_ACTIVE_MUTANT,
          filesStarted: this.oximutCounts.filesStarted,
          passedBefore: this.oximutCounts.passed,
          testMs: task.result?.duration ?? null,
          file: task.file?.filepath,
          name: task.name,
        });
      }
      this.cancel('test-failure');
      this.stopAfterFailure();
    } else if (task.result?.state === 'pass' && this.oximutCounts) this.oximutCounts.passed++;
  }
}
