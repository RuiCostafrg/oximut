import assert from 'node:assert/strict';
import { execFile } from 'node:child_process';
import { mkdtempSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import test from 'node:test';
import { promisify } from 'node:util';
import * as runtime from '../protocol.mjs';
import * as compatibility from '../protocol.ts';

const exec = promisify(execFile);
const baseline = {
  protocol: 1,
  runId: 'run',
  jobId: 'job',
  generation: 0,
  kind: 'baseline',
  root: '/project',
  config: '/project/vitest.config.ts',
  deadlineMs: 1,
  mutation: null,
};
const mutation = {
  id: 'mutation',
  file: '/project/source.ts',
  code: '',
  map: { version: 3, sources: ['source.ts'], mappings: '' },
};
const mutant = { ...baseline, kind: 'mutant', mutation };
const selection = {
  mode: 'files',
  files: ['/project/sample.test.ts'],
  selectedTests: 1,
  totalTests: 2,
  reasons: [],
};

test('protocol runtime and outer index load in a fresh process with TS stripping disabled', async () => {
  const { stdout } = await exec(process.execPath, [
    '--no-experimental-strip-types',
    '--input-type=module',
    '-e',
    `const protocol = await import(${JSON.stringify(new URL('../protocol.mjs', import.meta.url).href)});
     const adapter = await import(${JSON.stringify(new URL('../index.mjs', import.meta.url).href)});
     protocol.validateRequest(${JSON.stringify(baseline)});
     console.log(typeof adapter.openController);`,
  ]);
  assert.equal(stdout, 'function\n');
  // Control: the flag must actually prevent loading the retained TS API.
  await assert.rejects(
    exec(process.execPath, [
      '--no-experimental-strip-types',
      '--input-type=module',
      '-e',
      `await import(${JSON.stringify(new URL('../protocol.ts', import.meta.url).href)});`,
    ]),
    /ERR_UNKNOWN_FILE_EXTENSION/,
  );
});

test('TS compatibility exports use the same runtime implementation and byte limits', () => {
  assert.equal(compatibility.validateRequest, runtime.validateRequest);
  assert.equal(compatibility.envelope, runtime.envelope);
  assert.equal(compatibility.MAX_REQUEST_BYTES, runtime.MAX_REQUEST_BYTES);
  assert.equal(compatibility.MAX_RESPONSE_BYTES, runtime.MAX_RESPONSE_BYTES);
  assert.equal(runtime.MAX_REQUEST_BYTES, 8 * 1024 * 1024);
  assert.equal(runtime.MAX_RESPONSE_BYTES, 1024 * 1024);
});

const filtered = {
  mode: 'files',
  files: ['/project/sample.test.ts', '/project/other.test.ts'],
  fileTests: { '/project/sample.test.ts': ['a_0_1', 'a_0_2'] },
  selectedTests: 4,
  filteredTests: 3,
  totalTests: 9,
  reasons: [],
};

test('per-test selections validate their filters and count run plus filtered tests', () => {
  assert.equal(runtime.validateRequest({ ...mutant, selection: filtered }), undefined);
  for (const bad of [
    // A filter for a file the selection does not run, or with no test, or with duplicates.
    { ...filtered, fileTests: { '/project/elsewhere.test.ts': ['a_0_1'] } },
    { ...filtered, fileTests: { '/project/sample.test.ts': [] } },
    { ...filtered, fileTests: { '/project/sample.test.ts': ['a_0_1', 'a_0_1'] } },
    { ...filtered, fileTests: { '/project/sample.test.ts': [''] } },
    { ...filtered, fileTests: { '/project/sample.test.ts': [1] } },
    { ...filtered, fileTests: [] },
    // Filters need a count of what they leave out; and more tests cannot be reported than exist.
    { ...filtered, filteredTests: undefined },
    { ...filtered, filteredTests: 0 },
    { ...filtered, filteredTests: 6 },
    { ...filtered, filteredTests: 1.5 },
    // More filtered ids than tests that run.
    { ...filtered, selectedTests: 1 },
    // A count of filtered tests without a filter, or filters in full mode.
    { ...selection, filteredTests: 1 },
    { ...filtered, mode: 'full', files: [], selectedTests: 9 },
  ])
    assert.throws(() => runtime.validateRequest({ ...mutant, selection: bad }), {
      message: 'Invalid test selection',
    });
});

test('a passing run must report the selected tests passed and every other test skipped', () => {
  const matches = runtime.selectionMatches;
  assert.equal(matches({ selectedTests: 2 }, { passed: 2, failed: 0, skipped: 0 }), true);
  assert.equal(
    matches({ selectedTests: 2, expectedSkipped: 1 }, { passed: 1, failed: 0, skipped: 1 }),
    true,
  );
  // Per-test: the filtered tests are reported skipped in addition to the selected ones.
  const selected = { selectedTests: 4, filteredTests: 3, expectedSkipped: 0 };
  assert.equal(matches(selected, { passed: 4, failed: 0, skipped: 3 }), true);
  // The filter did not apply (everything ran), or hit different tests.
  assert.equal(matches(selected, { passed: 7, failed: 0, skipped: 0 }), false);
  assert.equal(matches(selected, { passed: 3, failed: 0, skipped: 3 }), false);
  assert.equal(matches(selected, { passed: 4, failed: 0, skipped: 2 }), false);
});

test('validation accepts existing boundary, mutation, coverage and selection requests unchanged', () => {
  for (const value of [
    baseline,
    {
      ...baseline,
      runId: 'r'.repeat(1024),
      jobId: 'j'.repeat(1024),
      generation: Number.MAX_SAFE_INTEGER,
      deadlineMs: 2147483647,
    },
    mutant,
    { ...baseline, collectCoverage: [] },
    { ...baseline, collectCoverage: [mutation] },
    { ...mutant, selection },
    { ...mutant, selection: { ...selection, expectedSkipped: 0 } },
    { ...mutant, selection: { ...selection, expectedSkipped: 1 } },
    { ...mutant, selection: { ...selection, mode: 'full', files: [], totalTests: 1 } },
    { ...baseline, resident: [mutation] },
    { ...baseline, collectCoverage: [mutation], resident: [mutation] },
    { ...mutant, resident: [mutation, { ...mutation, file: '/project/other.ts' }], selection },
  ]) {
    const before = structuredClone(value);
    assert.equal(runtime.validateRequest(value), undefined);
    assert.deepEqual(value, before);
  }
});

function compactLaneRequest() {
  return {
    ...mutant,
    deadlineMs: 1001,
    resident: [mutation],
    lanes: [
      { ...mutant, selection },
      { ...mutant, jobId: 'lane2', generation: 1, mutation: { ...mutation, id: 'mutant2' } },
    ],
  };
}

test('compact lane decoding restores exact values and aliases instead of stringifying repeats', () => {
  const compact = JSON.parse(JSON.stringify(compactLaneRequest()));
  const expanded = structuredClone(compact);
  for (const lane of expanded.lanes) lane.resident = structuredClone(expanded.resident);
  runtime.restoreLaneResidents(compact);
  assert.deepEqual(compact, expanded);
  for (const lane of compact.lanes) assert.equal(lane.resident, compact.resident);

  let strings = 0;
  for (const request of [expanded, compact]) {
    for (const set of new Set([request.resident, ...request.lanes.map((lane) => lane.resident)])) {
      Object.defineProperty(set, 'toJSON', {
        value() {
          strings++;
          return [...this];
        },
      });
    }
  }
  runtime.validateRequest(expanded);
  assert.equal(strings, 4);
  runtime.validateRequest(compact);
  assert.equal(strings, 4);
});

test('compact lanes validate the shared array again on each request', () => {
  const batch = structuredClone(compactLaneRequest());
  runtime.restoreLaneResidents(batch);
  runtime.validateRequest(batch);
  batch.resident.push({ ...mutation, file: '/project/./source.ts' });
  assert.throws(() => runtime.validateRequest(batch), /Duplicate resident transform file/);
});

test('a valid first lane cannot hide invalid later jobs or distinct resident arrays', () => {
  for (const [fields, error] of [
    [{ workers: 0 }, /Invalid workers/],
    [{ selection: {} }, /Invalid test selection/],
    [{ mutation: null }, /Invalid mutation/],
    [{ resident: [null] }, /Invalid mutation/],
    [{ resident: [{ ...mutation, code: 'different' }] }, /identical resident modules/],
  ]) {
    const batch = structuredClone(compactLaneRequest());
    runtime.restoreLaneResidents(batch);
    Object.assign(batch.lanes[1], fields);
    assert.throws(() => runtime.validateRequest(batch), error);
  }
});

test('compact lanes resolve mutation references against the resident modules', () => {
  const batch = JSON.parse(JSON.stringify(compactLaneRequest()));
  const expanded = structuredClone(batch);
  for (const lane of batch.lanes)
    lane.mutation = { id: lane.mutation.id, file: lane.mutation.file, code: '', map: null };
  runtime.restoreLaneResidents(batch);
  for (const lane of expanded.lanes) lane.resident = structuredClone(expanded.resident);
  // The restored lanes are the expanded ones; map and code are shared, not copied.
  assert.deepEqual(batch, expanded);
  for (const lane of batch.lanes) {
    assert.equal(lane.mutation.map, batch.resident[0].map);
    assert.equal(lane.mutation.code, batch.resident[0].code);
  }
  runtime.validateRequest(batch);
  // A reference to a module that is not resident cannot be resolved.
  const dangling = JSON.parse(JSON.stringify(compactLaneRequest()));
  dangling.lanes[1].mutation = {
    ...dangling.lanes[1].mutation,
    file: '/other.ts',
    code: '',
    map: null,
  };
  assert.throws(
    () => runtime.restoreLaneResidents(dangling),
    /Lane mutation references a module that is not resident/,
  );
});

test('compact lane messages still enforce shape and expanded request constraints', () => {
  const batch = compactLaneRequest();
  for (const bad of [
    { lanes: undefined },
    { lanes: [] },
    { lanes: [null] },
    { lanes: Array(1025).fill(mutant) },
    { lanes: [{ ...mutant, resident: null }] },
    { lanes: [{ ...mutant, resident: batch.resident }] },
    { resident: undefined },
    { resident: [] },
    { resident: {} },
  ]) {
    assert.throws(
      () => runtime.restoreLaneResidents({ ...batch, ...bad }),
      /Invalid shared lane resident encoding/,
    );
  }
  for (const [bad, message] of [
    [{ lanes: [{ ...mutant, root: '/other' }] }, /Invalid lane assignment/],
    [{ lanes: [{ ...mutant, deadlineMs: 1002 }] }, /Invalid lane assignment/],
    [{ lanes: [{ ...mutant, deadlineMs: 0 }] }, /Invalid deadlineMs/],
    [{ lanes: [{ ...mutant, lanes: [] }] }, /Invalid lane assignment/],
    [{ lanes: [mutant, mutant] }, /Invalid lane assignment/],
    [
      { lanes: [{ ...mutant, selection: { ...selection, files: ['/other.ts'] } }] },
      /Invalid test selection/,
    ],
    [{ resident: [{ ...mutation, file: '/other.ts' }] }, /Mutation file must be inside root/],
    [
      { resident: [{ ...mutation, map: { ...mutation.map, version: 4 } }] },
      /Invalid version 3 source map/,
    ],
    [{ resident: [mutation, mutation] }, /Duplicate resident transform file/],
  ]) {
    const request = structuredClone({ ...batch, ...bad });
    runtime.restoreLaneResidents(request);
    assert.throws(() => runtime.validateRequest(request), message);
  }
});

test('lanes carry their own deadlines, none beyond the batch deadline', () => {
  // A mutant's deadline is derived from the tests it runs, so lanes differ.
  const batch = (...deadlines) => {
    const request = structuredClone(compactLaneRequest());
    request.lanes = deadlines.map((deadlineMs, index) => ({
      ...request.lanes[0],
      jobId: `lane-${index}`,
      mutation: { ...request.lanes[0].mutation, id: `lane-${index}` },
      deadlineMs,
    }));
    request.deadlineMs = 1001;
    runtime.restoreLaneResidents(request);
    return request;
  };
  runtime.validateRequest(batch(2, 1, 1001));
  assert.throws(() => runtime.validateRequest(batch(2, 1002)), /Invalid lane assignment/);
  assert.throws(() => runtime.validateRequest(batch(1001, 0)), /Invalid deadlineMs/);
});

test('validation preserves rejection order and exact diagnostic messages', () => {
  const cases = [];
  const add = (values, message) => {
    for (const value of values) cases.push([value, message]);
  };
  add([null, [], {}, { ...baseline, protocol: 2 }], 'Unsupported or missing protocol (expected 1)');
  for (const field of ['runId', 'jobId'])
    add(
      ['', 'x'.repeat(1025), 1, null].map((value) => ({ ...baseline, [field]: value })),
      'Invalid runId or jobId',
    );
  add(
    [-1, 0.5, Number.MAX_SAFE_INTEGER + 1, '0', null].map((generation) => ({
      ...baseline,
      generation,
    })),
    'Invalid generation',
  );
  add([{ ...baseline, kind: 'other' }], 'Invalid job kind');
  for (const field of ['root', 'config'])
    add(
      ['relative', '/nul\0path', null, 0].map((value) => ({ ...baseline, [field]: value })),
      `${field} must be an absolute path`,
    );
  add(
    [0, -1, 0.5, 2147483648, '1', null].map((deadlineMs) => ({ ...baseline, deadlineMs })),
    'Invalid deadlineMs',
  );
  add(
    [
      { ...baseline, mutation },
      { ...baseline, mutation: undefined },
    ],
    'Baseline mutation must be null',
  );
  add(
    [
      null,
      [],
      {},
      { ...mutation, id: '' },
      { ...mutation, code: null },
      { ...mutation, file: 'relative' },
      { ...mutation, file: '/project/nul\0file' },
      { ...mutation, map: [] },
    ].map((mutation) => ({ ...mutant, mutation })),
    'Invalid mutation',
  );
  add(
    ['/project', '/outside.ts', '/project/../escape.ts'].map((file) => ({
      ...mutant,
      mutation: { ...mutation, file },
    })),
    'Mutation file must be inside root',
  );
  add(
    [
      {},
      { ...mutation.map, version: 2 },
      { ...mutation.map, sources: [1] },
      { ...mutation.map, sources: null },
      { ...mutation.map, mappings: null },
    ].map((map) => ({ ...mutant, mutation: { ...mutation, map } })),
    'Invalid version 3 source map',
  );
  add(
    [
      { ...mutant, collectCoverage: [] },
      { ...baseline, collectCoverage: {} },
    ],
    'Coverage collection requires baseline probe transforms',
  );
  add([{ ...baseline, collectCoverage: [null] }], 'Invalid mutation');
  add(
    [{ ...baseline, collectCoverage: [{ ...mutation, file: '/outside.ts' }] }],
    'Mutation file must be inside root',
  );
  add(
    [{}, [], null, 'x'].map((resident) => ({ ...baseline, resident })),
    'Resident transforms must be a nonempty array',
  );
  add(
    [null, { ...mutation, id: '' }, { ...mutation, map: [] }].map((item) => ({
      ...mutant,
      resident: [item],
    })),
    'Invalid mutation',
  );
  add(
    [{ ...baseline, resident: [{ ...mutation, file: '/outside.ts' }] }],
    'Mutation file must be inside root',
  );
  add(
    [{ ...mutant, resident: [{ ...mutation, map: { ...mutation.map, version: 2 } }] }],
    'Invalid version 3 source map',
  );
  add(
    [
      { ...baseline, resident: [mutation, { ...mutation, id: 'other' }] },
      { ...mutant, resident: [mutation, { ...mutation, file: '/project/./source.ts' }] },
    ],
    'Duplicate resident transform file',
  );
  add([{ ...baseline, selection }], 'Invalid test selection');
  const selections = [null, {}, { ...selection, mode: 'none' }];
  for (const files of [
    [],
    ['/outside.ts'],
    ['/project'],
    ['relative'],
    ['/project/nul\0file'],
    [1],
    [selection.files[0], selection.files[0]],
  ])
    selections.push({ ...selection, files });
  for (const selectedTests of [0, -1, 0.5, '1', 3])
    selections.push({ ...selection, selectedTests });
  for (const totalTests of [0, 0.5, '2']) selections.push({ ...selection, totalTests });
  for (const expectedSkipped of [-1, 0.5, 2, '0'])
    selections.push({ ...selection, expectedSkipped });
  for (const reasons of [null, [1]]) selections.push({ ...selection, reasons });
  selections.push({ ...selection, mode: 'full' }, { ...selection, mode: 'full', files: [] });
  add(
    selections.map((selection) => ({ ...mutant, selection })),
    'Invalid test selection',
  );
  for (const [value, message] of cases)
    assert.throws(() => runtime.validateRequest(value), { name: 'Error', message });
});

test('diagnostic envelopes preserve identity fallbacks, result fields and error truncation', () => {
  const result = {
    outcome: 'failed',
    tests: { passed: 1, failed: 2, skipped: 3 },
    errors: Array.from({ length: 10 }, (_, index) => `${index}${'x'.repeat(3000)}`),
    coverage: { complete: false, tests: [], hits: [], reasons: ['incomplete'] },
  };
  const before = structuredClone(result);
  for (const value of [
    null,
    [],
    { runId: '', jobId: 'x'.repeat(1025), generation: -1 },
    { generation: '1' },
  ]) {
    assert.deepEqual(runtime.envelope(value, result), {
      protocol: 1,
      runId: '',
      jobId: '',
      generation: 0,
      ...result,
      errors: result.errors.slice(0, 8).map((error) => error.slice(0, 2048)),
    });
  }
  const response = runtime.envelope({ ...baseline, generation: Number.MAX_SAFE_INTEGER }, result);
  assert.equal(response.runId, baseline.runId);
  assert.equal(response.jobId, baseline.jobId);
  assert.equal(response.generation, Number.MAX_SAFE_INTEGER);
  assert.equal(response.errors.length, 8);
  assert.equal(response.errors[0].length, 2048);
  assert.deepEqual(result, before);
});

test('pool accepts only omitted or threads', () => {
  runtime.validateRequest(baseline);
  runtime.validateRequest({ ...baseline, pool: 'threads' });
  for (const pool of [null, 'forks', '', 1, [], {}])
    assert.throws(() => runtime.validateRequest({ ...baseline, pool }), {
      message: 'Invalid pool',
    });
});

test('worker limit is a bounded positive integer', () => {
  for (const workers of [1, 2, 1024]) runtime.validateRequest({ ...baseline, workers });
  for (const workers of [0, -1, 1.5, 1025, '2', null, Infinity])
    assert.throws(() => runtime.validateRequest({ ...baseline, workers }), /Invalid workers/);
});

test('bypassZygote is an optional boolean', () => {
  for (const bypassZygote of [true, false]) runtime.validateRequest({ ...mutant, bypassZygote });
  for (const bypassZygote of [1, 'true', null])
    assert.throws(
      () => runtime.validateRequest({ ...mutant, bypassZygote }),
      /Invalid bypassZygote/,
    );
});

test('shared lane batches reject every inconsistent assignment', () => {
  const lane = (jobId, extra = {}) => ({ ...mutant, jobId, ...extra });
  const batch = (lanes, extra = {}) => ({ ...mutant, jobId: 'batch', lanes, ...extra });
  const resident = [mutation];
  runtime.validateRequest(batch([lane('a'), lane('b')]));
  runtime.validateRequest(batch([lane('a'), lane('b')], { deadlineMs: 1001 }));
  runtime.validateRequest(batch([lane('a', { resident }), lane('b', { resident })], { resident }));
  for (const [request, message] of [
    [batch([lane('a'), lane('a')]), /Invalid lane assignment/],
    [batch([lane('a', { root: '/other' })]), /Invalid lane assignment/],
    [batch([lane('a', { config: '/other' })]), /Invalid lane assignment/],
    [batch([lane('a', { runId: 'other' })]), /Invalid lane assignment/],
    [batch([lane('a', { deadlineMs: 2 })]), /Invalid lane assignment/],
    [
      batch([lane('a'), lane('b', { deadlineMs: 10 })], { deadlineMs: 9 }),
      /Invalid lane assignment/,
    ],
    [batch([lane('a', { pool: 'threads' })]), /Invalid lane assignment/],
    [batch([lane('a', { collectCoverage: [mutation] })]), /Invalid lane assignment/],
    [batch([lane('a', { lanes: [lane('b')] })]), /Invalid lane assignment/],
    [batch([lane('a', { resident }), lane('b')], { resident }), /identical resident/],
    [batch([lane('a')], { pool: 'threads' }), /Invalid lane assignment/],
    [batch([lane('a')], { collectCoverage: [mutation] }), /Invalid shared controller lanes/],
    [batch([lane('a')], { kind: 'baseline', mutation: null }), /Invalid shared controller lanes/],
    [batch([]), /Invalid shared controller lanes/],
  ])
    assert.throws(() => runtime.validateRequest(request), message);
});

test('shared batches require every lane to use the same isolation pool', () => {
  const job = { ...mutant, resident: [mutation] };
  const batch = { ...job, lanes: [job, { ...job, jobId: 'second' }] };
  runtime.validateRequest(batch);
  const threads = { ...job, pool: 'threads' };
  runtime.validateRequest({ ...threads, lanes: [threads, { ...threads, jobId: 'second' }] });
  for (const invalid of [
    { ...batch, pool: 'threads' },
    { ...batch, lanes: [{ ...job, pool: 'threads' }] },
    { ...threads, lanes: [threads, { ...job, jobId: 'second' }] },
  ])
    assert.throws(() => runtime.validateRequest(invalid), /Invalid lane assignment/);
});

test('a coverage directory is an absolute path offered to a collecting baseline only', () => {
  const probes = [mutation];
  const collecting = { ...baseline, collectCoverage: probes };
  runtime.validateRequest({ ...collecting, coverageDir: '/tmp/oximut-coverage-1' });
  for (const invalid of [
    { ...collecting, coverageDir: 'relative/directory' },
    { ...collecting, coverageDir: '/tmp/with\0nul' },
    { ...collecting, coverageDir: 7 },
    // Without coverage collection there is nothing to write.
    { ...baseline, coverageDir: '/tmp/oximut-coverage-1' },
    { ...mutant, coverageDir: '/tmp/oximut-coverage-1' },
  ])
    assert.throws(() => runtime.validateRequest(invalid), /coverageDir|baseline/);
});

test('coverage source maps are read from the offered directory and must match the probes', () => {
  const directory = mkdtempSync(join(tmpdir(), 'oximut-coverage-maps-test-'));
  try {
    const empty = { version: 3, sources: [], names: [], mappings: '' };
    const map = { version: 3, sources: ['a.ts'], names: [], mappings: 'AAAA' };
    const probe = { ...mutation, map: empty };
    const request = () => ({
      ...baseline,
      collectCoverage: [probe],
      coverageDir: directory,
      coverageMaps: 'maps.json',
    });
    const write = (value) => writeFileSync(join(directory, 'maps.json'), JSON.stringify(value));

    write([{ file: probe.file, map }]);
    const restored = request();
    runtime.validateRequest(restored);
    assert.equal(runtime.restoreCoverageMaps(restored), 1);
    assert.deepEqual(restored.collectCoverage, [{ ...probe, map }]);
    const inline = { ...baseline, collectCoverage: [probe], coverageDir: directory };
    assert.equal(runtime.restoreCoverageMaps(inline), undefined);

    for (const [value, message] of [
      [{}, /do not match/],
      [[], /do not match/],
      [[null], /do not match/],
      [[{ file: '/other.ts', map }], /do not match/],
      [[{ file: probe.file, map: null }], /source map/],
      [[{ file: probe.file, map: { ...map, version: 2 } }], /source map/],
      [[{ file: probe.file, map: { ...map, mappings: 1 } }], /source map/],
    ]) {
      write(value);
      assert.throws(() => runtime.restoreCoverageMaps(request()), message);
    }
    write([{ file: probe.file, map }]);
    symlinkSync(join(directory, 'maps.json'), join(directory, 'link.json'));
    for (const coverageMaps of ['link.json', 'absent.json'])
      assert.throws(() => runtime.restoreCoverageMaps({ ...request(), coverageMaps }));

    for (const coverageMaps of ['', '.', '..', '../maps.json', 'a/b', '/maps.json', 'a\0', 7])
      assert.throws(
        () => runtime.validateRequest({ ...request(), coverageMaps }),
        /coverageMaps must be a plain file name/,
      );
    assert.throws(
      () => runtime.validateRequest({ ...request(), coverageDir: undefined }),
      /needs coverageDir/,
    );
  } finally {
    rmSync(directory, { recursive: true, force: true });
  }
});

test('a lane CPU budget is an optional positive integer of milliseconds', () => {
  runtime.validateRequest({ ...mutant, deadlineMs: 5000, cpuBudgetMs: 1000 });
  runtime.validateRequest({ ...mutant, deadlineMs: 5000 });
  for (const bad of [0, -1, 1.5, '1000', null, 2147483648]) {
    assert.throws(
      () => runtime.validateRequest({ ...mutant, deadlineMs: 5000, cpuBudgetMs: bad }),
      /Invalid cpuBudgetMs/,
      String(bad),
    );
  }
});
