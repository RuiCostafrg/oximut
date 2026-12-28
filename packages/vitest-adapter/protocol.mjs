import { closeSync, constants, fstatSync, openSync, readFileSync } from 'node:fs';
import { isAbsolute, join, relative, resolve } from 'node:path';

/** @typedef {import('./protocol.ts').Request} Request */
/** @typedef {import('./protocol.ts').Result} Result */
/** @typedef {import('./protocol.ts').Response} Response */

export const MAX_REQUEST_BYTES = 8 * 1024 * 1024;
export const MAX_RESPONSE_BYTES = 1024 * 1024;
/** The CLI writes no larger file of source maps. */
export const MAX_COVERAGE_MAPS_BYTES = 256 * 1024 * 1024;
// Private native controller command, advertised by initialize.
// v2: lanes also omit their mutation's module, which is the resident module of its file.
export const SHARED_LANE_RESIDENT = 'run-shared-lane-resident-v2';

/** @param {unknown} value @returns {value is Record<string, unknown>} */
function record(value) {
  return value !== null && typeof value === 'object' && !Array.isArray(value);
}
/** @param {unknown} value @returns {value is string} */
function identity(value) {
  return typeof value === 'string' && value.length > 0 && value.length <= 1024;
}

/**
 * Restore this message's aliases before the normal request validator runs: each
 * lane takes the batch's resident modules, and a lane mutation sent as a
 * reference (empty code, null map) takes the resident module of its file.
 * @param {unknown} value
 */
export function restoreLaneResidents(value) {
  if (
    !record(value) ||
    !Array.isArray(value.resident) ||
    !value.resident.length ||
    !Array.isArray(value.lanes) ||
    !value.lanes.length ||
    value.lanes.length > 1024 ||
    !value.lanes.every((lane) => record(lane) && !Object.hasOwn(lane, 'resident'))
  )
    throw new Error('Invalid shared lane resident encoding');
  /** @type {Map<string, Record<string, unknown>>} */
  const byFile = new Map();
  for (const lane of value.lanes) {
    lane.resident = value.resident;
    const mutation = lane.mutation;
    if (!record(mutation) || mutation.code !== '' || mutation.map !== null) continue;
    if (!byFile.size)
      for (const module of value.resident)
        if (record(module) && typeof module.file === 'string') byFile.set(module.file, module);
    const module = typeof mutation.file === 'string' ? byFile.get(mutation.file) : undefined;
    if (!module) throw new Error('Lane mutation references a module that is not resident');
    lane.mutation = { ...mutation, code: module.code, map: module.map };
  }
}

/** @param {unknown} map */
function validateMap(map) {
  if (
    !record(map) ||
    map.version !== 3 ||
    !Array.isArray(map.sources) ||
    !map.sources.every((source) => typeof source === 'string') ||
    typeof map.mappings !== 'string'
  )
    throw new Error('Invalid version 3 source map');
}

/**
 * Give the probe transforms of a validated request the source maps that did not fit
 * in it. The file must name exactly the request's modules, in their order; anything
 * else fails the job, because a run with other maps could report wrong positions.
 * @param {Request} request @returns {number | undefined} how many maps were read
 */
export function restoreCoverageMaps(request) {
  const { coverageMaps, coverageDir, collectCoverage } = request;
  if (coverageMaps === undefined || !coverageDir || !collectCoverage) return undefined;
  // No symlink may stand in for the file, and a FIFO must not block the open.
  const file = openSync(
    join(coverageDir, coverageMaps),
    constants.O_RDONLY | constants.O_NOFOLLOW | constants.O_NONBLOCK,
  );
  /** @type {unknown} */
  let entries;
  try {
    const info = fstatSync(file);
    if (!info.isFile() || info.size > MAX_COVERAGE_MAPS_BYTES)
      throw new Error('Coverage source maps must be a regular file of at most 256 MiB');
    entries = JSON.parse(readFileSync(file, 'utf8'));
  } finally {
    closeSync(file);
  }
  if (!Array.isArray(entries) || entries.length !== collectCoverage.length)
    throw new Error('Coverage source maps do not match the probe transforms');
  request.collectCoverage = collectCoverage.map((probe, index) => {
    const entry = entries[index];
    if (!record(entry) || entry.file !== probe.file)
      throw new Error('Coverage source maps do not match the probe transforms');
    validateMap(entry.map);
    return { ...probe, map: /** @type {Record<string, unknown>} */ (entry.map) };
  });
  return entries.length;
}

/** @param {unknown} value @returns {asserts value is Request} */
export function validateRequest(value) {
  validateJob(value);
}

