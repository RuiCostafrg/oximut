import assert from 'node:assert/strict';
import { appendFileSync, mkdtempSync, readFileSync, readdirSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import test from 'node:test';
import { MAX_RESPONSE_BYTES } from '../protocol.mjs';
import { indexProbes, SelectionSupport, selectedSpecification } from '../m3-selection.ts';

test('probe lookup keeps the first resolved match and distinguishes empty from absent', () => {
  assert.equal(indexProbes(undefined), undefined);
  assert.equal(indexProbes([]).size, 0);
  const first = { file: 'src/example.ts' };
  const absolute = resolve(first.file);
  const other = { file: 'src/other.ts' };
  const probes = indexProbes([first, { file: absolute }, other]);
  assert.equal(probes.size, 2);
  assert.equal(probes.get(absolute), first);
  assert.equal(probes.get(resolve(other.file)), other);
  assert.equal(probes.get(resolve('missing.ts')), undefined);
});

const root = '/project';
const id = (index) => index.toString(16).padStart(64, '0');

/** A Vitest stand-in with the configuration the support inspects, and modules of tests. */
function fakeVitest() {
  return {
    projects: [
      {
        config: {
          setupFiles: [],
          globalSetup: [],
          environment: 'node',
          server: { deps: { external: [] } },
          sequence: { shuffle: false },
        },
        vite: { config: { plugins: [] } },
      },
    ],
  };
}
function moduleOf(
  file,
  count,
  { name = (index) => `case ${index} handles an ordinary example`, duration } = {},
) {
  return {
    moduleId: `${root}/${file}.test.ts`,
    children: {
      allTests: () =>
        Array.from({ length: count }, (_, index) => ({
          // Vitest ids: a hash per file, then the test's position.
          id: `${file}_0_${index}`,
          fullName: `suite ${file} > ${name(index)}`,
          options: {},
          result: () => ({ state: 'passed' }),
          diagnostic: () => (duration === undefined ? undefined : { duration: duration(index) }),
        })),
    },
  };
}
function collecting(mutants) {
  return {
    collectCoverage: mutants.map((mutant) => ({
      id: 'probes',
      file: `${root}/source-${mutant}.ts`,
      code: `export const f = () => (globalThis.__oximut_m3_hit__?.("${id(mutant)}"), 1);`,
      map: {},
    })),
  };
}
/** Plays what one test worker's probe wrote: its own stream of lines. */
function stream(directory, name, lines) {
  appendFileSync(
    join(directory, `${name}.jsonl`),
    `${lines.map((line) => JSON.stringify(line)).join('\n')}\n`,
  );
}
function begin(request) {
  const support = new SelectionSupport();
  const vitest = fakeVitest();
  support.begin(vitest, request);
  for (const probe of request.collectCoverage) support.observed.add(probe.file);
  return { support, vitest, directory: process.env.OXIMUT_M3_COVERAGE };
}
const expandRuns = (coverage, hit) =>
  hit.testRanges.flatMap(([first, last]) =>
    coverage.tests.slice(first, last + 1).map((candidate) => candidate.id),
  );

test('hits are read from batched streams, with their test and outside-test attribution', () => {
  const request = collecting([0, 1, 2, 3]);
  const { support, vitest, directory } = begin(request);
  try {
    const modules = [moduleOf('a', 2), moduleOf('b', 2)];
    // Two workers (one per file). Mutant 3 is never hit; mutant 2 only while a file loads.
    stream(directory, '1-0', [
      { ready: true },
      { ids: [id(2), id(0)] },
      { outside: [0] },
      { test: 'a_0_1', hits: [1] },
    ]);
    stream(directory, '2-0', [
      { ready: true },
      { ids: [id(0), id(1)] },
      { test: 'b_0_0', hits: [0, 1] },
      { test: 'b_0_1', hits: [0] },
    ]);
    const result = { outcome: 'passed' };
    const { coverage } = support.finish(vitest, request, modules, result);
    assert.deepEqual(coverage.reasons, []);
    assert.equal(coverage.complete, true);
    assert.deepEqual(
      coverage.tests.map((candidate) => candidate.id),
      ['a_0_0', 'a_0_1', 'b_0_0', 'b_0_1'],
    );
    const hits = new Map(coverage.hits.map((hit) => [hit.mutantId, hit]));
    assert.deepEqual(hits.get(id(0)).tests, ['a_0_1', 'b_0_0', 'b_0_1']);
    assert.deepEqual(hits.get(id(1)).tests, ['b_0_0']);
    assert.equal(hits.get(id(2)).outsideTest, true);
    assert.deepEqual(hits.get(id(2)).tests, []);
    // Never hit: an explicit empty entry, not a missing record.
    assert.deepEqual(hits.get(id(3)), { mutantId: id(3), tests: [], outsideTest: false });
  } finally {
    support.close();
  }
});

test('the files that hit a mutant outside tests are listed only when some did not', () => {
  const request = collecting([0, 1]);
  const { support, vitest, directory } = begin(request);
  try {
    const modules = [moduleOf('a', 1), moduleOf('b', 1)];
    for (const [name, outside] of [
      ['a', [0, 1]],
      ['b', [0]],
    ])
      stream(directory, `${name}-0`, [
        { ready: true, file: `${root}/${name}.test.ts` },
        { ids: [id(0), id(1)] },
        { outside },
      ]);
    const { coverage } = support.finish(vitest, request, modules, { outcome: 'passed' });
    assert.deepEqual(coverage.reasons, []);
    const hits = new Map(coverage.hits.map((hit) => [hit.mutantId, hit]));
    // No list selects the full suite, which is what a list of every file would select.
    assert.equal(hits.get(id(0)).outsideTest, true);
    assert.equal(hits.get(id(0)).outsideFiles, undefined);
    assert.deepEqual(hits.get(id(1)).outsideFiles, [`${root}/a.test.ts`]);
  } finally {
    support.close();
  }
});

test('a switched module lists the ids its probes report, hit or not', () => {
  const request = collecting([0]);
  // The shape crates/instrument's `helpers` writes: every id once, probes by position.
  request.collectCoverage[0].code = `export const f = () => (__oxp(0), 1);
function __oxn() { return __oxn.ids ??= "${id(0)} ${id(1)}".split(" "); } function __oxp(n) { globalThis.__oximut_m3_hit__?.(__oxn()[n]); }`;
  const { support, vitest, directory } = begin(request);
  try {
    stream(directory, '1-0', [{ ready: true }, { ids: [id(0)] }, { test: 'a_0_0', hits: [0] }]);
    const { coverage } = support.finish(vitest, request, [moduleOf('a', 1)], { outcome: 'passed' });
    assert.equal(coverage.complete, true);
    const hits = new Map(coverage.hits.map((hit) => [hit.mutantId, hit]));
    assert.deepEqual(hits.get(id(0)).tests, ['a_0_0']);
    assert.deepEqual(hits.get(id(1)), { mutantId: id(1), tests: [], outsideTest: false });
  } finally {
    support.close();
  }
});

test('a worker that sets up twice restarts its mutant indices and names no file', () => {
  const request = collecting([0, 1, 2]);
  const { support, vitest, directory } = begin(request);
  try {
    const modules = [moduleOf('a', 1), moduleOf('b', 1)];
    // One worker ran both files; each setup's recorder numbers its mutants from zero.
    stream(directory, '1-0', [
      { ready: true, file: `${root}/a.test.ts` },
      { ids: [id(0), id(1)] },
      { outside: [0] },
      { ready: true, file: `${root}/b.test.ts` },
      { ids: [id(2), id(1)] },
      { test: 'b_0_0', hits: [0, 1] },
    ]);
    const { coverage } = support.finish(vitest, request, modules, { outcome: 'passed' });
    assert.deepEqual(coverage.reasons, []);
    const hits = new Map(coverage.hits.map((hit) => [hit.mutantId, hit]));
    // Index 0 of the second setup is mutant 2, not mutant 0 of the first.
    assert.deepEqual(hits.get(id(2)).tests, ['b_0_0']);
    assert.deepEqual(hits.get(id(1)).tests, ['b_0_0']);
    assert.deepEqual(hits.get(id(0)).tests, []);
    // Hit outside a test before the second setup: the file can no longer be named.
    assert.equal(hits.get(id(0)).outsideTest, true);
    assert.equal(hits.get(id(0)).outsideFiles, undefined);
  } finally {
    support.close();
  }
});

test('duplicate hits at position zero and promotions across words count distinct pairs', () => {
  for (const count of [19_999, 20_000]) {
    const request = collecting([0, 1]);
    const { support, vitest, directory } = begin(request);
    try {
      const suite = moduleOf('a', count);
      const ids = suite.children.allTests().map((candidate) => candidate.id);
      ids.sort((a, b) => a.localeCompare(b));
      stream(directory, '1', [
        { ready: true },
        { ids: [id(0), id(1)] },
        { test: ids[0], hits: [0, 0, 1] },
        { test: ids[0], hits: [0, 1] },
        { test: ids[32], hits: [1] },
        ...ids
          .filter((_, index) => index !== 0 && index !== 32)
          .map((test) => ({ test, hits: [1] })),
      ]);
      const { coverage } = support.finish(vitest, request, [suite], { outcome: 'passed' });
      assert.equal(coverage.complete, true);
      const [single, promoted] = coverage.hits;
      if (count === 19_999) {
        // Exactly 20,000 distinct pairs still use explicit ids.
        assert.deepEqual(single.tests, [ids[0]]);
        assert.deepEqual(promoted.tests, ids.sort());
        assert.equal(single.testRanges, undefined);
      } else {
        assert.deepEqual(single.tests, []);
        assert.deepEqual(single.testRanges, [[0, 0]]);
        assert.deepEqual(promoted.testRanges, [[0, count - 1]]);
        for (const { testRanges } of [single, promoted]) {
          assert.equal(Object.isFrozen(testRanges), false);
          assert.equal(Object.isFrozen(testRanges[0]), false);
        }
      }
    } finally {
      support.close();
    }
  }
});

test('fragmented rows stay exact across repeats, last-word changes and eviction', () => {
  // A and B alternate. C differs from A only in the partial final word.
  const patterns = ['A', 'B', 'A', 'B', 'C', 'A', 'C', 'B', 'A', 'B'];
  const slots = patterns.map((_, slot) => slot);
  const request = collecting(slots);
  const { support, vitest, directory } = begin(request);
  try {
    const suite = moduleOf('a', 4097);
    const ids = suite.children.allTests().map((candidate) => candidate.id);
    ids.sort((a, b) => a.localeCompare(b));
    const expected = {
      A: ids.filter((_, i) => i % 2 === 0),
      B: ids.filter((_, i) => i % 2 === 1),
    };
    expected.C = expected.A.slice(0, -1);
    stream(directory, '1', [
      { ready: true },
      { ids: slots.map(id) },
      ...ids.map((test, i) => ({
        test,
        hits: slots.filter((slot) => {
          if (patterns[slot] === 'B') return i % 2 === 1;
          return i % 2 === 0 && (patterns[slot] === 'A' || i < 4096);
        }),
      })),
    ]);
    // A failed file write must leave immutable ranges in the inline response.
    const job = { ...request, kind: 'baseline', coverageDir: join(directory, 'missing') };
    const { coverage } = support.finish(vitest, job, [suite], { outcome: 'passed' });
    assert.equal(coverage.complete, true);
    for (const slot of slots) {
      assert.deepEqual(expandRuns(coverage, coverage.hits[slot]), expected[patterns[slot]]);
    }
    const file = support.finish(vitest, { ...job, coverageDir: directory }, [suite], {
      outcome: 'passed',
    });
    assert.equal(file.coverage, undefined);
    assert.equal(
      readFileSync(join(directory, file.coverageFile), 'utf8'),
      JSON.stringify(coverage),
    );
    const rows = coverage.hits.map((hit) => hit.testRanges);
    assert.strictEqual(rows[0], rows[2]);
    assert.strictEqual(rows[1], rows[3]);
    assert.strictEqual(rows[4], rows[6]);
    assert.notStrictEqual(rows[0], rows[5]); // C evicted A.
    assert.notStrictEqual(rows[1], rows[7]); // Reloading A evicted B.
    const ranges = rows[0];
    assert.throws(() => ranges.push([0, 0]), TypeError);
    assert.throws(() => {
      ranges[0][1] = 1;
    }, TypeError);
  } finally {
    support.close();
  }
});

test('a malformed or truncated record after a singleton leaves coverage incomplete', () => {
  for (const tail of ['{"test":"a_0_1","hits":[0', '{"test":"a_0_1","hits":[1]}\n']) {
    const request = collecting([0]);
    const { support, vitest, directory } = begin(request);
    try {
      stream(directory, '1', [{ ready: true }, { ids: [id(0)] }, { test: 'a_0_0', hits: [0] }]);
      appendFileSync(join(directory, '1.jsonl'), tail);
      const { coverage } = support.finish(vitest, request, [moduleOf('a', 2)], {
        outcome: 'passed',
      });
      assert.equal(coverage.complete, false);
      assert.deepEqual(coverage.reasons, ['missing-or-invalid-probe-records']);
      assert.deepEqual(coverage.hits[0].tests, ['a_0_0']);
    } finally {
      support.close();
    }
  }
});

test('records that name nothing known make attribution incomplete', () => {
  for (const [lines, reason] of [
    [[{ ids: [id(9)] }], 'unknown-probe'],
    [[{ ids: [id(0)] }, { test: 'nope', hits: [0] }], 'unknown-test-identity'],
    [[{ test: 'a_0_0', hits: [4] }], 'missing-or-invalid-probe-records'],
    [[{ surprise: 1 }], 'missing-or-invalid-probe-records'],
    [[{ incomplete: 'source-reflection' }], 'source-reflection'],
  ]) {
    const request = collecting([0]);
    const { support, vitest, directory } = begin(request);
    try {
      stream(directory, '1-0', [{ ready: true }, ...lines]);
      const { coverage } = support.finish(vitest, request, [moduleOf('a', 1)], {
        outcome: 'passed',
      });
      assert.equal(coverage.complete, false, reason);
      assert.deepEqual(coverage.reasons, [reason]);
    } finally {
      support.close();
    }
  }
});

test('a suite of 25,000 tests keeps its hits as runs and its coverage goes to a file', () => {
  const files = 500;
  const perFile = 50;
  const mutants = Array.from({ length: 40 }, (_, index) => index);
  const request = { ...collecting(mutants), kind: 'baseline' };
  const { support, vitest, directory } = begin(request);
  const outputs = mkdtempSync(join(tmpdir(), 'oximut-coverage-test-'));
  try {
    const modules = Array.from({ length: files }, (_, file) =>
      moduleOf(`f${String(file).padStart(4, '0')}`, perFile),
    );
    // Each file's worker: mutant 0 is hit by every test (it loads with a shared module),
    // mutant 1 only by the first test of file 7, the others by nothing.
    for (let file = 0; file < files; file++) {
      const name = String(file).padStart(4, '0');
      const lines = [{ ready: true }, { ids: [id(0), id(1)] }];
      for (let index = 0; index < perFile; index++) {
        const hits = file === 7 && index === 0 ? [0, 1] : [0];
        lines.push({ test: `f${name}_0_${index}`, hits });
      }
      stream(directory, `${file}-0`, lines);
    }
    const result = {
      outcome: 'passed',
      tests: { passed: files * perFile, failed: 0, skipped: 0 },
      errors: [],
    };
    const response = support.finish(vitest, { ...request, coverageDir: outputs }, modules, result);
    assert.equal(response.coverage, undefined);
    assert.match(response.coverageFile, /^coverage-\d+-\d+\.json$/);
    assert.ok(Buffer.byteLength(JSON.stringify(response)) < MAX_RESPONSE_BYTES);
    assert.deepEqual(readdirSync(outputs), [response.coverageFile]);
    const text = readFileSync(join(outputs, response.coverageFile), 'utf8');
    assert.ok(Buffer.byteLength(text) > 2 * MAX_RESPONSE_BYTES);
    const coverage = JSON.parse(text);
    assert.equal(coverage.complete, true, JSON.stringify(coverage.reasons));
    assert.equal(coverage.tests.length, 25_000);
    const hits = new Map(coverage.hits.map((hit) => [hit.mutantId, hit]));
    // Past the explicit limit, hits are index runs: a few of them however many tests.
    assert.deepEqual(hits.get(id(0)).tests, []);
    assert.deepEqual(hits.get(id(0)).testRanges, [[0, 24_999]]);
    assert.deepEqual(expandRuns(coverage, hits.get(id(1))), ['f0007_0_0']);
    assert.equal(coverage.tests[hits.get(id(1)).testRanges[0][0]].file, `${root}/f0007.test.ts`);
    assert.deepEqual(hits.get(id(2)).testRanges ?? [], []);
    assert.equal(hits.size, 40);
  } finally {
    support.close();
    rmSync(outputs, { recursive: true, force: true });
  }
});

test('the inventory carries test durations when Vitest reports them', () => {
  const request = collecting([0]);
  const { support, vitest, directory } = begin(request);
  try {
    const modules = [
      moduleOf('a', 2, { duration: (index) => index + 0.25 }),
      // No test diagnostics at all.
      moduleOf('c', 1),
    ];
    stream(directory, '1-0', [{ ready: true }, { ids: [id(0)] }, { test: 'a_0_0', hits: [0] }]);
    stream(directory, '2-0', [{ ready: true }]);
    const { coverage } = support.finish(vitest, request, modules, { outcome: 'passed' });
    assert.deepEqual(coverage.reasons, []);
    assert.deepEqual(
      coverage.tests.map((candidate) => candidate.durationMs),
      [1, 2, undefined],
    );
  } finally {
    support.close();
  }
});

test('per-test selection filters a specification to its covering test names, and only that', () => {
  const created = [];
  const spec = {
    moduleId: `${root}/a.test.ts`,
    project: {
      createSpecification: (moduleId, options) => {
        created.push([moduleId, options]);
        return { filtered: true, moduleId, ...options };
      },
    },
  };
  const selection = (fileTests) => ({ mode: 'files', files: [spec.moduleId], fileTests });
  assert.equal(selectedSpecification(spec, undefined), spec);
  assert.equal(selectedSpecification(spec, selection(undefined)), spec);
  assert.equal(selectedSpecification(spec, selection({ [`${root}/other.test.ts`]: ['x'] })), spec);
  assert.equal(created.length, 0);
  const narrowed = selectedSpecification(
    spec,
    selection({ [spec.moduleId]: ['suite a > case 1'] }),
  );
  assert.deepEqual(created, [[spec.moduleId, { testNames: ['suite a > case 1'] }]]);
  assert.equal(narrowed.filtered, true);
});

test('hit counts are summed over streams and kept only for mutants evaluated often', () => {
  const request = collecting([0, 1]);
  const { support, vitest, directory } = begin(request);
  try {
    // Mutant 0 is evaluated 600 times in each of two workers: often only in sum.
    stream(directory, '1-0', [{ ready: true }, { counts: { [id(0)]: 600, [id(1)]: 5 } }]);
    stream(directory, '2-0', [{ ready: true }, { counts: { [id(0)]: 600 } }]);
    const { coverage } = support.finish(vitest, request, [moduleOf('a', 1), moduleOf('b', 1)], {
      outcome: 'passed',
    });
    assert.deepEqual(coverage.hitCounts, { [id(0)]: 1200 });
  } finally {
    support.close();
  }
});

test('the evaluations of a module are the sum over its mutants and streams', () => {
  const request = collecting([0, 1]);
  const switched = (file, ids) => ({
    ...request.collectCoverage[0],
    file,
    code: `function __oxn() { return __oxn.ids ??= "${ids.map(id).join(' ')}".split(" "); }`,
  });
  request.collectCoverage = [switched('/often.ts', [0, 1]), switched('/seldom.ts', [2])];
  const { support, vitest, directory } = begin(request);
  try {
    stream(directory, '1-0', [{ ready: true }, { counts: { [id(0)]: 26000, [id(2)]: 30000 } }]);
    stream(directory, '2-0', [{ ready: true }, { counts: { [id(0)]: 1, [id(1)]: 4000 } }]);
    const { coverage } = support.finish(vitest, request, [moduleOf('a', 1), moduleOf('b', 1)], {
      outcome: 'passed',
    });
    assert.deepEqual(coverage.moduleEvaluations, { '/often.ts': 30001 });
  } finally {
    support.close();
  }
});

test('one stream that did not report its counts leaves every hit count unknown', () => {
  const request = collecting([0]);
  const { support, vitest, directory } = begin(request);
  try {
    stream(directory, '1-0', [{ ready: true }, { counts: { [id(0)]: 5000 } }]);
    stream(directory, '2-0', [{ ready: true }, { ready: true }, { counts: { [id(0)]: 5000 } }]);
    const { coverage } = support.finish(vitest, request, [moduleOf('a', 1), moduleOf('b', 1)], {
      outcome: 'passed',
    });
    assert.equal(coverage.hitCounts, undefined);
  } finally {
    support.close();
  }
});
