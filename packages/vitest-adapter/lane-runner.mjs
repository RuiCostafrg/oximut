import { createRequire } from 'node:module';
import { isMainThread } from 'node:worker_threads';
import { TestRunner } from 'vitest';

// The exit code the controller reads as a hit-limit stop (`HIT_LIMIT_EXIT` in
// shared-lanes.ts). Not imported, so that a lane fetches no extra module.
const HIT_LIMIT_EXIT = 87;
// Captured before any test code runs, which may replace either.
const reallyExit = process.reallyExit.bind(process);

/**
 * A lane that has taken its mutated branch more often than its hit limit is stopped, as
 * StrykerJS stops one: the switch counts through this hook (crates/instrument,
 * `COUNT_HIT`), and the process exits at once, past any `catch` or exit handler, with a
 * code the controller reads as a timeout. Only a forked worker can: in a thread this
 * would end the controller.
 */
function installHitLimit() {
  const limit = Number(process.env.OXIMUT_HIT_LIMIT);
  if (!isMainThread || !Number.isSafeInteger(limit) || limit < 1) return;
  let hits = 0;
  globalThis.__oximut_active__hit = () => {
    if (++hits > limit) reallyExit(HIT_LIMIT_EXIT);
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
    this.onBeforeRunFiles = () => mark('execute_begin');
    const after = this.onAfterRunFiles.bind(this);
    this.onAfterRunFiles = (...rest) => {
      try {
        return after(...rest);
      } finally {
        mark('execute_end');
      }
    };
  }

  onAfterRunTask(task) {
    super.onAfterRunTask(task);
    if (task.result?.state === 'fail') this.cancel('test-failure');
  }
}