/** @param {unknown} value @param {unknown[]} [validatedResident] */
function validateJob(value, validatedResident) {
  if (!record(value) || value.protocol !== 1)
    throw new Error('Unsupported or missing protocol (expected 1)');
  if (!identity(value.runId) || !identity(value.jobId)) throw new Error('Invalid runId or jobId');
  if (!Number.isSafeInteger(value.generation) || /** @type {number} */ (value.generation) < 0)
    throw new Error('Invalid generation');
  if (value.kind !== 'baseline' && value.kind !== 'mutant') throw new Error('Invalid job kind');
  for (const field of /** @type {const} */ (['root', 'config'])) {
    if (
      typeof value[field] !== 'string' ||
      !isAbsolute(value[field]) ||
      value[field].includes('\0')
    )
      throw new Error(`${field} must be an absolute path`);
  }
  if (
    !Number.isSafeInteger(value.deadlineMs) ||
    /** @type {number} */ (value.deadlineMs) < 1 ||
    /** @type {number} */ (value.deadlineMs) > 2147483647
  )
    throw new Error('Invalid deadlineMs');
  if (
    value.cpuBudgetMs !== undefined &&
    (!Number.isSafeInteger(value.cpuBudgetMs) ||
      /** @type {number} */ (value.cpuBudgetMs) < 1 ||
      /** @type {number} */ (value.cpuBudgetMs) > 2147483647)
  )
    throw new Error('Invalid cpuBudgetMs');
  if (
    value.hitLimit !== undefined &&
    (!Number.isSafeInteger(value.hitLimit) || /** @type {number} */ (value.hitLimit) < 1)
  )
    throw new Error('Invalid hitLimit');
  if (
    value.evaluationLimit !== undefined &&
    (!Number.isSafeInteger(value.evaluationLimit) ||
      /** @type {number} */ (value.evaluationLimit) < 1)
  )
    throw new Error('Invalid evaluationLimit');
  if (
    value.workers !== undefined &&
    (!Number.isSafeInteger(value.workers) ||
      /** @type {number} */ (value.workers) < 1 ||
      /** @type {number} */ (value.workers) > 1024)
  )
    throw new Error('Invalid workers');
  if (value.bypassZygote !== undefined && typeof value.bypassZygote !== 'boolean')
    throw new Error('Invalid bypassZygote');
  if (value.precollect !== undefined && typeof value.precollect !== 'boolean')
    throw new Error('Invalid precollect');
  if (value.lanes !== undefined) {
    if (
      value.kind !== 'mutant' ||
      value.collectCoverage !== undefined ||
      !Array.isArray(value.lanes) ||
      value.lanes.length < 1 ||
      value.lanes.length > 1024
    )
      throw new Error('Invalid shared controller lanes');
    const ids = new Set();
    for (const job of value.lanes) {
      if (
        !record(job) ||
        job.lanes !== undefined ||
        job.kind !== 'mutant' ||
        job.root !== value.root ||
        job.config !== value.config ||
        job.runId !== value.runId ||
        /** @type {number} */ (job.deadlineMs) > /** @type {number} */ (value.deadlineMs) ||
        job.pool !== value.pool ||
        job.collectCoverage !== undefined ||
        ids.has(job.jobId)
      )
        throw new Error('Invalid lane assignment');
      // Lane assignment guarantees the same root. Only the resident transforms
      // can be reused after the first alias passes, never the job's own checks.
      validateJob(job, validatedResident);
      if (Array.isArray(value.resident) && job.resident === value.resident)
        validatedResident = value.resident;
      else if (JSON.stringify(job.resident) !== JSON.stringify(value.resident))
        throw new Error('Lanes require identical resident modules');
      ids.add(job.jobId);
    }
  }
  if (value.kind === 'baseline') {
    if (value.mutation !== null) throw new Error('Baseline mutation must be null');
  } else {
    const mutation = value.mutation;
    if (
      !record(mutation) ||
      !identity(mutation.id) ||
      typeof mutation.code !== 'string' ||
      typeof mutation.file !== 'string' ||
      !isAbsolute(mutation.file) ||
      mutation.file.includes('\0') ||
      !record(mutation.map)
    )
      throw new Error('Invalid mutation');
    const path = relative(/** @type {string} */ (value.root), mutation.file);
    if (!path || path === '..' || path.startsWith('../') || isAbsolute(path))
      throw new Error('Mutation file must be inside root');
    validateMap(mutation.map);
  }
  if (value.collectCoverage !== undefined) {
    if (value.kind !== 'baseline' || !Array.isArray(value.collectCoverage))
      throw new Error('Coverage collection requires baseline probe transforms');
    for (const mutation of value.collectCoverage)
      validateRequest({
        ...value,
        lanes: undefined,
        kind: 'mutant',
        mutation,
        collectCoverage: undefined,
        coverageDir: undefined,
        coverageMaps: undefined,
        resident: undefined,
      });
  }
  if (value.coverageDir !== undefined) {
    if (
      value.collectCoverage === undefined ||
      typeof value.coverageDir !== 'string' ||
      !isAbsolute(value.coverageDir) ||
      value.coverageDir.includes('\0')
    )
      throw new Error('coverageDir must be an absolute path and needs coverage collection');
  }
  if (
    value.coverageMaps !== undefined &&
    (value.coverageDir === undefined ||
      typeof value.coverageMaps !== 'string' ||
      !/^[A-Za-z0-9_-][A-Za-z0-9._-]{0,127}$/.test(value.coverageMaps))
  )
    throw new Error('coverageMaps must be a plain file name and needs coverageDir');
  if (value.resident !== undefined && value.resident !== validatedResident) {
    if (!Array.isArray(value.resident) || value.resident.length === 0)
      throw new Error('Resident transforms must be a nonempty array');
    const files = new Set();
    for (const mutation of value.resident) {
      validateRequest({
        ...value,
        lanes: undefined,
        kind: 'mutant',
        mutation,
        collectCoverage: undefined,
        coverageDir: undefined,
        coverageMaps: undefined,
        resident: undefined,
        selection: undefined,
      });
      const file = resolve(/** @type {{ file: string }} */ (mutation).file);
      if (files.has(file)) throw new Error('Duplicate resident transform file');
      files.add(file);
    }
  }
  if (value.selection !== undefined) {
    const selected = value.selection;
    if (
      !record(selected) ||
      value.kind !== 'mutant' ||
      !['files', 'full'].includes(String(selected.mode)) ||
      !Array.isArray(selected.files) ||
      !selected.files.every((file) => {
        if (typeof file !== 'string' || !isAbsolute(file) || file.includes('\0')) return false;
        const path = relative(/** @type {string} */ (value.root), file);
        return path !== '' && path !== '..' && !path.startsWith('../') && !isAbsolute(path);
      }) ||
      !Number.isSafeInteger(selected.selectedTests) ||
      /** @type {number} */ (selected.selectedTests) < 1 ||
      !Number.isSafeInteger(selected.totalTests) ||
      /** @type {number} */ (selected.totalTests) <
        /** @type {number} */ (selected.selectedTests) +
          /** @type {number} */ (selected.filteredTests ?? 0) ||
      !validFilters(selected) ||
      (selected.expectedSkipped !== undefined &&
        (!Number.isSafeInteger(selected.expectedSkipped) ||
          /** @type {number} */ (selected.expectedSkipped) < 0 ||
          /** @type {number} */ (selected.expectedSkipped) >
            /** @type {number} */ (selected.selectedTests))) ||
      !Array.isArray(selected.reasons) ||
      !selected.reasons.every((reason) => typeof reason === 'string') ||
      (selected.mode === 'files' &&
        (!selected.files.length || new Set(selected.files).size !== selected.files.length)) ||
      (selected.mode === 'full' &&
        (selected.files.length !== 0 || selected.selectedTests !== selected.totalTests))
    )
      throw new Error('Invalid test selection');
  }
  if (value.pool !== undefined && value.pool !== 'threads') throw new Error('Invalid pool');
}

