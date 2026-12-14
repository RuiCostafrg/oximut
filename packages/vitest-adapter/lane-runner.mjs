import { createRequire } from 'node:module';
import { resolve } from 'node:path';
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

// Modules Vitest never resets between files (its own, see `resetModules` in vitest).
const KEPT = [/\/vitest\/dist\//, /vitest-virtual-\w+\/dist/, /@vitest\/dist/];
const PREFIX = '__oximut_gate_prefix__';

/**
 * The template of a load-time mutant's module (docs/zygote.md, "Gated templates") runs the first
 * test file's collect as an ordinary Vitest run, and stops it just before the mutated module is
 * evaluated for the first time: this wrapper of the module evaluator reports the state and
 * throws, so that the collect ends by itself and the worker can be forked from. Everything
 * evaluated up to there never saw the mutant, because the mutant's switches are only in the
 * mutated module. It is the one thing this reports: whether the modules evaluated so far may be
 * kept by the workers forked from the template (`clean`), and why not.
 *
 * Only modules evaluated completely are kept. The ones still evaluating are the chain of
 * importers that led to the mutated module and re-run in the fork, so a completed module
 * must not hold on to any of them (an import cycle through one would keep its half-built
 * exports), and nothing else may be loading or in flight: an import that is not the
 * chain's, an RPC call without its answer.
 */
class GateReached extends Error {}

function gateDecision(evaluated, gated) {
  const pending = [];
  const completed = [];
  for (const [id, node] of evaluated.idToModuleMap) {
    if (KEPT.some((re) => re.test(id))) continue;
    if (node.promise && !node.evaluated) pending.push(node);
    else if (node.promise && node.evaluated) completed.push(node);
  }
  const chain = new Set([gated.id]);
  for (const id of chain)
    for (const importer of evaluated.getModuleById(id)?.importers ?? []) chain.add(importer);
  const pendingIds = new Set(pending.map((node) => node.id));
  if (pending.some((node) => !chain.has(node.id)))
    return { reason: 'a module other than the importers of the mutated module was loading' };
  // The gate throws, and the throw travels up the importers. It must only pass through
  // awaited static imports, which run before any of the importer's own code and which user
  // code cannot catch, wrap or observe. A dynamic import (`import()`, `.catch`, `try`) in
  // one of them could, and its handler would change what every fork inherits.
  for (const id of chain) {
    const node = evaluated.getModuleById(id);
    if (node === gated) continue;
    const code = node?.meta?.code;
    if (typeof code !== 'string') return { reason: `the code of ${id} cannot be inspected` };
    if (/__vite_ssr_dynamic_import__|\bimport\s*\(|\bimportActual\b/.test(code))
      return { reason: `${id} imports dynamically, so it could catch what stops the collect` };
  }
  const rpc = globalThis.__oximut_rpc_pending__?.();
  if (rpc === undefined) return { reason: 'in-flight RPC calls are not tracked' };
  if (rpc !== 0) return { reason: `${rpc} RPC call(s) without an answer` };
  for (const node of pending)
    for (const importer of node.importers)
      if (!pendingIds.has(importer))
        return { reason: `${importer} was evaluated while ${node.id} was still evaluating` };
  return {
    kept: completed.map((node) => ({
      node,
      promise: node.promise,
      exports: node.exports,
      importers: [...node.importers],
    })),
  };
}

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
    const before = this.onBeforeCollect.bind(this);
    this.onBeforeCollect = (paths) => {
      mark('collect_begin');
      return before(paths);
    };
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

  onBeforeCollect(_paths) {
    if (process.env.OXIMUT_ZYGOTE_WARM === '1') this.armGate();
    else this.keepPrefix();
  }

  // The template: stop the collect right before the mutated module's body is evaluated.
  armGate() {
    const target = process.env.OXIMUT_ZYGOTE_GATE;
    const evaluator = this.moduleRunner?.evaluator;
    const evaluated = this.moduleRunner?.evaluatedModules;
    if (!target || this.oximutArmed || !evaluator || !evaluated) return;
    this.oximutArmed = true;
    const run = evaluator.runInlinedModule;
    const path = resolve(target);
    const started = performance.now();
    evaluator.runInlinedModule = function (context, code, module) {
      const file = module?.file ?? module?.id?.split('?')[0];
      if (file !== path) return Reflect.apply(run, this, [context, code, module]);
      evaluator.runInlinedModule = run;
      const decision = gateDecision(evaluated, module);
      if (decision.kept) globalThis[PREFIX] = decision.kept;
      process.send?.({
        __oximut_zygote__: 'gate',
        reached: true,
        clean: !!decision.kept,
        reason: decision.reason,
        modules: decision.kept?.length,
        prefixMs: performance.now() - started,
      });
      throw new GateReached('oximut: gated template reached the mutated module');
    };
  }

  // A worker forked from a gated template: Vitest has just reset the modules for the first
  // file, which would throw away what the template evaluated before the gate. Put the
  // completed ones back, exactly as they were, so that the file imports the rest afresh.
  keepPrefix() {
    const kept = globalThis[PREFIX];
    if (!kept) return;
    delete globalThis[PREFIX];
    for (const { node, promise, exports, importers } of kept) {
      node.promise = promise;
      node.exports = exports;
      node.evaluated = true;
      for (const importer of importers) node.importers.add(importer);
    }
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
    return super.importFile(filepath, source);
  }

  onAfterRunTask(task) {
    super.onAfterRunTask(task);
    if (task.result?.state === 'fail') {
      this.cancel('test-failure');
      this.stopAfterFailure();
    }
  }
}
