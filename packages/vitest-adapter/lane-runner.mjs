import { createRequire } from 'node:module';
import { isMainThread } from 'node:worker_threads';
import { TestRunner } from 'vitest';

// The exit code the controller reads as a hit-limit stop (`HIT_LIMIT_EXIT` in
// shared-lanes.ts). Not imported, so that a lane fetches no extra module.
const HIT_LIMIT_EXIT = 87;

/** A limit the controller set in the lane's environment; a worker without it has none. */
function limitFrom(name) {
  const value = Number(process.env[name]);
  return Number.isSafeInteger(value) && value >= 1 ? value : Number.POSITIVE_INFINITY;
}

// How often the lane's mutant fired, and how many switches of its module were evaluated
// without firing after that. The trace reports them.
let hits = 0;
let evaluations = 0;

/**
 * A lane that has taken its mutated branch more often than its hit limit is stopped, as
 * StrykerJS stops one: the switch counts through this hook (crates/instrument,
 * `COUNT_HIT`), and the process exits at once, past any `catch` or exit handler, with a
 * code the controller reads as a timeout. Only a forked worker can: in a thread this
 * would end the controller.
 *
 * A mutant can also fire once and leave a loop in unmutated code without an end. So the
 * hook returns a second function, which the module's switches call from then on whenever
 * they do not fire, and which stops the lane at its evaluation limit in the same way.
 *
 * The hook is installed whatever the limits: a precollected template builds its runner
 * before the fork gives the lane its environment, so the limits are read from it on the
 * first hit, in the lane's own process. The exit is looked up when it happens, as a
 * zygote child replaces `process.reallyExit` with its own `_exit` after this module has
 * loaded.
 */
function installHitLimit() {
  if (!isMainThread) return;
  let hitLimit;
  let evaluationLimit;
  const evaluated = () => {
    if (++evaluations > evaluationLimit) process.reallyExit(HIT_LIMIT_EXIT);
    return false;
  };
  globalThis.__oximut_active__hit = () => {
    if (hitLimit === undefined) {
      hitLimit = limitFrom('OXIMUT_HIT_LIMIT');
      evaluationLimit = limitFrom('OXIMUT_EVALUATION_LIMIT');
    }
    if (++hits > hitLimit) process.reallyExit(HIT_LIMIT_EXIT);
    return evaluated;
  };
}

// Opt-in diagnostic timeline (OXIMUT_TRACE_TIMELINE); see timeline.cjs. Unset, the
// runner below is unchanged.
const trace = process.env.OXIMUT_TRACE_TIMELINE
  ? createRequire(import.meta.url)('./timeline.cjs')
  : undefined;

// Idle stop (idle-stop.cjs): only a worker started with `--expose-internals`, the zygote's
// lane workers, can prove that a hung test has nothing left to wake it. Others load nothing.
// The zygote prepares it before it forks (and hides the flag); a worker started with the flag
// alone, as the tests do, prepares it here.
const idleStop =
  globalThis[Symbol.for('oximut.idleStop')] ??
  (process.execArgv.includes('--expose-internals')
    ? createRequire(import.meta.url)('./idle-stop.cjs')
    : undefined);

// bail must remain zero: stock bail cancels every project in the controller.
export default class LaneRunner extends TestRunner {
  constructor(config) {
    super(config);
    installHitLimit();
    this.oximutIdle = idleStop?.create(this, () => this.stopAfterFailure());
    if (!trace) return;
    // Vitest-side phases of one lane worker: runner built, collection (importing
    // and registering the test files), execution of the collected tests.
    const mark = (event, fields) =>
      trace.emit('worker', event, {
        ...fields,
        mutant: process.env.OXIMUT_ACTIVE_MUTANT,
        // The precollect template's own collect has no mutant and is warm; a
        // mutant's worker forked from a template is templated (its second start).
        warm: process.env.OXIMUT_ZYGOTE_WARM === '1',
        templated: !!process.env.OXIMUT_ZYGOTE_TEMPLATE && process.env.OXIMUT_ZYGOTE_WARM !== '1',
      });
    mark('runner_created');
    this.onBeforeCollect = () => mark('collect_begin');
    this.onCollected = () => mark('collect_end');
    this.onBeforeRunFiles = () => mark('execute_begin');
    const after = this.onAfterRunFiles.bind(this);
    this.onAfterRunFiles = (...rest) => {
      try {
        return after(...rest);
      } finally {
        mark('execute_end', { hits, evaluations });
      }
    };
  }

  // A lane's job ends at its first failing test, yet Vitest's worker loop still takes the
  // lane's remaining files one by one: it runs the setup files and imports each, only to
  // skip every test of it (`cancelRun`). That is what a killed mutant paid for after its
  // verdict, so those files are not imported. A file left without tests would fail as "No
  // test suite found"; it is skipped instead, like the tests of a cancelled run.
  stopAfterFailure() {
    this.oximutStopped = true;
    this.config.passWithNoTests = true;
  }

  async importFile(filepath, source) {
    if (this.oximutStopped) return undefined;
    const importing = super.importFile(filepath, source);
    // A template's own collection has no mutant, so nothing in it can hang because of one,
    // and a timer it armed would be copied into every lane.
    if (!this.oximutIdle || process.env.OXIMUT_ZYGOTE_WARM === '1') return importing;
    return this.oximutIdle.load(Promise.resolve(importing));
  }

  // The idle stop watches a suite's own hooks (`beforeAll`, `afterAll`) ...
  async onBeforeRunSuite(suite) {
    await super.onBeforeRunSuite?.(suite);
    this.oximutIdle?.beginSuite(suite);
  }

  async onAfterRunSuite(suite) {
    this.oximutIdle?.endSuite(suite);
    await super.onAfterRunSuite?.(suite);
  }

  // ... and one attempt of a test, its hooks included.
  onBeforeTryTask(task, options) {
    super.onBeforeTryTask?.(task, options);
    this.oximutIdle?.begin(task);
  }

  onAfterRetryTask(task, options) {
    this.oximutIdle?.end();
    super.onAfterRetryTask?.(task, options);
  }

  onAfterRunTask(task) {
    this.oximutIdle?.end();
    super.onAfterRunTask(task);
    if (task.result?.state === 'fail') {
      this.cancel('test-failure');
      this.stopAfterFailure();
    }
  }
}