/**
 * Per-test selection: optional `fileTests` (selected file -> unique full names of the tests of
 * that file to run) and the count of tests those filters leave out.
 *
 * @param {Record<string, unknown>} selected
 */
function validFilters(selected) {
  const { fileTests, filteredTests } = selected;
  if (fileTests === undefined) return filteredTests === undefined || filteredTests === 0;
  if (!record(fileTests) || selected.mode !== 'files') return false;
  if (!Number.isSafeInteger(filteredTests) || /** @type {number} */ (filteredTests) < 1)
    return false;
  const files = /** @type {string[]} */ (selected.files);
  let ids = 0;
  for (const [file, tests] of Object.entries(fileTests)) {
    if (
      !files.includes(file) ||
      !Array.isArray(tests) ||
      tests.length === 0 ||
      !tests.every((id) => typeof id === 'string' && id !== '') ||
      new Set(tests).size !== tests.length
    )
      return false;
    ids += tests.length;
  }
  // Every filtered test runs, so they cannot outnumber the tests that run.
  return ids <= /** @type {number} */ (selected.selectedTests);
}

/**
 * Whether a passing run reported exactly the tests its selection promised: the selected
 * tests passed, and the baseline-skipped tests plus every test a filter left out are
 * reported skipped. A filter that did not apply (or applied to a different inventory)
 * fails this, so a pass never stands on tests nobody chose.
 *
 * @param {{ selectedTests: number, filteredTests?: number, expectedSkipped?: number }} selection
 * @param {{ passed: number, failed: number, skipped: number }} tests
 */
export function selectionMatches(selection, tests) {
  const filtered = selection.filteredTests ?? 0;
  return (
    tests.passed + tests.failed + tests.skipped === selection.selectedTests + filtered &&
    tests.skipped === (selection.expectedSkipped ?? 0) + filtered
  );
}

/**
 * Invalid requests still produce a bounded diagnostic envelope when possible.
 *
 * @param {unknown} value
 * @param {Result} result
 * @returns {Response}
 */
export function envelope(value, result) {
  const item = record(value) ? value : {};
  return {
    protocol: 1,
    runId: identity(item.runId) ? item.runId : '',
    jobId: identity(item.jobId) ? item.jobId : '',
    generation:
      Number.isSafeInteger(item.generation) && /** @type {number} */ (item.generation) >= 0
        ? /** @type {number} */ (item.generation)
        : 0,
    ...result,
    errors: result.errors.slice(0, 8).map((error) => error.slice(0, 2048)),
  };
}
