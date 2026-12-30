// TypeScript consumers share the checked JavaScript implementation.
export {
  envelope,
  MAX_REQUEST_BYTES,
  MAX_RESPONSE_BYTES,
  restoreCoverageMaps,
  restoreLaneResidents,
  SHARED_LANE_RESIDENT,
  selectionMatches,
  validateRequest,
} from './protocol.mjs';

export interface Selection {
  mode: 'files' | 'full' | 'none';
  files: string[];
  /**
   * Per-test selection: for each selected file that runs only some of its tests, the
   * full names (`suite > test`, unique within the file) of those tests. A selected file
   * that is absent runs whole.
   */
  fileTests?: Record<string, string[]>;
  /** Tests that run (covering tests of a filtered file, every test of a whole one). */
  selectedTests: number;
  /** Tests of the selected files that the filters leave out; Vitest reports them skipped. */
  filteredTests?: number;
  totalTests: number;
  expectedSkipped?: number;
  reasons: string[];
}
export interface Coverage {
  complete: boolean;
  tests: { id: string; file: string; name: string; durationMs?: number }[];
  hits: {
    mutantId: string;
    tests: string[];
    outsideTest: boolean;
    /** The test files that evaluated it while no test ran, when all of them are known. */
    outsideFiles?: string[];
    /** Compact form of `tests` for large suites: inclusive index runs into `Coverage.tests`. */
    testRanges?: ReadonlyArray<readonly [number, number]>;
  }[];
  reasons: string[];
  /**
   * Evaluations of the mutants the baseline evaluated more than 1,000 times, present
   * only when every probe stream reported them.
   */
  hitCounts?: Record<string, number>;
  /**
   * By module file, the evaluations of all the mutants of each module the baseline
   * evaluated more than 30,000 times; present with `hitCounts`.
   */
  moduleEvaluations?: Record<string, number>;
}

export interface Request {
  lanes?: Omit<Request, 'lanes'>[];
  protocol: 1;
  runId: string;
  jobId: string;
  generation: number;
  kind: 'baseline' | 'mutant';
  root: string;
  config: string;
  deadlineMs: number;
  /**
   * Lanes of the shared controller: stop the lane's worker as a timeout once it has used
   * this much CPU time since it was asked to run, whatever its wall-clock `deadlineMs`
   * still allows. Optional; ignored for every other kind of job.
   */
  cpuBudgetMs?: number;
  /**
   * Lanes of the shared controller: stop the lane's worker as a timeout once it has
   * taken the mutated branch more than this many times. Optional; ignored for every
   * other kind of job.
   */
  hitLimit?: number;
  /**
   * With `hitLimit`: also stop the worker once the switches of the mutant's module were
   * evaluated more than this many times after the mutant fired.
   */
  evaluationLimit?: number;
  /** Per-baseline file concurrency; mutants always use one worker. */
  workers?: number;
  mutation: null | { id: string; file: string; code: string; map: Record<string, unknown> };
  pool?: 'threads';
  collectCoverage?: NonNullable<Request['mutation']>[];
  /**
   * Baselines that collect coverage: an absolute directory private to this run where
   * the adapter may write a coverage payload too large for a response, naming it in
   * `Result.coverageFile`. Optional; an adapter that ignores it sends coverage inline.
   */
  coverageDir?: string;
  /**
   * The plain name of a file in `coverageDir` holding the source maps of
   * `collectCoverage`, whose own maps are then empty: `{ file, map }[]` in the same
   * order. Present only when the maps do not fit in the request.
   */
  coverageMaps?: string;
  /** Shared switched modules served for every listed file throughout the job. */
  resident?: NonNullable<Request['mutation']>[];
  selection?: Selection;
  /** Serve this job's mutant test workers with real forks, bypassing the zygote. */
  bypassZygote?: boolean;
  /**
   * Experimental precollect: true forks the worker from a template that already
   * collected the (single) selected test file; false marks a load-time mutant
   * that must keep the ordinary zygote path. Absent: precollect is off.
   */
  precollect?: boolean;
}
export interface Result {
  lanes?: Omit<Response, 'lanes'>[];
  outcome: 'passed' | 'failed' | 'invalid' | 'timeout' | 'infrastructure-error' | 'skipped';
  tests: { passed: number; failed: number; skipped: number };
  errors: string[];
  coverage?: Coverage;
  /**
   * Instead of `coverage`: the plain name of a file in the request's `coverageDir`
   * holding the coverage JSON. The CLI reads and validates it like an inline payload.
   */
  coverageFile?: string;
  /** Count of source maps read from the request's `coverageMaps` file. */
  coverageMaps?: number;
  /** Baselines only: how long each test file took (import, setup and tests). */
  fileTimings?: { file: string; durationMs: number }[];
  /** Count of resident modules served; required whenever the request had any. */
  resident?: number;
  /**
   * Timeouts only, optional: whether the worker was alive when the job timed out
   * (`test-timeout`, `busy` on the CPU) or looked stalled (`idle`). The CLI's zygote
   * watchdog reruns only timeouts that are not known to be genuine.
   */
  timeoutKind?: 'test-timeout' | 'busy' | 'idle';
}
export type Response = Pick<Request, 'protocol' | 'runId' | 'jobId' | 'generation'> & Result;
