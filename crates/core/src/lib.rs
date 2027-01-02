//! Shared M1 protocol and report semantics. No execution failures count as kills.
use std::sync::Arc;

use serde::{Deserialize, Serialize};

pub const PROTOCOL: u32 = 1;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Position {
    /// UTF-8 byte offset, zero based.
    pub offset: u32,
    /// Line and UTF-16 column, both one based.
    pub line: u32,
    pub column: u32,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Location {
    pub start: Position,
    pub end: Position,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Mutant {
    pub id: String,
    pub file: String,
    pub operator: String,
    pub original: String,
    pub replacement: String,
    pub location: Location,
    /// Switched mutants from one file share the same immutable module and map.
    pub code: Arc<str>,
    pub map: Arc<serde_json::Value>,
    /// Whether the mutated expression may be evaluated while its module loads
    /// (top level, class field initializers, static blocks, immediately invoked
    /// functions) rather than only inside a function body called later. Unknown
    /// is `true`: precollected workers must never receive such a mutant.
    #[serde(default = "load_time_unless_known")]
    pub load_time: bool,
}

fn load_time_unless_known() -> bool {
    true
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum Outcome {
    Killed,
    Survived,
    NoCoverage,
    Invalid,
    Timeout,
    InfrastructureError,
    ResourceExhausted,
    Skipped,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum TestOutcome {
    Passed,
    Failed,
    Invalid,
    Timeout,
    InfrastructureError,
    ResourceExhausted,
    Skipped,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Tests {
    pub passed: u64,
    pub failed: u64,
    pub skipped: u64,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Mutation {
    pub id: String,
    pub file: String,
    pub code: Arc<str>,
    pub map: Arc<serde_json::Value>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Request {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lanes: Option<Vec<Request>>,
    pub protocol: u32,
    pub run_id: String,
    pub job_id: String,
    pub generation: u64,
    pub kind: String,
    pub root: String,
    pub config: String,
    pub deadline_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workers: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pool: Option<String>,
    pub mutation: Option<Mutation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collect_coverage: Option<Vec<Mutation>>,
    /// Baselines that collect coverage only: an absolute directory the CLI created
    /// for this run (private), where an adapter may write a coverage payload
    /// too large for a response and name it in `Response::coverage_file`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coverage_dir: Option<String>,
    /// The name of a file in `coverage_dir` holding the source maps of
    /// `collect_coverage`, whose own maps are then empty: an array of `{file, map}`
    /// in the same order. Set only when the maps do not fit in the request.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coverage_maps: Option<String>,
    /// Shared switched modules served for every listed file throughout a job.
    /// The instrumented baseline validates exactly these with no active mutant;
    /// mutant jobs keep serving them so executed code equals validated code.
    /// Shared, so queued jobs never copy the modules (one allocation per set).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resident: Option<std::sync::Arc<Vec<Mutation>>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selection: Option<Selection>,
    /// Watchdog: serve this job's test workers with real forks, not the zygote.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bypass_zygote: Option<bool>,
    /// Experimental `--zygote-precollect`: `Some(true)` forks this mutant's worker
    /// from a zygote that already collected its single selected test file,
    /// `Some(false)` keeps the ordinary zygote path (load-time mutant or a
    /// selection precollection cannot serve), `None` means the option is off.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub precollect: Option<bool>,
    /// A lane of the shared controller: stop its worker as a timeout once the worker
    /// has used this much CPU time since it was asked to run, even if the wall-clock
    /// `deadline_ms` is still far off. A looping mutant burns CPU, a slow one does not
    /// burn more than its tests need, and CPU time does not stretch when the host is
    /// busy (see docs/deadlines.md). Ignored by every other kind of job.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cpu_budget_ms: Option<u64>,
    /// A lane of the shared controller: stop its worker as a timeout once it has taken
    /// the mutated branch more than this many times, as StrykerJS's hit limit does
    /// (see docs/deadlines.md). Ignored by every other kind of job.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hit_limit: Option<u64>,
    /// With `hit_limit`: also stop the worker once the switches of the mutant's module
    /// were evaluated more than this many times after the mutant fired (see
    /// docs/deadlines.md). Ignored by every other kind of job.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evaluation_limit: Option<u64>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TestIdentity {
    pub id: String,
    pub file: String,
    pub name: String,
    /// How long the test took in the instrumented baseline (including its hooks), when
    /// the adapter reports it. Only used to derive tighter deadlines for per-test selection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<f64>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Hit {
    pub mutant_id: String,
    pub tests: Vec<String>,
    pub outside_test: bool,
    /// The test files whose worker evaluated the mutant while no test ran (module
    /// load, setup files, `describe` bodies, `beforeAll`), as `TestIdentity::file`
    /// names them. Empty although `outside_test` is set when the adapter could not
    /// name every one: the mutant then runs the whole suite.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub outside_files: Vec<String>,
    /// Compact wire form of `tests`, used by adapters when the list would not fit
    /// a response: inclusive `[first, last]` index runs into `Coverage::tests`, in
    /// order and without overlap. [`Coverage::expand_ranges`] turns them back into
    /// `tests`, so nothing past the transport sees this field.
    #[serde(
        default,
        deserialize_with = "read_ranges",
        skip_serializing_if = "Vec::is_empty"
    )]
    pub test_ranges: Vec<[u64; 2]>,
}

// JSON arrays carry no length hint. A row just past a growth boundary can
// retain nearly twice as much space as it needs for the whole run. Release
// that slack before reading the next hit, while the input is still resident.
fn read_ranges<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<[u64; 2]>, D::Error> {
    let mut ranges = Vec::<[u64; 2]>::deserialize(d)?;
    ranges.shrink_to_fit();
    Ok(ranges)
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Coverage {
    pub complete: bool,
    pub tests: Vec<TestIdentity>,
    pub hits: Vec<Hit>,
    /// Run-level reasons attribution cannot be trusted for any mutant.
    pub reasons: Vec<String>,
    /// Mutant ids whose source file could not carry probes, with the file and
    /// reason. Attribution for every other mutant stays sound, so only these
    /// mutants fall back to the full suite. Set by the CLI, never by an adapter.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub unprobed: std::collections::BTreeMap<String, String>,
    /// How often the baseline evaluated each mutant it evaluated very often (more than
    /// 1,000 times; a mutant missing here ran at most that often). Present only when
    /// every probe stream reported its counts. The CLI takes it out to derive hit
    /// limits, so it is never part of a report.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hit_counts: Option<std::collections::BTreeMap<String, u64>>,
    /// By module file, how often the baseline evaluated the mutants of each module it
    /// evaluated more than 30,000 times. Sent and taken out like `hit_counts`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub module_evaluations: Option<std::collections::BTreeMap<String, u64>>,
}

/// A per-test selection names at most this many distinct (file, name) pairs; a mutant
/// covered by more runs whole files instead, so a request stays far below the transport limit.
const MAX_FILTERED_IDS: usize = 20_000;

/// How finely a mutant's tests are selected from the baseline's hits.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Granularity {
    /// Every test of each file a covering test lives in (the file-level reference).
    File,
    /// Only the covering tests of each such file, as StrykerJS `perTest` does.
    #[default]
    Test,
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Selection {
    pub mode: String,
    pub files: Vec<String>,
    /// Per-test selection: for each file that runs only some of its tests, the full
    /// names (`Coverage::tests`, `suite > test`) of those tests, unique within the file.
    /// Vitest task ids cannot be used: they embed the project name, which differs
    /// between the baseline and a lane. A selected file that is absent runs whole.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub file_tests: std::collections::BTreeMap<String, Vec<String>>,
    /// Tests that run: the covering tests of a filtered file, every test of a whole one.
    pub selected_tests: u64,
    /// Tests of the selected files that the filters leave out. The runner still
    /// reports them, as skipped, so a response counts `selected_tests + filtered_tests`.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub filtered_tests: u64,
    pub total_tests: u64,
    /// Tests the baseline itself skipped within the selected tests (not the filtered ones).
    #[serde(default)]
    pub expected_skipped: u64,
    pub reasons: Vec<String>,
}

fn is_zero(value: &u64) -> bool {
    *value == 0
}

impl Selection {
    /// The tests a passing response of this selection reports in all (run and skipped).
    pub fn reported_tests(&self) -> u64 {
        self.selected_tests + self.filtered_tests
    }

    /// Whether the selected files evaluate the mutant while no test runs, so a worker
    /// that already collected one of them with the original code cannot run it.
    pub fn evaluated_outside_tests(&self) -> bool {
        self.reasons
            .iter()
            .any(|reason| reason == OUTSIDE_TEST_FILES)
    }
}

/// The selection reason of a mutant evaluated outside any test whose files are known.
pub const OUTSIDE_TEST_FILES: &str = "outside-test-execution-files";

impl Coverage {
    /// Whether every hit's `test_ranges` is well formed: a hit carries either
    /// explicit ids or ranges, never both; ranges must be ascending, disjoint and
    /// inside the inventory.
    pub fn check_ranges(&self) -> Result<(), String> {
        for hit in &self.hits {
            if !hit.test_ranges.is_empty() && !hit.tests.is_empty() {
                return Err("hit carries both test ids and test ranges".into());
            }
            if !self.ranges_are_valid(hit) {
                return Err("hit test ranges are out of order or outside the inventory".into());
            }
        }
        Ok(())
    }

    fn ranges_are_valid(&self, hit: &Hit) -> bool {
        let total = self.tests.len() as u64;
        let mut next = 0u64;
        hit.test_ranges.iter().all(|&[first, last]| {
            let valid = first >= next && last >= first && last < total;
            next = last.saturating_add(1);
            valid
        })
    }

    /// How many test ids expanding every hit's ranges would add.
    pub fn range_ids(&self) -> u64 {
        self.hits
            .iter()
            .flat_map(|hit| &hit.test_ranges)
            .map(|&[first, last]| last.saturating_sub(first) + 1)
            .sum()
    }

    /// Replaces each hit's `test_ranges` with the test ids they index. Malformed
    /// ranges leave the coverage untouched. Selection reads ranges directly, so
    /// this is only for presenting coverage with explicit ids.
    pub fn expand_ranges(&mut self) -> Result<(), String> {
        self.check_ranges()?;
        for hit in &mut self.hits {
            if hit.test_ranges.is_empty() {
                continue;
            }
            hit.tests = hit
                .test_ranges
                .iter()
                .flat_map(|&[first, last]| &self.tests[first as usize..=last as usize])
                .map(|test| test.id.clone())
                .collect();
            hit.test_ranges.clear();
        }
        Ok(())
    }

    /// Builds the reusable hit/test lookup and per-file counts over this coverage.
    /// [`Coverage::select`] builds one per call; callers selecting many mutants
    /// from the same baseline build it once and reuse it.
    pub fn selector(&self) -> CoverageSelector<'_> {
        CoverageSelector::new(self)
    }

    /// The tests a mutant must run, from the baseline's hits.
    ///
    /// File granularity preserves every test in a hit file: later tests may observe
    /// state changed by an earlier test without executing the mutated expression
    /// themselves. Test granularity runs only the covering tests of each hit file
    /// (hooks still run for them), as StrykerJS `perTest` does. Names are the filter,
    /// so every test of a file that shares its full name with a covering test runs
    /// too; a file whose tests would all run is run whole. Hits outside any test
    /// (module load, setup, `describe` bodies, `beforeAll`) select the whole of every
    /// file whose worker evaluated the mutant there, since any of its tests can see
    /// what that evaluation left behind; files that never evaluate it behave as with
    /// the original code. If those files are not all known, the full suite runs.
    pub fn select(&self, mutant_id: &str, granularity: Granularity) -> Selection {
        self.selector().select(mutant_id, granularity)
    }
}

/// Read-only indexes over a [`Coverage`] for selecting many mutants from one
/// baseline. Building it once removes the per-mutant hit scan and whole-inventory
/// test scans while keeping exactly the same selection rules as [`Coverage::select`].
pub struct CoverageSelector<'a> {
    coverage: &'a Coverage,
    /// First hit record per mutant id, matching the direct scan's `.find`.
    hits: std::collections::HashMap<&'a str, &'a Hit>,
    /// Last test index per id, matching the direct position map's `.collect`.
    tests: std::collections::HashMap<&'a str, usize>,
    /// Tests grouped by their file, with how many bear each full test name.
    files: std::collections::HashMap<&'a str, FileCoverage<'a>>,
}

#[derive(Default)]
struct FileCoverage<'a> {
    indices: Vec<usize>,
    names: std::collections::HashMap<&'a str, u64>,
}

impl<'a> CoverageSelector<'a> {
    fn new(coverage: &'a Coverage) -> Self {
        let mut selector = Self {
            coverage,
            hits: Default::default(),
            tests: Default::default(),
            files: Default::default(),
        };
        // Run-wide fallbacks and an empty hit list answer every query before
        // needing tests or per-file counts.
        if coverage.complete && coverage.reasons.is_empty() && !coverage.hits.is_empty() {
            selector.hits.reserve(coverage.hits.len());
            for hit in &coverage.hits {
                selector.hits.entry(hit.mutant_id.as_str()).or_insert(hit);
            }
            let uses_ids = coverage.hits.iter().any(|hit| !hit.tests.is_empty());
            if uses_ids {
                selector.tests.reserve(coverage.tests.len());
            }
            for (index, test) in coverage.tests.iter().enumerate() {
                if uses_ids {
                    selector.tests.insert(test.id.as_str(), index);
                }
                let file = selector.files.entry(test.file.as_str()).or_default();
                file.indices.push(index);
                *file.names.entry(test.name.as_str()).or_insert(0) += 1;
            }
        }
        selector
    }

    /// The tests a mutant must run, with the same rules and fallbacks as
    /// [`Coverage::select`].
    pub fn select(&self, mutant_id: &str, granularity: Granularity) -> Selection {
        let coverage = self.coverage;
        let mut selection = Selection {
            mode: "full".into(),
            files: vec![],
            file_tests: Default::default(),
            selected_tests: coverage.tests.len() as u64,
            filtered_tests: 0,
            total_tests: coverage.tests.len() as u64,
            expected_skipped: 0,
            reasons: coverage.reasons.clone(),
        };
        if !coverage.complete || !coverage.reasons.is_empty() {
            if !coverage.complete {
                selection.reasons.push("incomplete-attribution".into());
            }
            return selection;
        }
        if let Some(why) = coverage.unprobed.get(mutant_id) {
            selection.reasons.push(format!("unprobed-file: {why}"));
            return selection;
        }
        let Some(hit) = self.hits.get(mutant_id).copied() else {
            selection.reasons.push("missing-mutant-hit-record".into());
            return selection;
        };
        if hit.outside_test && hit.outside_files.is_empty() {
            selection.reasons.push("outside-test-execution".into());
            return selection;
        }
        // Indices into `self.coverage.tests` of the covering tests, ascending and unique.
        let mut covering: Vec<usize> = if hit.test_ranges.is_empty() {
            let ids = hit.tests.as_slice();
            let mut indices = Vec::with_capacity(ids.len());
            for id in ids {
                match self.tests.get(id.as_str()) {
                    Some(&index) => indices.push(index),
                    None => {
                        selection.reasons.push("unknown-test-identity".into());
                        return selection;
                    }
                }
            }
            indices.sort_unstable();
            indices.dedup();
            indices
        } else {
            // Index runs, as an adapter sends them: no per-test ids are built.
            if !hit.tests.is_empty() || !coverage.ranges_are_valid(hit) {
                selection.reasons.push("invalid-test-ranges".into());
                return selection;
            }
            hit.test_ranges
                .iter()
                .flat_map(|&[first, last]| first as usize..=last as usize)
                .collect()
        };
        // Only the tests a filter would name count against the request limit.
        // A filter names a (file, name) pair once however many tests bear it.
        let too_many = granularity == Granularity::Test
            && covering
                .iter()
                .map(|&index| {
                    (
                        &coverage.tests[index].file,
                        coverage.tests[index].name.as_str(),
                    )
                })
                .collect::<std::collections::HashSet<_>>()
                .len()
                > MAX_FILTERED_IDS;
        if hit.outside_test {
            let outside: std::collections::HashSet<&str> =
                hit.outside_files.iter().map(String::as_str).collect();
            // Unknown files force a fallback, as does covering the whole inventory.
            if outside.len() >= self.files.len() {
                selection.reasons.push("outside-test-execution".into());
                return selection;
            }
            for file in outside {
                let Some(entry) = self.files.get(file) else {
                    selection.reasons.push("outside-test-execution".into());
                    return selection;
                };
                covering.extend_from_slice(&entry.indices);
            }
            covering.sort_unstable();
            covering.dedup();
            selection.reasons.push(OUTSIDE_TEST_FILES.into());
        }
        let mut hit_per_file: std::collections::BTreeMap<&str, Vec<usize>> = Default::default();
        for &index in &covering {
            hit_per_file
                .entry(coverage.tests[index].file.as_str())
                .or_default()
                .push(index);
        }
        // Only files that some test hits matter: their size, and how many of their tests
        // bear a covering test's name.
        selection.selected_tests = 0;
        if too_many {
            selection.reasons.push("per-test-names-too-many".into());
        }
        for (&file, indices) in &hit_per_file {
            let counts = &self.files[file];
            let total = counts.indices.len() as u64;
            if granularity == Granularity::File || too_many {
                selection.selected_tests += total;
                continue;
            }
            // Select every test with a matching full name, listing each name once
            // in inventory order even when multiple matching tests hit the mutant.
            let mut listed = std::collections::HashSet::new();
            let names: Vec<_> = indices
                .iter()
                .map(|&index| coverage.tests[index].name.as_str())
                .filter(|&name| listed.insert(name))
                .collect();
            let named: u64 = names.iter().map(|name| counts.names[*name]).sum();
            if named == total {
                selection.selected_tests += total;
            } else {
                selection.selected_tests += named;
                selection.filtered_tests += total - named;
                selection.file_tests.insert(
                    file.to_string(),
                    names.into_iter().map(str::to_string).collect(),
                );
            }
        }
        selection.files = hit_per_file
            .keys()
            .map(|file| (*file).to_string())
            .collect();
        selection.mode = if selection.files.is_empty() {
            "none"
        } else {
            "files"
        }
        .into();
        selection.reasons.push(
            if selection.files.is_empty() {
                "complete-baseline-without-hits"
            } else if granularity == Granularity::File || too_many {
                "whole-file-preserves-sequential-state-and-hooks"
            } else {
                "covering-tests-only"
            }
            .into(),
        );
        selection
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Response {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lanes: Option<Vec<Response>>,
    pub protocol: u32,
    pub run_id: String,
    pub job_id: String,
    pub generation: u64,
    pub outcome: TestOutcome,
    pub tests: Tests,
    pub errors: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coverage: Option<Coverage>,
    /// Instead of `coverage`: the name of a file in the request's `coverage_dir`
    /// holding the coverage JSON, for suites whose inventory exceeds a response.
    /// Only a plain file name; the CLI reads and validates the file itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coverage_file: Option<String>,
    /// How many source maps the adapter took from the request's `coverage_maps`
    /// file. Optional: without it the CLI assumes that the run had no maps, which
    /// can only fail tests that check error positions, never select wrong tests.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coverage_maps: Option<usize>,
    /// Number of resident modules the adapter registered for this job. An
    /// adapter that ignores `resident` cannot report a validated execution.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resident: Option<usize>,
    /// How long each test file took in this baseline run (import, setup and
    /// tests), the basis for per-mutant deadlines. Baselines only; optional.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_timings: Option<Vec<FileTiming>>,
    /// Timeouts only, optional: what the adapter saw when the job timed out. The
    /// zygote watchdog reruns a timeout only when it is not known to be genuine.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_kind: Option<TimeoutKind>,
}

/// Why a job timed out, as far as the adapter could tell.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum TimeoutKind {
    /// The test runner's own timeout, reported by a worker that was alive.
    TestTimeout,
    /// The worker was stopped at the job deadline while burning CPU: a real loop.
    Busy,
    /// The worker was stopped at the job deadline without using the CPU: it looks
    /// stalled, which is what a deadlocked zygote child looks like.
    Idle,
}

impl TimeoutKind {
    /// Whether the timeout is the mutant's doing. Only a worker that sat idle until
    /// its deadline could have been stalled by the zygote.
    pub fn is_genuine(self) -> bool {
        !matches!(self, TimeoutKind::Idle)
    }
}

/// One test file's time in a baseline run.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FileTiming {
    pub file: String,
    pub duration_ms: f64,
}

/// A file name with no directory part: what an adapter may name in `coverage_file`.
pub fn is_plain_file_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 128
        && !name.starts_with('.')
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_'))
}

impl Response {
    pub fn validate(&self, request: &Request) -> Result<(), String> {
        if self.protocol != PROTOCOL
            || self.run_id != request.run_id
            || self.job_id != request.job_id
            || self.generation != request.generation
        {
            return Err("adapter returned a stale or incompatible response".into());
        }
        match (&request.lanes, &self.lanes) {
            (Some(jobs), Some(results)) if jobs.len() == results.len() => {
                if self.outcome != TestOutcome::Skipped
                    || self.tests != Tests::default()
                    || !self.errors.is_empty()
                {
                    return Err("lane batch carries a result of its own".into());
                }
                for (job, result) in jobs.iter().zip(results) {
                    if job.lanes.is_some() || result.lanes.is_some() {
                        return Err("nested lanes".into());
                    }
                    result.validate(job)?;
                }
            }
            (Some(_), None)
                if matches!(
                    self.outcome,
                    TestOutcome::InfrastructureError
                        | TestOutcome::Timeout
                        | TestOutcome::ResourceExhausted
                ) => {}
            (None, None) => {}
            _ => return Err("invalid lane response inventory".into()),
        }
        let executed_tests = self
            .tests
            .passed
            .checked_add(self.tests.failed)
            .and_then(|count| count.checked_add(self.tests.skipped))
            .ok_or("adapter test counts overflow")?;
        if self.coverage.is_some() && request.collect_coverage.is_none() {
            return Err("unsolicited adapter coverage".into());
        }
        if let Some(name) = &self.coverage_file
            && (request.collect_coverage.is_none()
                || request.coverage_dir.is_none()
                || self.coverage.is_some()
                || !is_plain_file_name(name))
        {
            return Err("invalid or unsolicited coverage file".into());
        }
        if let Some(count) = self.coverage_maps
            && (request.coverage_maps.is_none()
                || Some(count) != request.collect_coverage.as_ref().map(Vec::len))
        {
            return Err("invalid or unsolicited source map acknowledgement".into());
        }
        if let Some(timings) = &self.file_timings
            && (request.kind != "baseline"
                || timings
                    .iter()
                    .any(|timing| !timing.duration_ms.is_finite() || timing.duration_ms < 0.0))
        {
            return Err("invalid or unsolicited file timings".into());
        }
        // Runner-level timeouts and failures carry no test evidence; every
        // outcome produced by executing tests must acknowledge resident modules.
        let executed = !matches!(
            self.outcome,
            TestOutcome::Timeout
                | TestOutcome::InfrastructureError
                | TestOutcome::ResourceExhausted
        );
        match (&request.resident, self.resident) {
            (Some(modules), acknowledged) if executed && acknowledged != Some(modules.len()) => {
                return Err("adapter did not acknowledge the resident modules".into());
            }
            (None, Some(_)) => return Err("unsolicited resident acknowledgement".into()),
            _ => {}
        }
        if let Some(selection) = &request.selection
            && self.outcome == TestOutcome::Passed
            && (executed_tests != selection.reported_tests()
                || self.tests.skipped != selection.expected_skipped + selection.filtered_tests)
        {
            return Err("selected passing run did not execute the expected test inventory".into());
        }
        match self.outcome {
            TestOutcome::Passed
                if self.tests.passed == 0 || self.tests.failed != 0 || !self.errors.is_empty() =>
            {
                Err("passing response requires nonempty successful tests and no errors".into())
            }
            // A suite that throws while Vitest collects it (for example a mutant that makes
            // `describe` setup code throw) fails with an error and no failed test: that is
            // the code under test failing, and it kills. Failures of the tool itself are
            // `infrastructure-error` and never reach this arm.
            TestOutcome::Failed if self.tests.failed == 0 && self.errors.is_empty() => {
                Err("failed response requires a failed test or error evidence".into())
            }
            _ => Ok(()),
        }
    }

    pub fn mutant_outcome(&self) -> Outcome {
        match self.outcome {
            TestOutcome::Passed => Outcome::Survived,
            TestOutcome::Failed => Outcome::Killed,
            TestOutcome::Invalid => Outcome::Invalid,
            TestOutcome::Timeout => Outcome::Timeout,
            TestOutcome::InfrastructureError => Outcome::InfrastructureError,
            TestOutcome::ResourceExhausted => Outcome::ResourceExhausted,
            TestOutcome::Skipped => Outcome::Skipped,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MutantResult {
    pub id: String,
    pub file: String,
    pub operator: String,
    pub original: String,
    pub replacement: String,
    pub location: Location,
    pub outcome: Outcome,
    pub tests: Tests,
    pub errors: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub selection: Option<Selection>,
    /// The deadline this mutant's job ran under, when it was executed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deadline_ms: Option<u64>,
    pub provenance: Provenance,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Provenance {
    pub source: String,
    pub reason: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fingerprint: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub original_run_id: Option<String>,
}

/// One full fingerprint attempt; counters describe actual reads, including repeats.
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FingerprintProfile {
    pub phase: String,
    pub completed: bool,
    pub elapsed_ms: u64,
    pub runtime_identity_ms: u64,
    pub resource_policy_ms: u64,
    pub inputs_ms: u64,
    pub files_hashed: u64,
    pub bytes_hashed: u64,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CacheReport {
    pub enabled: bool,
    pub outcomes_enabled: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fingerprint: Option<String>,
    pub reason: String,
    pub instrumentation_hits: usize,
    pub instrumentation_misses: usize,
    pub outcome_hits: usize,
    pub outcome_misses: usize,
    pub persistence: String,
    pub runner_hash_ms: u64,
    pub fingerprint_profiles: Vec<FingerprintProfile>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    pub total: usize,
    pub killed: usize,
    pub survived: usize,
    pub no_coverage: usize,
    pub invalid: usize,
    pub timeout: usize,
    pub infrastructure_error: usize,
    pub resource_exhausted: usize,
    pub skipped: usize,
    /// Mutants the tests caught: `killed + timeout`. A mutant that hangs the
    /// tests is detected, as in StrykerJS; `timeout` stays its own outcome.
    pub detected: usize,
    pub score_denominator: usize,
    pub score: Option<f64>,
    pub complete: bool,
}

impl Summary {
    pub fn from_results(results: &[MutantResult]) -> Self {
        let count = |outcome| {
            results
                .iter()
                .filter(|result| result.outcome == outcome)
                .count()
        };
        let killed = count(Outcome::Killed);
        let survived = count(Outcome::Survived);
        let no_coverage = count(Outcome::NoCoverage);
        let timeout = count(Outcome::Timeout);
        let detected = killed + timeout;
        let denominator = detected + survived + no_coverage;
        let invalid = count(Outcome::Invalid);
        let infrastructure_error = count(Outcome::InfrastructureError);
        let skipped = count(Outcome::Skipped);
        let resource_exhausted = count(Outcome::ResourceExhausted);
        Self {
            total: results.len(),
            killed,
            survived,
            no_coverage,
            invalid,
            timeout,
            infrastructure_error,
            resource_exhausted,
            skipped,
            detected,
            score_denominator: denominator,
            score: (denominator > 0).then(|| 100.0 * detected as f64 / denominator as f64),
            complete: invalid + infrastructure_error + resource_exhausted + skipped == 0,
        }
    }

    /// Whether the run's outcomes may be saved for reuse: a complete run with no
    /// timeouts. A timeout depends on the machine's speed and load, so it is
    /// evidence for this run only and is never replayed from the cache.
    pub fn cacheable(&self) -> bool {
        self.complete && self.timeout == 0
    }

    /// 0: complete with no survivors; 1: survivors/no coverage; 2: incomplete/error.
    pub fn exit_code(&self) -> u8 {
        if !self.complete {
            2
        } else if self.survived + self.no_coverage > 0 {
            1
        } else {
            0
        }
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub schema_version: u32,
    pub run_id: String,
    pub baseline: Response,
    pub mutants: Vec<MutantResult>,
    pub diagnostics: Vec<String>,
    pub summary: Summary,
    pub cache: CacheReport,
    pub resources: serde_json::Value,
    pub sources: Vec<SourceBinding>,
    pub mutators: MutatorSelection,
}

/// Every mutator family this version can generate, sorted.
pub const MUTATOR_FAMILIES: [&str; 17] = [
    "arithmetic",
    "array-declaration",
    "arrow-function",
    "assignment-operator",
    "block-statement",
    "boolean-literal",
    "comparison-boundary",
    "conditional-expression",
    "equality-operator",
    "logical-operator",
    "method-expression",
    "object-literal",
    "optional-chaining",
    "regex",
    "string-literal",
    "unary-operator",
    "update-operator",
];

/// Binds report evidence to the exact bytes of one `--source` file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceBinding {
    pub file: String,
    pub sha256: String,
    pub mutants: usize,
}

/// Machine-readable mutator selection (`all` or an explicit `subset`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MutatorSelection {
    pub selection: &'static str,
    pub families: Vec<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_timeout_kind_is_optional_and_only_a_stalled_worker_is_not_genuine() {
        let response = |kind: Option<&str>| {
            let mut value = serde_json::json!({"protocol": 1, "runId": "r", "jobId": "j",
                "generation": 0, "outcome": "timeout",
                "tests": {"passed": 0, "failed": 0, "skipped": 0}, "errors": []});
            if let Some(kind) = kind {
                value["timeoutKind"] = kind.into();
            }
            serde_json::from_value::<Response>(value)
        };
        assert_eq!(response(None).unwrap().timeout_kind, None);
        for (wire, kind, genuine) in [
            ("test-timeout", TimeoutKind::TestTimeout, true),
            ("busy", TimeoutKind::Busy, true),
            ("idle", TimeoutKind::Idle, false),
        ] {
            let parsed = response(Some(wire)).unwrap();
            assert_eq!(parsed.timeout_kind, Some(kind));
            assert_eq!(kind.is_genuine(), genuine);
            assert_eq!(serde_json::to_value(&parsed).unwrap()["timeoutKind"], wire);
        }
        assert!(response(Some("spinning")).is_err());
    }

    #[test]
    fn request_pool_is_optional_and_round_trips() {
        let value = serde_json::json!({"protocol": 1, "runId": "r", "jobId": "j", "generation": 0,
            "kind": "baseline", "root": "/p", "config": "/p/c", "deadlineMs": 10, "mutation": null});
        let mut request: Request = serde_json::from_value(value).unwrap();
        assert!(request.pool.is_none());
        assert!(
            serde_json::to_value(&request)
                .unwrap()
                .get("pool")
                .is_none()
        );
        request.pool = Some("threads".into());
        let serialized = serde_json::to_value(&request).unwrap();
        assert_eq!(serialized["pool"], "threads");
        assert_eq!(
            serde_json::from_value::<Request>(serialized).unwrap().pool,
            request.pool
        );
    }

    #[test]
    fn infrastructure_is_never_a_kill_and_empty_pass_is_rejected() {
        let request = Request {
            lanes: None,
            protocol: 1,
            run_id: "r".into(),
            job_id: "j".into(),
            generation: 1,
            kind: "mutant".into(),
            root: "/".into(),
            config: "/c".into(),
            deadline_ms: 10,
            workers: None,
            pool: None,
            mutation: None,
            collect_coverage: None,
            coverage_dir: None,
            coverage_maps: None,
            resident: None,
            selection: None,
            bypass_zygote: None,
            precollect: None,
            cpu_budget_ms: None,
            hit_limit: None,
            evaluation_limit: None,
        };
        let mut response = Response {
            lanes: None,
            protocol: 1,
            run_id: "r".into(),
            job_id: "j".into(),
            generation: 1,
            outcome: TestOutcome::InfrastructureError,
            tests: Tests::default(),
            errors: vec!["crash".into()],
            coverage: None,
            coverage_file: None,
            coverage_maps: None,
            resident: None,
            file_timings: None,
            timeout_kind: None,
        };
        assert_eq!(response.mutant_outcome(), Outcome::InfrastructureError);
        assert!(response.validate(&request).is_ok());
        response.outcome = TestOutcome::Passed;
        assert!(response.validate(&request).is_err());
        response.outcome = TestOutcome::Failed;
        response.errors.clear();
        assert!(response.validate(&request).is_err());
        response.tests.failed = 1;
        assert!(response.validate(&request).is_ok());
        // A suite that fails while it is collected has an error but no failed test.
        response.tests.failed = 0;
        response.errors = vec!["TypeError: x is not a function".into()];
        assert!(response.validate(&request).is_ok());
        assert_eq!(response.mutant_outcome(), Outcome::Killed);
        response.tests.failed = 1;
        response.generation = 2;
        assert!(response.validate(&request).is_err());
    }

    #[test]
    fn lane_batches_need_one_valid_result_per_lane_and_no_result_of_their_own() {
        let lane = |job: &str| Request {
            lanes: None,
            protocol: 1,
            run_id: "r".into(),
            job_id: job.into(),
            generation: 1,
            kind: "mutant".into(),
            root: "/".into(),
            config: "/c".into(),
            deadline_ms: 10,
            workers: None,
            pool: None,
            mutation: None,
            collect_coverage: None,
            coverage_dir: None,
            coverage_maps: None,
            resident: None,
            selection: None,
            bypass_zygote: None,
            precollect: None,
            cpu_budget_ms: None,
            hit_limit: None,
            evaluation_limit: None,
        };
        let result = |job: &str, outcome| Response {
            lanes: None,
            protocol: 1,
            run_id: "r".into(),
            job_id: job.into(),
            generation: 1,
            outcome,
            tests: Tests::default(),
            errors: vec![],
            coverage: None,
            coverage_file: None,
            coverage_maps: None,
            resident: None,
            file_timings: None,
            timeout_kind: None,
        };
        let mut batch = lane("a");
        batch.lanes = Some(vec![lane("a"), lane("b")]);
        let crashed = TestOutcome::InfrastructureError;
        let mut valid = result("a", TestOutcome::Skipped);
        valid.lanes = Some(vec![result("a", crashed), result("b", crashed)]);
        assert!(valid.validate(&batch).is_ok());

        let rejected = |change: &dyn Fn(&mut Response)| {
            let mut response = valid.clone();
            change(&mut response);
            response.validate(&batch).unwrap_err()
        };
        fn lanes(response: &mut Response) -> &mut Vec<Response> {
            response.lanes.as_mut().unwrap()
        }
        assert!(
            rejected(&|r| {
                lanes(r).pop();
            })
            .contains("inventory")
        );
        assert!(rejected(&|r| lanes(r)[1].lanes = Some(vec![])).contains("nested"));
        assert!(rejected(&|r| lanes(r)[1].job_id = "z".into()).contains("stale"));
        assert!(rejected(&|r| r.outcome = TestOutcome::Failed).contains("of its own"));
        assert!(rejected(&|r| r.errors.push("x".into())).contains("of its own"));
        assert!(rejected(&|r| r.tests.failed = 1).contains("of its own"));

        // Only a failed batch may omit the lanes, and only a batch may have them.
        let mut failed = result("a", crashed);
        assert!(failed.validate(&batch).is_ok());
        failed.outcome = TestOutcome::Skipped;
        assert!(failed.validate(&batch).unwrap_err().contains("inventory"));
        assert!(
            valid
                .validate(&lane("a"))
                .unwrap_err()
                .contains("inventory")
        );
    }

    #[test]
    fn no_results_have_no_score() {
        let summary = Summary::from_results(&[]);
        assert_eq!(summary.score, None);
        assert_eq!(summary.score_denominator, 0);
    }

    fn outcome_result(outcome: Outcome) -> MutantResult {
        let position = |column| Position {
            offset: column,
            line: 1,
            column,
        };
        MutantResult {
            id: "m".into(),
            file: "a.ts".into(),
            operator: "op".into(),
            original: "a".into(),
            replacement: "b".into(),
            location: Location {
                start: position(0),
                end: position(1),
            },
            outcome,
            tests: Tests::default(),
            errors: vec![],
            selection: None,
            deadline_ms: None,
            provenance: Provenance {
                source: "execution".into(),
                reason: "test".into(),
                fingerprint: None,
                original_run_id: None,
            },
        }
    }

    fn summary_of(outcomes: &[Outcome]) -> Summary {
        let results: Vec<_> = outcomes.iter().copied().map(outcome_result).collect();
        Summary::from_results(&results)
    }

    #[test]
    fn a_timeout_counts_as_detected_in_the_score_like_stryker() {
        use Outcome::*;
        let summary = summary_of(&[Killed, Timeout, Survived, NoCoverage]);
        assert_eq!(
            (summary.killed, summary.timeout, summary.detected),
            (1, 1, 2)
        );
        assert_eq!(summary.score_denominator, 4);
        assert_eq!(summary.score, Some(50.0));
        // The outcome stays its own value and is not folded into `killed`.
        assert_eq!(summary.killed, 1);
        assert!(summary.complete);
    }

    #[test]
    fn a_run_with_timeouts_exits_like_a_run_with_kills() {
        use Outcome::*;
        assert_eq!(summary_of(&[Killed, Timeout]).exit_code(), 0);
        assert_eq!(summary_of(&[Timeout]).score, Some(100.0));
        assert_eq!(summary_of(&[Timeout, Survived]).exit_code(), 1);
        assert_eq!(summary_of(&[Timeout, NoCoverage]).exit_code(), 1);
    }

    #[test]
    fn other_non_verdicts_stay_excluded_and_incomplete() {
        use Outcome::*;
        for outcome in [Invalid, InfrastructureError, ResourceExhausted, Skipped] {
            let summary = summary_of(&[Killed, Timeout, outcome]);
            assert!(!summary.complete, "{outcome:?}");
            assert_eq!(summary.exit_code(), 2, "{outcome:?}");
            assert_eq!(summary.score_denominator, 2, "{outcome:?}");
            assert_eq!(summary.score, Some(100.0), "{outcome:?}");
        }
    }

    #[test]
    fn only_a_complete_run_without_timeouts_is_cacheable() {
        use Outcome::*;
        assert!(summary_of(&[Killed, Survived]).cacheable());
        assert!(!summary_of(&[Killed, Timeout]).cacheable());
        assert!(!summary_of(&[Killed, Invalid]).cacheable());
    }
    fn coverage() -> Coverage {
        Coverage {
            complete: true,
            tests: vec![
                TestIdentity {
                    id: "first".into(),
                    file: "/a.test.ts".into(),
                    name: "first test".into(),
                    duration_ms: None,
                },
                TestIdentity {
                    id: "later".into(),
                    file: "/a.test.ts".into(),
                    name: "suite > later test".into(),
                    duration_ms: None,
                },
                TestIdentity {
                    id: "other".into(),
                    file: "/b.test.ts".into(),
                    name: "other".into(),
                    duration_ms: None,
                },
            ],
            hits: vec![
                Hit {
                    mutant_id: "covered".into(),
                    tests: vec!["first".into()],
                    outside_test: false,
                    ..Default::default()
                },
                Hit {
                    mutant_id: "uncovered".into(),
                    tests: vec![],
                    outside_test: false,
                    ..Default::default()
                },
            ],
            reasons: vec![],
            unprobed: Default::default(),
            hit_counts: None,
            module_evaluations: None,
        }
    }

    #[test]
    fn decoded_ranges_round_trip_across_growth_boundaries() {
        // Allocators may keep spare capacity after shrink_to_fit.
        for count in [0, 1, 1024, 1025] {
            let hit = Hit {
                mutant_id: "scattered".into(),
                test_ranges: (0..count).map(|i| [2 * i, 2 * i]).collect(),
                ..Default::default()
            };
            let bytes = serde_json::to_vec(&hit).unwrap();
            let decoded: Hit = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(decoded.test_ranges, hit.test_ranges);
            assert_eq!(serde_json::to_vec(&decoded).unwrap(), bytes);
        }
    }

    #[test]
    fn index_runs_expand_to_the_test_ids_they_name() {
        let mut compact = coverage();
        compact.hits = vec![
            Hit {
                mutant_id: "load".into(),
                test_ranges: vec![[0, 2]],
                ..Default::default()
            },
            Hit {
                mutant_id: "apart".into(),
                test_ranges: vec![[0, 0], [2, 2]],
                ..Default::default()
            },
            Hit {
                mutant_id: "explicit".into(),
                tests: vec!["later".into()],
                ..Default::default()
            },
        ];
        compact.expand_ranges().unwrap();
        let ids = |name: &str| {
            compact
                .hits
                .iter()
                .find(|hit| hit.mutant_id == name)
                .unwrap()
                .clone()
        };
        assert_eq!(ids("load").tests, ["first", "later", "other"]);
        assert_eq!(ids("apart").tests, ["first", "other"]);
        assert_eq!(ids("explicit").tests, ["later"]);
        assert!(compact.hits.iter().all(|hit| hit.test_ranges.is_empty()));
        // Expanded hits select as explicit ones do.
        assert_eq!(
            compact.select("apart", Granularity::File).files,
            ["/a.test.ts", "/b.test.ts"]
        );
        // The ranges never reach a report.
        assert!(
            !serde_json::to_string(&compact)
                .unwrap()
                .contains("testRanges")
        );
    }

    /// A suite far past the 1 MiB response limit, as an adapter reports it: `files`
    /// files of `per_file` tests, in the sorted order whose runs are per-file.
    fn huge(files: usize, per_file: usize) -> Coverage {
        let tests = (0..files)
            .flat_map(|file| {
                (0..per_file).map(move |test| TestIdentity {
                    id: format!("{file:06x}_{test}"),
                    file: format!("/project/test/f{file:05}.test.ts"),
                    name: format!("suite {file} > case {test} handles an ordinary example"),
                    duration_ms: None,
                })
            })
            .collect::<Vec<_>>();
        let total = tests.len() as u64;
        Coverage {
            complete: true,
            tests,
            hits: vec![
                // One test of one file.
                Hit {
                    mutant_id: "narrow".into(),
                    test_ranges: vec![[7 * per_file as u64 + 3, 7 * per_file as u64 + 3]],
                    ..Default::default()
                },
                // Every test of three files, apart.
                Hit {
                    mutant_id: "three".into(),
                    test_ranges: vec![
                        [0, per_file as u64 - 1],
                        [100 * per_file as u64, 101 * per_file as u64 - 1],
                        [total - per_file as u64, total - 1],
                    ],
                    ..Default::default()
                },
                // Every test: a mutant reached while a module every file imports loads.
                Hit {
                    mutant_id: "all".into(),
                    test_ranges: vec![[0, total - 1]],
                    ..Default::default()
                },
                Hit {
                    mutant_id: "unreached".into(),
                    ..Default::default()
                },
            ],
            reasons: vec![],
            unprobed: Default::default(),
            hit_counts: None,
            module_evaluations: None,
        }
    }

    #[test]
    fn a_huge_suites_runs_select_narrowly_without_expanding() {
        // 25,000 tests: the inventory alone is several MiB, far past one response.
        let coverage = huge(500, 50);
        assert_eq!(coverage.tests.len(), 25_000);
        assert!(serde_json::to_vec(&coverage.tests).unwrap().len() > 2 * 1024 * 1024);
        coverage.check_ranges().unwrap();
        assert_eq!(coverage.range_ids(), 1 + 150 + 25_000);

        let narrow = coverage.select("narrow", Granularity::File);
        assert_eq!(narrow.mode, "files");
        assert_eq!(narrow.files, ["/project/test/f00007.test.ts"]);
        assert_eq!((narrow.selected_tests, narrow.total_tests), (50, 25_000));

        let three = coverage.select("three", Granularity::File);
        assert_eq!(three.mode, "files");
        assert_eq!(three.files.len(), 3);
        assert_eq!(three.selected_tests, 150);

        // Reaching every test is the only way to select the whole suite.
        let all = coverage.select("all", Granularity::File);
        assert_eq!(all.mode, "files");
        assert_eq!(all.files.len(), 500);
        assert_eq!(all.selected_tests, 25_000);
        assert_eq!(coverage.select("unreached", Granularity::File).mode, "none");

        // Selection never built ids: the runs are still runs.
        assert!(coverage.hits.iter().all(|hit| hit.tests.is_empty()));
    }

    #[test]
    fn selection_refuses_malformed_runs_instead_of_narrowing() {
        let mut coverage = huge(4, 5);
        coverage.hits[0].test_ranges = vec![[3, 99]];
        let outside = coverage.select("narrow", Granularity::File);
        assert_eq!(outside.mode, "full");
        assert!(outside.reasons.contains(&"invalid-test-ranges".to_string()));
        coverage.hits[0].test_ranges = vec![[2, 4], [3, 3]];
        assert_eq!(coverage.select("narrow", Granularity::File).mode, "full");
        coverage.hits[0].test_ranges = vec![[0, 0]];
        coverage.hits[0].tests = vec!["000000_0".into()];
        assert_eq!(coverage.select("narrow", Granularity::File).mode, "full");
        assert!(coverage.check_ranges().is_err());
    }

    #[test]
    fn repeated_selection_preserves_duplicate_lookup_rules() {
        let mut coverage = coverage();
        coverage.tests[2].id = "first".into();
        coverage.hits.push(Hit {
            mutant_id: "covered".into(),
            tests: vec!["later".into()],
            ..Default::default()
        });
        let selector = coverage.selector();
        // The first hit wins, but an explicit test ID resolves to its last occurrence.
        assert_eq!(
            selector.select("covered", Granularity::Test).files,
            ["/b.test.ts"]
        );
        assert_eq!(selector.select("uncovered", Granularity::File).mode, "none");
        assert_eq!(
            selector.select("covered", Granularity::File).files,
            ["/b.test.ts"]
        );
    }

    #[test]
    fn a_coverage_file_is_named_plainly_and_only_for_a_collecting_baseline() {
        for name in ["coverage-1-0.json", "a.b_c-d"] {
            assert!(is_plain_file_name(name), "{name}");
        }
        for name in [
            "",
            ".hidden",
            "../x",
            "a/b",
            "a\\b",
            "a b",
            "nul\0",
            &"x".repeat(129),
        ] {
            assert!(!is_plain_file_name(name), "{name:?}");
        }
        let request = |directory: Option<&str>, collecting: bool| -> Request {
            serde_json::from_value(serde_json::json!({
                "protocol": 1, "runId": "r", "jobId": "j", "generation": 1,
                "kind": "baseline", "root": "/p", "config": "/p/c", "deadlineMs": 10,
                "mutation": null,
                "collectCoverage": collecting.then(Vec::<serde_json::Value>::new),
                "coverageDir": directory,
            }))
            .unwrap()
        };
        let response = |file: &str, inline: bool| -> Response {
            serde_json::from_value(serde_json::json!({
                "protocol": 1, "runId": "r", "jobId": "j", "generation": 1,
                "outcome": "skipped", "tests": {"passed": 0, "failed": 0, "skipped": 0},
                "errors": [],
                "coverageFile": file,
                "coverage": inline.then(|| serde_json::json!({
                    "complete": false, "tests": [], "hits": [], "reasons": []})),
            }))
            .unwrap()
        };
        assert!(
            response("coverage-1-0.json", false)
                .validate(&request(Some("/tmp/d"), true))
                .is_ok()
        );
        for (response, request) in [
            (response("coverage-1-0.json", false), request(None, true)),
            (
                response("coverage-1-0.json", false),
                request(Some("/tmp/d"), false),
            ),
            (response("../escape", false), request(Some("/tmp/d"), true)),
            (
                response("coverage-1-0.json", true),
                request(Some("/tmp/d"), true),
            ),
        ] {
            assert!(
                response
                    .validate(&request)
                    .unwrap_err()
                    .contains("coverage file")
            );
        }
    }

    #[test]
    fn malformed_index_runs_are_refused_and_change_nothing() {
        for ranges in [
            vec![[1, 0]],
            vec![[0, 3]],
            vec![[2, 2], [0, 0]],
            vec![[0, 1], [1, 2]],
        ] {
            let mut bad = coverage();
            bad.hits = vec![Hit {
                mutant_id: "m".into(),
                test_ranges: ranges.clone(),
                ..Default::default()
            }];
            assert!(bad.expand_ranges().is_err(), "{ranges:?}");
            assert_eq!(bad.hits[0].test_ranges, ranges);
            assert!(bad.hits[0].tests.is_empty());
        }
        let mut both = coverage();
        both.hits = vec![Hit {
            mutant_id: "m".into(),
            tests: vec!["first".into()],
            test_ranges: vec![[0, 0]],
            ..Default::default()
        }];
        assert!(both.expand_ranges().is_err());
    }

    #[test]
    fn file_timings_belong_to_baselines_and_must_be_finite() {
        let request = |kind: &str| -> Request {
            serde_json::from_value(serde_json::json!({
                "protocol": 1, "runId": "r", "jobId": "j", "generation": 1,
                "kind": kind, "root": "/p", "config": "/p/c", "deadlineMs": 10,
                "mutation": null
            }))
            .unwrap()
        };
        let response = |timings: Vec<FileTiming>| -> Response {
            serde_json::from_value(serde_json::json!({
                "protocol": 1, "runId": "r", "jobId": "j", "generation": 1,
                "outcome": "skipped", "tests": {"passed": 0, "failed": 0, "skipped": 0},
                "errors": [],
                "fileTimings": timings,
            }))
            .unwrap()
        };
        let timing = |duration_ms| FileTiming {
            file: "/a.test.ts".into(),
            duration_ms,
        };
        assert!(
            response(vec![timing(12.5)])
                .validate(&request("baseline"))
                .is_ok()
        );
        assert!(
            response(vec![timing(-1.0)])
                .validate(&request("baseline"))
                .is_err()
        );
        assert!(
            response(vec![timing(1.0)])
                .validate(&request("mutant"))
                .unwrap_err()
                .contains("file timings")
        );
    }

    #[test]
    fn selection_keeps_sequential_observers_and_requires_explicit_empty_hit() {
        let coverage = coverage();
        let selected = coverage.select("covered", Granularity::File);
        assert_eq!(selected.mode, "files");
        assert_eq!(selected.files, ["/a.test.ts"]);
        assert_eq!(selected.selected_tests, 2);
        assert_eq!(selected.total_tests, 3);
        assert_eq!(coverage.select("uncovered", Granularity::File).mode, "none");
        assert_eq!(coverage.select("missing", Granularity::File).mode, "full");
    }

    #[test]
    fn an_unprobed_file_widens_only_its_own_mutants() {
        let mut coverage = coverage();
        coverage
            .unprobed
            .insert("loose".into(), "src/e.ts: probe-globalThis-conflict".into());
        // The unprobed mutant never reads as uncovered, even with no hit record.
        let loose = coverage.select("loose", Granularity::File);
        assert_eq!(loose.mode, "full");
        assert_eq!(loose.selected_tests, 3);
        assert_eq!(
            loose.reasons,
            ["unprobed-file: src/e.ts: probe-globalThis-conflict"]
        );
        // Every other mutant keeps its narrow selection.
        assert_eq!(coverage.select("covered", Granularity::File).mode, "files");
        assert_eq!(coverage.select("uncovered", Granularity::File).mode, "none");
        // Run-level uncertainty still widens everything, with its own reasons.
        coverage.complete = false;
        let all = coverage.select("covered", Granularity::File);
        assert_eq!(all.mode, "full");
        assert!(all.reasons.contains(&"incomplete-attribution".to_string()));
    }

    #[test]
    fn an_outside_test_hit_widens_only_its_own_mutant() {
        // Hits while a setup file or module loads have no test to attribute to. They
        // run the full suite for that mutant, but never make the run incomplete.
        let mut coverage = coverage();
        coverage.hits.push(Hit {
            mutant_id: "setup".into(),
            outside_test: true,
            ..Default::default()
        });
        let setup = coverage.select("setup", Granularity::File);
        assert_eq!(setup.mode, "full");
        assert_eq!(setup.selected_tests, 3);
        assert_eq!(setup.reasons, ["outside-test-execution"]);
        assert_eq!(coverage.select("covered", Granularity::File).mode, "files");
        assert_eq!(coverage.select("uncovered", Granularity::File).mode, "none");
    }

    #[test]
    fn uncertain_attribution_always_selects_full_suite() {
        let mut coverage = coverage();
        coverage.hits[0].outside_test = true;
        assert_eq!(coverage.select("covered", Granularity::File).mode, "full");
        // Outside files the inventory does not know leave nothing to narrow to.
        coverage.hits[0].outside_files = vec!["/unknown.test.ts".into()];
        assert_eq!(coverage.select("covered", Granularity::File).mode, "full");
        coverage.hits[0].outside_test = false;
        coverage.hits[0].outside_files.clear();
        coverage.hits[0].tests.push("unknown".into());
        assert_eq!(coverage.select("covered", Granularity::File).mode, "full");
        coverage.complete = false;
        assert_eq!(coverage.select("uncovered", Granularity::File).mode, "full");
        coverage.complete = true;
        coverage.reasons.push("unsupported-context".into());
        assert_eq!(coverage.select("uncovered", Granularity::File).mode, "full");
    }

    #[test]
    fn test_granularity_runs_only_the_covering_tests_of_each_hit_file() {
        let coverage = coverage();
        let selected = coverage.select("covered", Granularity::Test);
        assert_eq!(selected.mode, "files");
        assert_eq!(selected.files, ["/a.test.ts"]);
        assert_eq!(
            selected.file_tests,
            std::collections::BTreeMap::from([(
                "/a.test.ts".to_string(),
                vec!["first test".to_string()]
            )])
        );
        assert_eq!(
            (
                selected.selected_tests,
                selected.filtered_tests,
                selected.total_tests
            ),
            (1, 1, 3)
        );
        assert_eq!(selected.reported_tests(), 2);
        assert_eq!(selected.reasons, ["covering-tests-only"]);
        // The file-level reference keeps the whole file and filters nothing.
        let whole = coverage.select("covered", Granularity::File);
        assert!(whole.file_tests.is_empty());
        assert_eq!((whole.selected_tests, whole.filtered_tests), (2, 0));
        // No hit at all and run-wide fallbacks do not depend on granularity.
        assert_eq!(coverage.select("uncovered", Granularity::Test).mode, "none");
        assert_eq!(coverage.select("missing", Granularity::Test).mode, "full");
    }

    #[test]
    fn a_mutant_evaluated_outside_tests_runs_only_the_files_that_evaluate_it() {
        let mut coverage = coverage();
        // `/a.test.ts` hits it in one test only; `/b.test.ts` also at module load.
        coverage.hits[0].tests = vec!["first".into()];
        coverage.hits[0].outside_test = true;
        coverage.hits[0].outside_files = vec!["/b.test.ts".into()];
        let selected = coverage.select("covered", Granularity::Test);
        assert_eq!(selected.mode, "files");
        assert_eq!(selected.files, ["/a.test.ts", "/b.test.ts"]);
        assert_eq!(
            selected.file_tests,
            std::collections::BTreeMap::from([(
                "/a.test.ts".to_string(),
                vec!["first test".to_string()]
            )])
        );
        assert_eq!((selected.selected_tests, selected.filtered_tests), (2, 1));
        assert!(selected.evaluated_outside_tests());
        // Module load alone selects the whole of that file, and no other.
        coverage.hits[0].tests.clear();
        let load = coverage.select("covered", Granularity::Test);
        assert_eq!(load.files, ["/b.test.ts"]);
        assert!(load.file_tests.is_empty());
        assert_eq!((load.selected_tests, load.filtered_tests), (1, 0));
        // Every file evaluating it leaves the full suite.
        coverage.hits[0].outside_files = vec!["/a.test.ts".into(), "/b.test.ts".into()];
        let full = coverage.select("covered", Granularity::Test);
        assert_eq!(full.mode, "full");
        assert_eq!(full.reasons, ["outside-test-execution"]);
        assert!(!full.evaluated_outside_tests());
    }

    #[test]
    fn a_file_whose_tests_all_cover_the_mutant_runs_whole_and_duplicate_names_run_together() {
        let mut coverage = coverage();
        coverage.hits[0].tests = vec!["first".into(), "later".into(), "other".into()];
        let all = coverage.select("covered", Granularity::Test);
        assert!(all.file_tests.is_empty());
        assert_eq!((all.selected_tests, all.filtered_tests), (3, 0));
        // `a`'s two tests share a full name, which is all the adapter can filter by: the
        // covering one brings the other, so the whole file runs.
        coverage.hits[0].tests = vec!["first".into(), "other".into()];
        coverage.tests[1].name = coverage.tests[0].name.clone();
        let selected = coverage.select("covered", Granularity::Test);
        assert!(selected.file_tests.is_empty());
        assert_eq!((selected.selected_tests, selected.filtered_tests), (3, 0));
        // With a third test of its own name, only the shared name runs, both times.
        coverage.tests.push(TestIdentity {
            id: "more".into(),
            file: "/a.test.ts".into(),
            name: "another".into(),
            duration_ms: None,
        });
        let named = coverage.select("covered", Granularity::Test);
        assert_eq!((named.selected_tests, named.filtered_tests), (3, 1));
        assert_eq!(
            named.file_tests["/a.test.ts"],
            [coverage.tests[0].name.clone()]
        );
        assert_eq!(named.reasons, ["covering-tests-only"]);
    }

    #[test]
    fn a_filtered_selection_is_reported_as_run_plus_skipped_tests() {
        let mut request: Request = serde_json::from_value(serde_json::json!({
            "protocol": 1, "runId": "r", "jobId": "j", "generation": 0,
            "kind": "mutant", "root": "/project", "config": "/project/vitest.config.ts",
            "deadlineMs": 1000, "mutation": null
        }))
        .unwrap();
        request.selection = Some(coverage().select("covered", Granularity::Test));
        let mut response = Response {
            lanes: None,
            protocol: 1,
            run_id: "r".into(),
            job_id: "j".into(),
            generation: 0,
            outcome: TestOutcome::Passed,
            tests: Tests {
                passed: 1,
                failed: 0,
                skipped: 1,
            },
            errors: vec![],
            coverage: None,
            coverage_file: None,
            coverage_maps: None,
            resident: None,
            file_timings: None,
            timeout_kind: None,
        };
        assert!(response.validate(&request).is_ok());
        // Both tests ran: the filter did not apply, which a selected pass must not accept.
        response.tests = Tests {
            passed: 2,
            failed: 0,
            skipped: 0,
        };
        assert!(response.validate(&request).is_err());
    }

    #[test]
    fn huge_suites_filter_without_expanding_unselected_files() {
        let coverage = huge(500, 50);
        let narrow = coverage.select("narrow", Granularity::Test);
        assert_eq!(narrow.files, ["/project/test/f00007.test.ts"]);
        assert_eq!(
            (
                narrow.selected_tests,
                narrow.filtered_tests,
                narrow.total_tests
            ),
            (1, 49, 25_000)
        );
        assert_eq!(
            narrow.file_tests["/project/test/f00007.test.ts"],
            ["suite 7 > case 3 handles an ordinary example"]
        );
        // Reaching every test of a file keeps that file whole.
        let three = coverage.select("three", Granularity::Test);
        assert_eq!((three.selected_tests, three.filtered_tests), (150, 0));
        assert!(three.file_tests.is_empty());
    }

    #[test]
    fn selected_pass_must_match_inventory_and_coverage_must_be_requested() {
        let mut request: Request = serde_json::from_value(serde_json::json!({
            "protocol": 1, "runId": "r", "jobId": "j", "generation": 0,
            "kind": "mutant", "root": "/project", "config": "/project/vitest.config.ts",
            "deadlineMs": 1000, "mutation": null
        }))
        .unwrap();
        request.selection = Some(coverage().select("covered", Granularity::File));
        let mut response = Response {
            lanes: None,
            protocol: 1,
            run_id: "r".into(),
            job_id: "j".into(),
            generation: 0,
            outcome: TestOutcome::Passed,
            tests: Tests {
                passed: 1,
                failed: 0,
                skipped: 0,
            },
            errors: vec![],
            coverage: None,
            coverage_file: None,
            coverage_maps: None,
            resident: None,
            file_timings: None,
            timeout_kind: None,
        };
        assert!(response.validate(&request).is_err());
        response.tests.passed = 2;
        assert!(response.validate(&request).is_ok());
        response.coverage = Some(coverage());
        assert!(response.validate(&request).is_err());
        request.collect_coverage = Some(vec![]);
        assert!(response.validate(&request).is_ok());
        response.tests.passed = u64::MAX;
        response.tests.skipped = 1;
        assert!(response.validate(&request).is_err());
    }

    #[test]
    fn executed_results_must_acknowledge_exactly_the_resident_modules() {
        let mut request: Request = serde_json::from_value(serde_json::json!({
            "protocol": 1, "runId": "r", "jobId": "j", "generation": 0,
            "kind": "baseline", "root": "/project", "config": "/project/vitest.config.ts",
            "deadlineMs": 1000, "mutation": null
        }))
        .unwrap();
        let module = Mutation {
            id: "__oximut_resident__".into(),
            file: "/project/a.ts".into(),
            code: "".into(),
            map: serde_json::json!({}).into(),
        };
        let mut response = Response {
            lanes: None,
            protocol: 1,
            run_id: "r".into(),
            job_id: "j".into(),
            generation: 0,
            outcome: TestOutcome::Passed,
            tests: Tests {
                passed: 1,
                failed: 0,
                skipped: 0,
            },
            errors: vec![],
            coverage: None,
            coverage_file: None,
            coverage_maps: None,
            resident: Some(1),
            file_timings: None,
            timeout_kind: None,
        };
        assert!(
            response
                .validate(&request)
                .unwrap_err()
                .contains("unsolicited")
        );
        request.resident = Some(std::sync::Arc::new(vec![module.clone(), module]));
        assert!(
            response
                .validate(&request)
                .unwrap_err()
                .contains("acknowledge")
        );
        response.resident = Some(2);
        assert!(response.validate(&request).is_ok());
        for outcome in [
            TestOutcome::Failed,
            TestOutcome::Invalid,
            TestOutcome::Skipped,
        ] {
            response.outcome = outcome;
            response.tests = Tests {
                passed: 0,
                failed: 1,
                skipped: 0,
            };
            response.resident = None;
            assert!(
                response
                    .validate(&request)
                    .unwrap_err()
                    .contains("acknowledge")
            );
        }
        // Runner-level failures carry no test evidence to validate.
        for outcome in [
            TestOutcome::Timeout,
            TestOutcome::InfrastructureError,
            TestOutcome::ResourceExhausted,
        ] {
            response.outcome = outcome;
            assert!(response.validate(&request).is_ok());
        }
    }
}
