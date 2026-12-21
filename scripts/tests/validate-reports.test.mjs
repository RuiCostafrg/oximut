import assert from 'node:assert/strict';
import { mkdtemp, readFile, writeFile, mkdir, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { spawnSync } from 'node:child_process';
import test from 'node:test';

const validator = new URL('../validate-reports.mjs', import.meta.url);
const sample = JSON.parse(await readFile(new URL('./fixtures/report.json', import.meta.url), 'utf8'));
const run = (...inputs) => spawnSync(process.execPath, [validator.pathname, ...inputs], { encoding: 'utf8' });

test('validates an archived emitted report through the CLI', () => {
  const result = run(new URL('./fixtures/report.json', import.meta.url).pathname);
  assert.equal(result.status, 0, result.stderr);
  assert.match(result.stdout, /Validated 1 report/);
});

test('allows an incomplete invocation report', async t => {
  const directory = await mkdtemp(join(tmpdir(), 'oximut-schema-'));
  t.after(() => rm(directory, { recursive: true, force: true }));
  const report = structuredClone(sample);
  report.summary.complete = false;
  report.baseline.outcome = 'resource-exhausted';
  report.baseline.errors = ['Insufficient memory budget'];
  report.mutants = [];
  report.summary.total = 0;
  report.summary.killed = 0;
  report.summary.survived = 0;
  report.summary.detected = 0;
  report.summary.scoreDenominator = 0;
  report.summary.score = null;
  const file = join(directory, 'incomplete-report.json');
  await writeFile(file, JSON.stringify(report));
  const result = run(file);
  assert.equal(result.status, 0, result.stderr);
});

test('requires emitted resource accounting while allowing future resource fields', async t => {
  const directory = await mkdtemp(join(tmpdir(), 'oximut-resource-schema-'));
  t.after(() => rm(directory, { recursive: true, force: true }));

  const empty = structuredClone(sample);
  empty.resources = {};
  const missing = structuredClone(sample);
  delete missing.resources.admissionWorkerCostBytes;
  const extended = structuredClone(sample);
  extended.resources.futureSchedulerObservation = { source: 'test' };

  for (const [name, report, valid] of [
    ['empty-resources.json', empty, false],
    ['missing-resource-field.json', missing, false],
    ['extended-resources.json', extended, true],
  ]) {
    const file = join(directory, name);
    await writeFile(file, JSON.stringify(report));
    const result = run(file);
    assert.equal(result.status, valid ? 0 : 1, `${name}: ${result.stderr}`);
    if (valid) assert.match(result.stdout, /Validated 1 report/);
    else {
      assert.ok(result.stderr.includes(file), result.stderr);
      assert.match(result.stderr, /resources/);
    }
  }
});

test('rejects missing fields, wrong field types, malformed JSON, and list output', async t => {
  const directory = await mkdtemp(join(tmpdir(), 'oximut-schema-'));
  t.after(() => rm(directory, { recursive: true, force: true }));
  const missing = structuredClone(sample);
  delete missing.cache;
  const wrongType = structuredClone(sample);
  wrongType.summary.complete = 'true';
  for (const [name, contents, message] of [
    ['missing.json', JSON.stringify(missing), /cache/],
    ['wrong-type.json', JSON.stringify(wrongType), /boolean/],
    ['malformed.json', '{', /cannot read JSON/],
    ['list.json', JSON.stringify({ schemaVersion: 1, mutants: [], diagnostics: [] }), /required/],
  ]) {
    const file = join(directory, name);
    await writeFile(file, contents);
    const result = run(file);
    assert.equal(result.status, 1, name);
    assert.ok(result.stderr.includes(file), result.stderr);
    assert.match(result.stderr, message);
  }
});

test('fails for no input, missing paths, and each empty directory', async t => {
  const directory = await mkdtemp(join(tmpdir(), 'oximut-schema-'));
  t.after(() => rm(directory, { recursive: true, force: true }));
  assert.equal(run().status, 1);
  assert.equal(run(join(directory, 'missing.json')).status, 1);
  await writeFile(join(directory, 'metadata.json'), '{}');
  assert.match(run(directory).stderr, /no matching report files/);
  const empty = join(directory, 'empty');
  await mkdir(empty);
  assert.equal(run(new URL('./fixtures/report.json', import.meta.url).pathname, empty).status, 1);
});

test('directory traversal does not skip malformed matching reports', async t => {
  const directory = await mkdtemp(join(tmpdir(), 'oximut-schema-'));
  t.after(() => rm(directory, { recursive: true, force: true }));
  await mkdir(join(directory, 'nested'));
  await writeFile(join(directory, 'report.json'), JSON.stringify(sample));
  await writeFile(join(directory, 'metadata.json'), '{');
  assert.equal(run(directory).status, 0);
  await writeFile(join(directory, 'nested', 'incomplete-report.json'), '{');
  assert.equal(run(directory).status, 1);
});

test('checks that sources and mutators agree with the mutant list', async () => {
  const { validateReport } = await import(validator.href);
  const hash = 'a'.repeat(64);
  const bound = (sources, mutators) => ({ ...structuredClone(sample), sources, mutators });
  const all = { selection: 'all', families: ['arithmetic', 'array-declaration', 'arrow-function', 'assignment-operator', 'block-statement', 'boolean-literal', 'comparison-boundary', 'conditional-expression', 'equality-operator', 'logical-operator', 'method-expression', 'object-literal', 'optional-chaining', 'regex', 'string-literal', 'unary-operator', 'update-operator'] };
  const subject = '/fixture/src/subject.ts';

  // A file that kept no mutants is still listed, with a zero count.
  validateReport(bound([{ file: subject, sha256: hash, mutants: 3 }, { file: '/fixture/src/empty.ts', sha256: hash, mutants: 0 }], all));
  validateReport(bound([{ file: subject, sha256: hash, mutants: 3 }], { selection: 'subset', families: ['boolean-literal', 'comparison-boundary'] }));
  // Reports from before these fields keep validating.
  validateReport(structuredClone(sample));

  for (const [sources, mutators, message] of [
    [[{ file: subject, sha256: hash, mutants: 2 }], all, /has 2 mutant\(s\); the report has 3/],
    [[], all, /which sources does not list/],
    [[{ file: subject, sha256: hash, mutants: 3 }, { file: subject, sha256: hash, mutants: 0 }], all, /twice/],
    [[{ file: subject, sha256: hash, mutants: 3 }], { selection: 'all', families: ['arithmetic'] }, /not every family/],
    [[{ file: subject, sha256: hash, mutants: 3 }], { selection: 'subset', families: [] }, /families is empty/],
    [[{ file: subject, sha256: hash, mutants: 3 }], { selection: 'subset', families: ['boolean-literal'] }, /uses comparison-boundary/],
    [[{ file: subject, sha256: hash, mutants: 3 }], { selection: 'subset', families: ['boolean-literal', 'boolean-literal', 'comparison-boundary'] }, /repeats/],
  ]) {
    assert.throws(() => validateReport(bound(sources, mutators), 'case'), message);
  }
});

test('accepts a schema version 1 report from before summary.detected existed', async t => {
  const directory = await mkdtemp(join(tmpdir(), 'oximut-legacy-report-'));
  t.after(() => rm(directory, { recursive: true, force: true }));
  const legacy = structuredClone(sample);
  delete legacy.summary.detected;
  const file = join(directory, 'legacy-report.json');
  await writeFile(file, JSON.stringify(legacy));
  const result = run(file);
  assert.equal(result.status, 0, result.stderr);
});

test('rejects summary counts that disagree with the mutant outcomes', async t => {
  const directory = await mkdtemp(join(tmpdir(), 'oximut-summary-'));
  t.after(() => rm(directory, { recursive: true, force: true }));
  const wrongTotal = structuredClone(sample);
  wrongTotal.summary.total++;
  const wrongOutcomes = structuredClone(sample);
  wrongOutcomes.summary.killed++;
  wrongOutcomes.summary.survived--;
  wrongOutcomes.summary.detected++;
  wrongOutcomes.summary.score = 100;
  for (const [name, report, field] of [
    ['wrong-total', wrongTotal, /summary\.total/],
    ['false-perfect-score', wrongOutcomes, /summary\.killed/],
  ]) {
    const file = join(directory, name + '.json');
    await writeFile(file, JSON.stringify(report));
    const result = run(file);
    assert.equal(result.status, 1, name);
    assert.match(result.stderr, field);
  }
});

test('rejects individually inconsistent derived score fields through the CLI', async t => {
  const directory = await mkdtemp(join(tmpdir(), 'oximut-derived-score-'));
  t.after(() => rm(directory, { recursive: true, force: true }));
  for (const [field, value] of [['score', 100], ['detected', 3], ['scoreDenominator', 2], ['score', null]]) {
    const report = structuredClone(sample);
    report.summary[field] = value;
    const file = join(directory, field + '.json');
    await writeFile(file, JSON.stringify(report));
    const result = run(file);
    assert.equal(result.status, 1, JSON.stringify({ field, value }));
    assert.ok(result.stderr.includes('summary.' + field), result.stderr);
  }
});

test('scores timeouts and uncovered mutants, but not incomplete outcomes', async () => {
  const { validateReport } = await import(validator.href);
  const report = structuredClone(sample);
  report.mutants[0].outcome = 'timeout';
  report.mutants[1].outcome = 'no-coverage';
  report.mutants[2].outcome = 'skipped';
  Object.assign(report.summary, {
    killed: 0, survived: 0, timeout: 1, noCoverage: 1, skipped: 1,
    detected: 1, scoreDenominator: 2, score: 50, complete: false,
  });
  assert.doesNotThrow(() => validateReport(report));

  report.mutants[0].outcome = report.mutants[1].outcome = 'skipped';
  Object.assign(report.summary, { timeout: 0, noCoverage: 0, skipped: 3, detected: 0, scoreDenominator: 0, score: null });
  assert.doesNotThrow(() => validateReport(report));
  report.summary.score = 0;
  assert.throws(() => validateReport(report), /summary\.score/);
});

test('rejects a complete run with a mutant that could not be scored', async () => {
  const { validateReport } = await import(validator.href);
  const report = structuredClone(sample);
  // The survivor is skipped instead; every count, the denominator and the score agree.
  report.mutants[2].outcome = 'skipped';
  Object.assign(report.summary, { survived: 0, skipped: 1, scoreDenominator: 2, score: 100 });
  assert.throws(() => validateReport(report), /summary\.complete says true; 1 mutant/);
  report.summary.complete = false;
  assert.doesNotThrow(() => validateReport(report));
});
