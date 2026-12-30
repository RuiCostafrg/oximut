import { mkdtempSync, readFileSync, readdirSync, rmSync, statSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import type { TestModule, TestSpecification, Vitest } from 'vitest/node';
import { attachBaselineEvidence } from './baseline-evidence.ts';
import { COUNTS_ABOVE, EVALUATIONS_ABOVE } from './probe-recorder.ts';
import type { Coverage, Request, Result, Selection } from './protocol.ts';
import { temporaryRoot } from './temp-dir.ts';

const setup = fileURLToPath(new URL('./m3-setup.ts', import.meta.url));

/** Probe streams are compact (a few bytes per hit); beyond this coverage is incomplete. */
const MAX_PROBE_BYTES = 512 * 1024 * 1024;
/** Logical bitset budget, including rows still stored as a single position. */
const MAX_BIT_BYTES = 1024 * 1024 * 1024;
/** Up to this many (mutant, test) hits the coverage lists explicit test ids. */
const MAX_EXPLICIT_PAIRS = 20000;

// Resolve each path once per job. Keep the first match when paths alias, and
// distinguish an empty collection from a job that doesn't collect coverage.
export function indexProbes(probes: Request['collectCoverage']) {
  if (!probes) return undefined;
  const index = new Map<string, NonNullable<Request['mutation']>>();
  for (const probe of probes) {
    const file = resolve(probe.file);
    if (!index.has(file)) index.set(file, probe);
  }
  return index;
}

function popcount(word: number): number {
  let value = word - ((word >>> 1) & 0x55555555);
  value = (value & 0x33333333) + ((value >>> 2) & 0x33333333);
  return Math.imul((value + (value >>> 4)) & 0x0f0f0f0f, 0x01010101) >>> 24;
}

/** The set bits of `row` below `count` as inclusive `[first, last]` runs, ascending. */
function runs(row: Uint32Array, count: number): [number, number][] {
  const found: [number, number][] = [];
  let first = -1;
  for (let word = 0; word < row.length; word++) {
    const bits = row[word];
    // Whole words that are empty or full never need a bit-by-bit look.
    if (bits === 0 || bits === 0xffffffff) {
      if (bits === 0 && first >= 0) {
        found.push([first, word * 32 - 1]);
        first = -1;
      } else if (bits !== 0 && first < 0) first = word * 32;
      continue;
    }
    for (let bit = 0; bit < 32; bit++) {
      const at = word * 32 + bit;
      if (at >= count) break;
      if (bits & (1 << bit)) {
        if (first < 0) first = at;
      } else if (first >= 0) {
        found.push([first, at - 1]);
        first = -1;
      }
    }
  }
  if (first >= 0) found.push([first, count - 1]);
  return found;
}

/** All rows are final and use the same inventory for this finish call. Keep the
 * last two misses so alternating rows can share their runs through serialization. */
function rangeEncoder(count: number) {
  type Entry = { row: Uint32Array; ranges: [number, number][] };
  let latest: Entry | undefined;
  let previous: Entry | undefined;

  function matches(row: Uint32Array, entry: Entry) {
    for (let i = 0; i < row.length; i++) {
      if (row[i] !== entry.row[i]) return false;
    }
    return true;
  }

  return (row: Uint32Array) => {
    if (latest && matches(row, latest)) return latest.ranges;
    if (previous && matches(row, previous)) return previous.ranges;
    const ranges = runs(row, count);
    // A contiguous row saves just one tuple. Keep the cache for fragmented rows.
    if (ranges.length === 1) return ranges;
    previous = latest;
    latest = { row, ranges };
    return ranges;
  };
}

/** The mutants of a switched module, which lists them once (crates/instrument, `helpers`). */
function switchedIds(code: string): string[] {
  return [...code.matchAll(/__oxn\.ids \?\?= "([a-f0-9 ]*)"/g)].flatMap((list) =>
    list[1].split(' '),
  );
}

/** The evaluations of each switched module's mutants together, kept where they are many. */
function moduleEvaluations(
  modules: NonNullable<Request['collectCoverage']>,
  counts: Map<string, number>,
): Record<string, number> {
  const totals: Record<string, number> = {};
  for (const { file, code } of modules) {
    let total = 0;
    for (const id of switchedIds(code)) total += counts.get(id) ?? 0;
    if (total > EVALUATIONS_ABOVE) totals[file] = total;
  }
  return totals;
}

/** The set bits of `row`, ascending. */
function positions(row: Uint32Array, count: number): number[] {
  return runs(row, count).flatMap(([first, last]) =>
    Array.from({ length: last - first + 1 }, (_, offset) => first + offset),
  );
}

/**
 * The specification a selected test file runs under: whole, or, when per-test selection
 * names covering tests for it, filtered to exactly those full test names (unique within
 * the file; the selection guarantees it). Names, not Vitest task ids: an id embeds the
 * project's name, which differs between the baseline's project and a lane's. Vitest marks
 * every other test of the file skipped after collection; hooks still run normally for
 * the tests that run, and collection (so precollected templates) is unaffected.
 */
export function selectedSpecification(
  spec: TestSpecification,
  selection: Selection | undefined,
): TestSpecification {
  const names = selection?.fileTests?.[resolve(spec.moduleId)];
  return names ? spec.project.createSpecification(spec.moduleId, { testNames: names }) : spec;
}

export class SelectionSupport {
  readonly observed = new Set<string>();
  private directory?: string;

  begin(vitest: Vitest, request: Request): void {
    this.close();
    this.observed.clear();
    for (const project of vitest.projects) {
      project.config.setupFiles = project.config.setupFiles.filter((file) => file !== setup);
    }
    if (!request.collectCoverage) return;
    this.directory = mkdtempSync(join(temporaryRoot(), 'oximut-m3-'));
    process.env.OXIMUT_M3_COVERAGE = this.directory;
    for (const project of vitest.projects) {
      project.config.setupFiles.unshift(setup);
    }
  }

  finish(
    vitest: Vitest,
    request: Request,
    modules: ReadonlyArray<TestModule>,
    result: Result,
  ): Result {
    // Shared ranges stay private through JSON serialization. Freezing before the
    // file write slows down stringify. Protect shared ranges that escape inline,
    // including when the file write failed.
    const response = { ...result, coverage: this.#collect(vitest, request, modules, result) };
    attachBaselineEvidence(request, modules, response);
    if (response.coverage) {
      for (const { testRanges } of response.coverage.hits) {
        // Single runs are never cached, so no other hit can reference them.
        if (!testRanges || testRanges.length === 1 || Object.isFrozen(testRanges)) continue;
        for (const range of testRanges) Object.freeze(range);
        Object.freeze(testRanges);
      }
    }
    return response;
  }

  #collect(
    vitest: Vitest,
    request: Request,
    modules: ReadonlyArray<TestModule>,
    result: Result,
  ): Coverage | undefined {
    if (!request.collectCoverage) return undefined;
    const reasons = new Set<string>();
    if (request.collectCoverage.some((probe) => !this.observed.has(resolve(probe.file))))
      reasons.add('source-not-transformed');
    const tests: Coverage['tests'] = [];
    if (vitest.projects.length !== 1) reasons.add('multiple-projects');
    for (const project of vitest.projects) {
      const config = project.config;
      // globalSetup runs in the host process, outside every probe and test window, and
      // may seed state shared across files, so it makes attribution unsound run-wide.
      // Per-file setupFiles do not: their hits are attributed (see m3-setup.ts).
      if (config.globalSetup?.length) reasons.add('global-setup');
      if (config.environment !== 'node') reasons.add('unsupported-environment');
      if (config.server?.deps?.external?.length) reasons.add('externalized-dependencies');
      if (config.runner) reasons.add('custom-runner');
      if (config.sequence.shuffle) reasons.add('shuffled-tests');
      if (
        project.vite.config.plugins.some(
          (plugin) =>
            !/^(?:vite:|vitest(?::|$)|oximut-m[12]-mutation$|builtin:|alias$)/.test(plugin.name),
        )
      )
        reasons.add('custom-plugins');
    }
    for (const module of modules) {
      const file = resolve(module.moduleId);
      for (const test of module.children.allTests()) {
        let durationMs: number | undefined;
        try {
          const duration = test.diagnostic()?.duration;
          // Whole milliseconds, rounded up: a deadline built on it errs on the long side.
          if (typeof duration === 'number' && Number.isFinite(duration) && duration >= 0)
            durationMs = Math.ceil(duration);
        } catch {}
        tests.push({
          id: test.id,
          file,
          name: test.fullName,
          ...(durationMs === undefined ? {} : { durationMs }),
        });

        if (test.options.concurrent) reasons.add('concurrent-tests');
        if (test.options.retry || test.options.repeats) reasons.add('retried-or-repeated-tests');
        if (test.result().state !== 'passed') reasons.add('unexecuted-or-failed-tests');
      }
    }
    // Store positions in the sorted inventory. A second distinct position promotes
    // a singleton to a bitset, so sparse rows need no allocation or word scan.
    tests.sort((a, b) => a.id.localeCompare(b.id));
    const position = new Map(tests.map((test, index) => [test.id, index]));
    const words = (tests.length + 31) >>> 5;
    // Explicit empty entries distinguish unexecuted candidates from truncation.
    const slotOf = new Map<string, number>();
    for (const mutation of request.collectCoverage) {
      for (const match of mutation.code.matchAll(/__oximut_m3_hit__\?\.\("([a-f0-9]{64})"\)/g))
        if (!slotOf.has(match[1])) slotOf.set(match[1], slotOf.size);
      for (const id of switchedIds(mutation.code)) if (!slotOf.has(id)) slotOf.set(id, slotOf.size);
    }
    const rows: (number | Uint32Array | undefined)[] = new Array(slotOf.size);
    const outside = new Uint8Array(slotOf.size);
    // The test files whose workers hit a mutant while no test ran; a mutant hit by a
    // stream that cannot name its file keeps no list, so it runs the full suite.
    const suiteFiles = new Set(tests.map((test) => test.file));
    const outsideFiles: (Set<string> | undefined)[] = new Array(slotOf.size);
    const unnamed = new Uint8Array(slotOf.size);
    let bitBytes = 0;
    let ready = 0;
    // A stream whose files did not all report their counts leaves every count unknown.
    let countsKnown = true;
    const counts = new Map<string, number>();
    try {
      const streams = readdirSync(this.directory as string)
        .sort()
        .map((file) => join(this.directory as string, file));
      // Check the aggregate size before loading any stream into memory.
      const size = streams.reduce((total, file) => total + statSync(file).size, 0);
      if (size > MAX_PROBE_BYTES) throw new Error('probe-record-limit');
      for (const file of streams) {
        const data = readFileSync(file);
        // Mutant slots of this stream's current setup, in the order its recorder first
        // saw them. Every setup installs a fresh recorder whose indices restart at zero.
        let table: number[] = [];
        // The slots this stream hit outside a test while it still named one file, to be
        // un-named if it proves to have run a second file.
        const streamOutside: number[] = [];
        // The test file this stream's worker ran, if it named one the suite has.
        let streamFile: string | undefined;
        let readies = 0;
        let streamReady = 0;
        let streamCounted = 0;
        for (let start = 0; start < data.length; ) {
          let end = data.indexOf(10, start);
          if (end < 0) end = data.length;
          const line = data.toString('utf8', start, end);
          start = end + 1;
          if (!line) continue;
          const record = JSON.parse(line) as {
            ready?: boolean;
            file?: string | null;
            incomplete?: string;
            ids?: string[];
            outside?: number[];
            test?: string | null;
            hits?: number[];
            counts?: Record<string, number>;
          };
          if (record.counts) {
            streamCounted++;
            for (const [id, count] of Object.entries(record.counts))
              counts.set(id, (counts.get(id) ?? 0) + count);
          } else if (record.ready) {
            ready++;
            table = [];
            // A worker that set up twice ran two files: neither can be named, and what it
            // hit outside a test before this point no longer names its file either.
            const named = typeof record.file === 'string' ? resolve(record.file) : undefined;
            streamFile = ++readies === 1 && named && suiteFiles.has(named) ? named : undefined;
            if (readies > 1) for (const slot of streamOutside) unnamed[slot] = 1;
            streamReady++;
          } else if (record.incomplete) {
            reasons.add(record.incomplete);
          } else if (record.ids) {
            for (const id of record.ids) {
              const slot = slotOf.get(id);
              if (slot === undefined) reasons.add('unknown-probe');
              table.push(slot ?? -1);
            }
          } else if (record.outside) {
            for (const index of record.outside) {
              const slot = table[index];
              if (slot === undefined) reasons.add('missing-or-invalid-probe-records');
              else if (slot >= 0) {
                outside[slot] = 1;
                if (readies === 1) streamOutside.push(slot);
                if (streamFile === undefined) unnamed[slot] = 1;
                else {
                  const named = outsideFiles[slot] ?? new Set<string>();
                  outsideFiles[slot] = named.add(streamFile);
                }
              }
            }
          } else if (record.hits) {
            const at = typeof record.test === 'string' ? position.get(record.test) : undefined;
            if (at === undefined) reasons.add('unknown-test-identity');
            for (const index of record.hits) {
              const slot = table[index];
              if (slot === undefined) reasons.add('missing-or-invalid-probe-records');
              else if (slot >= 0 && at !== undefined) {
                let row = rows[slot];
                if (row === undefined) {
                  bitBytes += words * 4;
                  if (bitBytes > MAX_BIT_BYTES) throw new Error('probe-record-limit');
                  rows[slot] = at;
                  continue;
                }
                if (typeof row === 'number') {
                  if (row === at) continue;
                  const first = row;
                  row = rows[slot] = new Uint32Array(words);
                  row[first >>> 5] |= 1 << (first & 31);
                }
                row[at >>> 5] |= 1 << (at & 31);
              }
            }
          } else {
            throw new Error('unknown probe record');
          }
        }
        if (streamCounted < streamReady) countsKnown = false;
      }
    } catch (error) {
      reasons.add(
        error instanceof Error && error.message === 'probe-record-limit'
          ? 'probe-record-limit'
          : 'missing-or-invalid-probe-records',
      );
    }
    if (ready !== modules.length) reasons.add('incomplete-setup-installation');
    const complete = result.outcome === 'passed' && reasons.size === 0;
    // Few hits stay explicit ids; many become index runs (the CLI reads either).
    let pairs = 0;
    for (const row of rows) {
      if (typeof row === 'number') pairs++;
      else if (row) for (const word of row) pairs += popcount(word);
    }
    const explicit = pairs <= MAX_EXPLICIT_PAIRS;
    const encode = rangeEncoder(tests.length);
    return {
      complete,
      tests,
      hits: [...slotOf.keys()].map((mutantId, slot) => {
        const row = rows[slot];
        const hit: Coverage['hits'][number] = {
          mutantId,
          tests: [],
          outsideTest: outside[slot] === 1,
        };
        const files = outsideFiles[slot];
        // When every file did, the full suite runs with or without the list, which would
        // repeat every path for every mutant.
        if (files && !unnamed[slot] && [...suiteFiles].some((file) => !files.has(file)))
          hit.outsideFiles = [...files].sort();
        if (row === undefined) return hit;
        if (typeof row === 'number') {
          if (explicit) hit.tests.push(tests[row].id);
          else hit.testRanges = [[row, row]];
        } else if (explicit)
          hit.tests = positions(row, tests.length)
            .map((at) => tests[at].id)
            .sort();
        else hit.testRanges = encode(row);
        return hit;
      }),
      reasons: [...reasons].sort(),
      // Only whole counts bound a lane's hits: one missing report leaves all unknown.
      // A stream reports each mutant it evaluated; the sum over streams is what is kept
      // when it is high, as a mutant's lane limit is the floor below that.
      ...(ready > 0 && countsKnown
        ? {
            hitCounts: Object.fromEntries([...counts].filter(([, count]) => count > COUNTS_ABOVE)),
            moduleEvaluations: moduleEvaluations(request.collectCoverage, counts),
          }
        : {}),
    };
  }

  close(): void {
    delete process.env.OXIMUT_M3_COVERAGE;
    if (this.directory) rmSync(this.directory, { recursive: true, force: true });
    this.directory = undefined;
  }
}
