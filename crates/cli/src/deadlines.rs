//! Job deadlines.
//!
//! A fixed deadline cannot fit every project: a mutant that is evaluated at
//! module load legitimately runs the whole suite, and a baseline of a large
//! suite takes minutes, while an infinite-loop mutant in a tiny file should not
//! hold a worker for as long as either. The deadline of a job is therefore
//! derived from how long the tests it runs took in the baseline, as StrykerJS
//! derives its own (`netTime * timeoutFactor + timeoutMS`):
//!
//! ```text
//! mutant deadline = baseline time of the test files the mutant runs * factor + constant
//! ```
//!
//! The constant covers what the baseline does not measure: forking a worker,
//! collecting the test files and, for the first job of a cold controller, its
//! start-up (job deadlines include it). `--timeout-ms` keeps its documented
//! meaning, an explicit deadline for every job, and turns the derivation off.
use oximut_core::{Coverage, FileTiming, Response, Selection};
use std::collections::{BTreeMap, HashMap};

/// The longest any job may be given, the bound `--timeout-ms` always had.
pub const MAX_TIMEOUT_MS: u64 = 86_400_000;
/// Baselines (original and instrumented) run the whole suite once, with a cold
/// controller. Generous by default, like StrykerJS's five-minute dry run.
pub const DEFAULT_BASELINE_TIMEOUT_MS: u64 = 600_000;
pub const DEFAULT_TIMEOUT_FACTOR: f64 = 1.5;
pub const DEFAULT_TIMEOUT_CONSTANT_MS: u64 = 10_000;
/// The constant of a mutant that runs as a lane of the shared controller. Its
/// deadline starts when its worker is asked to run, after the controller is warm,
/// the template ready and the worker forked, so it covers only what happens inside
/// the run: collection (already behind a precollected template), the result and a
/// loaded host's jitter. Measured on a traced colord-scale run (4 workers): the
/// non-test part of a lane's run is 3 ms to start collecting, 7 ms (p90 15 ms) to
/// collect and 12 ms (p90 34 ms) from the last test to the result, so 5 s is more
/// than 50 times the p90 and equals what StrykerJS adds. Cold controller start-up,
/// worker forks and the lane's reruns on an ordinary worker keep
/// [`DEFAULT_TIMEOUT_CONSTANT_MS`].
pub const DEFAULT_LANE_CONSTANT_MS: u64 = 5_000;
/// Warming a spare controller runs no tests.
pub const WARM_TIMEOUT_MS: u64 = 30_000;
/// The largest `--timeout-factor`, so that `time * factor` stays representable.
pub const MAX_TIMEOUT_FACTOR: f64 = 1000.0;

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Deadlines {
    /// `--timeout-ms`: one deadline for every job. Mutant deadlines are not derived.
    pub fixed_ms: Option<u64>,
    /// `--baseline-timeout-ms`, else `--timeout-ms`, else the default.
    pub baseline_ms: u64,
    pub factor: f64,
    /// Added to jobs that run as lanes of a shared controller with rolling lanes;
    /// see [`DEFAULT_LANE_CONSTANT_MS`]. An explicit `--timeout-constant-ms` sets both.
    pub lane_constant_ms: u64,
    /// Added to every other mutant job: it covers a cold controller's start-up and
    /// the fork of the worker too.
    pub constant_ms: u64,
}

impl Default for Deadlines {
    fn default() -> Self {
        Self {
            fixed_ms: None,
            baseline_ms: DEFAULT_BASELINE_TIMEOUT_MS,
            factor: DEFAULT_TIMEOUT_FACTOR,
            lane_constant_ms: DEFAULT_LANE_CONSTANT_MS,
            constant_ms: DEFAULT_TIMEOUT_CONSTANT_MS,
        }
    }
}

impl Deadlines {
    /// What one spare controller may take to warm.
    pub fn warm_ms(&self) -> u64 {
        self.fixed_ms.unwrap_or(WARM_TIMEOUT_MS)
    }

    /// The deadline of a mutant job that runs `selection` (`None`: the whole suite).
    pub fn for_mutant(&self, timings: &SuiteTimings, selection: Option<&Selection>) -> u64 {
        self.derive(timings, selection, self.constant_ms)
    }

    /// The deadline of such a job when it runs as a lane of a shared controller.
    pub fn for_lane(&self, timings: &SuiteTimings, selection: Option<&Selection>) -> u64 {
        self.derive(timings, selection, self.lane_constant_ms)
    }

    /// What a lane's deadline gains when its job runs on an ordinary worker instead
    /// (a rerun, a fallback): the difference between the two constants.
    pub fn cold_extra_ms(&self) -> u64 {
        if self.fixed_ms.is_some() {
            return 0;
        }
        self.constant_ms.saturating_sub(self.lane_constant_ms)
    }

    fn derive(&self, timings: &SuiteTimings, selection: Option<&Selection>, constant: u64) -> u64 {
        if let Some(fixed) = self.fixed_ms {
            return fixed;
        }
        let time = timings.run_time_ms(selection);
        let scaled = (time * self.factor).ceil();
        let scaled = if scaled.is_finite() {
            scaled.min(MAX_TIMEOUT_MS as f64) as u64
        } else {
            MAX_TIMEOUT_MS
        };
        scaled.saturating_add(constant).clamp(1, MAX_TIMEOUT_MS)
    }
}

/// What the baselines say about how long the suite takes.
#[derive(Debug, Default)]
pub struct SuiteTimings {
    /// Per test file: the longest it took in any baseline run (those run with
    /// parallel workers and probes, so the longest is the conservative one).
    files: BTreeMap<String, f64>,
    /// The longest a whole baseline job took, from the controller's view.
    wall_ms: f64,
    /// Used to scale the wall time when only some of the tests run.
    total_tests: u64,
    /// Baseline file concurrency, since a mutant runs its files one after another.
    workers: u64,
    /// Per test (file, full name): how long it took in the instrumented baseline. Only
    /// for files whose tests all reported a time, so a partial sum never understates a
    /// deadline.
    tests: HashMap<(String, String), f64>,
    /// Per file, the sum of those test times: the part of the file's time that a
    /// per-test selection that skips some of its tests does not pay.
    file_tests_ms: BTreeMap<String, f64>,
}

impl SuiteTimings {
    pub fn new(workers: usize) -> Self {
        Self {
            workers: workers.max(1) as u64,
            ..Self::default()
        }
    }

    /// Records one finished baseline job: its wall time and, when the adapter
    /// reported them, its per-file times.
    pub fn observe(&mut self, response: &Response, wall_ms: f64) {
        self.wall_ms = self.wall_ms.max(wall_ms);
        let executed = response.tests.passed + response.tests.failed + response.tests.skipped;
        self.total_tests = self.total_tests.max(executed);
        for FileTiming { file, duration_ms } in response.file_timings.iter().flatten() {
            let entry = self.files.entry(file.clone()).or_insert(0.0);
            *entry = entry.max(*duration_ms);
        }
    }

    /// Records the per-test times of a validated baseline inventory, so a per-test
    /// selection is given the time of the tests it runs plus the file's fixed cost
    /// (import, environment, collection and the like), not the whole file's.
    pub fn observe_tests(&mut self, coverage: &Coverage) {
        let mut per_file: BTreeMap<&str, (f64, bool)> = BTreeMap::new();
        for test in &coverage.tests {
            let entry = per_file.entry(test.file.as_str()).or_insert((0.0, true));
            match test.duration_ms {
                Some(ms) if ms.is_finite() && ms >= 0.0 => entry.0 += ms,
                _ => entry.1 = false,
            }
        }
        let timed: std::collections::HashSet<&str> = per_file
            .iter()
            .filter(|(_, (_, complete))| *complete)
            .map(|(file, _)| *file)
            .collect();
        for test in &coverage.tests {
            if let (true, Some(ms)) = (timed.contains(test.file.as_str()), test.duration_ms) {
                let entry = self
                    .tests
                    .entry((test.file.clone(), test.name.clone()))
                    .or_insert(0.0);
                *entry = entry.max(ms);
            }
        }
        for (file, (sum, complete)) in per_file {
            if complete {
                let entry = self.file_tests_ms.entry(file.to_string()).or_insert(0.0);
                *entry = entry.max(sum);
            }
        }
    }

    /// The time a job takes in one file: whole, or for a per-test selection the
    /// file's fixed cost plus the tests it runs, when those were measured.
    fn file_ms(&self, file: &str, selection: &Selection) -> Option<f64> {
        let whole = self.files.get(file).copied()?;
        let Some(names) = selection.file_tests.get(file) else {
            return Some(whole);
        };
        let (Some(all), Some(run)) = (
            self.file_tests_ms.get(file),
            names
                .iter()
                .map(|name| self.tests.get(&(file.to_string(), name.clone())).copied())
                .sum::<Option<f64>>(),
        ) else {
            return Some(whole);
        };
        // Tests of a file run one after another, so the sum cannot exceed the file.
        Some((whole - all).max(0.0) + run)
    }

    /// The merged per-file times, for the report.
    pub fn file_timings(&self) -> Option<Vec<FileTiming>> {
        (!self.files.is_empty()).then(|| {
            self.files
                .iter()
                .map(|(file, duration_ms)| FileTiming {
                    file: file.clone(),
                    duration_ms: *duration_ms,
                })
                .collect()
        })
    }

    /// The whole suite run in one worker, files one after another, as a mutant
    /// that selects every test does.
    fn full_suite_ms(&self) -> f64 {
        if self.files.is_empty() {
            // No per-file evidence: a baseline's wall time spread over its workers.
            self.wall_ms * self.workers as f64
        } else {
            self.files.values().sum()
        }
    }

    /// How long a job that runs `selection` takes in the baseline.
    fn run_time_ms(&self, selection: Option<&Selection>) -> f64 {
        let full = self.full_suite_ms();
        let Some(selection) = selection else {
            return full;
        };
        if selection.mode != "files" {
            return full;
        }
        let measured: Option<f64> = selection
            .files
            .iter()
            .map(|file| self.file_ms(file, selection))
            .sum();
        measured.unwrap_or_else(|| {
            // A file the adapter did not time: its share of the tests.
            let share = selection.selected_tests as f64 / selection.total_tests.max(1) as f64;
            full * share.clamp(0.0, 1.0)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use oximut_core::Tests;

    fn baseline(timings: &[(&str, f64)], tests: u64) -> Response {
        Response {
            lanes: None,
            protocol: 1,
            run_id: String::new(),
            job_id: String::new(),
            generation: 0,
            outcome: oximut_core::TestOutcome::Passed,
            tests: Tests {
                passed: tests,
                failed: 0,
                skipped: 0,
            },
            errors: vec![],
            coverage: None,
            coverage_file: None,
            resident: None,
            timeout_kind: None,
            file_timings: Some(
                timings
                    .iter()
                    .map(|(file, duration_ms)| FileTiming {
                        file: (*file).into(),
                        duration_ms: *duration_ms,
                    })
                    .collect(),
            ),
        }
    }

    fn files(selected: &[&str], tests: u64, total: u64) -> Selection {
        Selection {
            mode: "files".into(),
            files: selected.iter().map(|file| (*file).into()).collect(),
            file_tests: Default::default(),
            selected_tests: tests,
            filtered_tests: 0,
            total_tests: total,
            expected_skipped: 0,
            reasons: vec![],
        }
    }

    fn suite() -> SuiteTimings {
        let mut timings = SuiteTimings::new(4);
        timings.observe(
            &baseline(&[("/a.test.ts", 200.0), ("/b.test.ts", 40_000.0)], 10),
            12_000.0,
        );
        timings
    }

    #[test]
    fn a_mutant_is_given_the_time_of_the_files_it_runs_times_the_factor_plus_the_constant() {
        let deadlines = Deadlines::default();
        assert_eq!(
            deadlines.for_mutant(&suite(), Some(&files(&["/a.test.ts"], 4, 10))),
            300 + 10_000
        );
        assert_eq!(
            deadlines.for_mutant(
                &suite(),
                Some(&files(&["/a.test.ts", "/b.test.ts"], 10, 10))
            ),
            (40_200.0 * 1.5) as u64 + 10_000
        );
    }

    #[test]
    fn a_mutant_that_runs_the_whole_suite_is_given_the_whole_suite() {
        let deadlines = Deadlines::default();
        let whole = (40_200.0 * 1.5) as u64 + 10_000;
        let full = Selection {
            mode: "full".into(),
            ..files(&[], 10, 10)
        };
        assert_eq!(deadlines.for_mutant(&suite(), Some(&full)), whole);
        // Test selection off: no selection at all.
        assert_eq!(deadlines.for_mutant(&suite(), None), whole);
    }

    #[test]
    fn the_constant_is_the_floor_and_the_bound_holds() {
        let deadlines = Deadlines {
            constant_ms: 5_000,
            ..Deadlines::default()
        };
        let empty = SuiteTimings::new(1);
        assert_eq!(deadlines.for_mutant(&empty, None), 5_000);
        let mut huge = SuiteTimings::new(1);
        huge.observe(&baseline(&[("/a.test.ts", 1e15)], 1), 1e15);
        assert_eq!(deadlines.for_mutant(&huge, None), MAX_TIMEOUT_MS);
    }

    #[test]
    fn a_lane_gets_the_smaller_constant_and_its_rerun_gets_the_difference_back() {
        let deadlines = Deadlines::default();
        let selection = files(&["/a.test.ts"], 4, 10);
        let lane = deadlines.for_lane(&suite(), Some(&selection));
        let cold = deadlines.for_mutant(&suite(), Some(&selection));
        assert_eq!(
            cold - lane,
            DEFAULT_TIMEOUT_CONSTANT_MS - DEFAULT_LANE_CONSTANT_MS
        );
        assert_eq!(lane + deadlines.cold_extra_ms(), cold);
        // The factor still applies to the file time; only the constant differs.
        let time = (suite().run_time_ms(Some(&selection)) * DEFAULT_TIMEOUT_FACTOR).ceil() as u64;
        assert_eq!(lane, time + DEFAULT_LANE_CONSTANT_MS);
        // An explicit constant is every job's constant: nothing to add back.
        let explicit = Deadlines {
            constant_ms: 700,
            lane_constant_ms: 700,
            ..Deadlines::default()
        };
        assert_eq!(explicit.cold_extra_ms(), 0);
        assert_eq!(
            explicit.for_lane(&suite(), Some(&selection)),
            explicit.for_mutant(&suite(), Some(&selection))
        );
        // A fixed deadline is never derived, so it never grows.
        let fixed = Deadlines {
            fixed_ms: Some(1_234),
            ..Deadlines::default()
        };
        assert_eq!(fixed.for_lane(&suite(), None), 1_234);
        assert_eq!(fixed.cold_extra_ms(), 0);
    }

    #[test]
    fn an_explicit_timeout_is_every_jobs_deadline() {
        let deadlines = Deadlines {
            fixed_ms: Some(1_234),
            baseline_ms: 1_234,
            ..Deadlines::default()
        };
        assert_eq!(deadlines.for_mutant(&suite(), None), 1_234);
        assert_eq!(
            deadlines.for_mutant(&suite(), Some(&files(&["/b.test.ts"], 5, 10))),
            1_234
        );
        assert_eq!(deadlines.warm_ms(), 1_234);
        assert_eq!(Deadlines::default().warm_ms(), WARM_TIMEOUT_MS);
    }

    #[test]
    fn without_per_file_times_the_baseline_wall_time_stands_in() {
        let mut timings = SuiteTimings::new(4);
        let mut response = baseline(&[], 100);
        response.file_timings = None;
        timings.observe(&response, 8_000.0);
        let deadlines = Deadlines::default();
        // The whole suite in one worker: four workers' worth of the wall time.
        assert_eq!(deadlines.for_mutant(&timings, None), 48_000 + 10_000);
        // A selection takes its share of the tests.
        assert_eq!(
            deadlines.for_mutant(&timings, Some(&files(&["/x.test.ts"], 25, 100))),
            12_000 + 10_000
        );
    }

    #[test]
    fn a_file_the_adapter_did_not_time_takes_its_share_of_the_suite() {
        let timings = suite();
        let deadlines = Deadlines::default();
        let selection = files(&["/a.test.ts", "/missing.test.ts"], 5, 10);
        assert_eq!(
            deadlines.for_mutant(&timings, Some(&selection)),
            (40_200.0 * 0.5 * 1.5) as u64 + 10_000
        );
    }

    fn coverage(tests: &[(&str, &str, Option<f64>)]) -> Coverage {
        Coverage {
            complete: true,
            tests: tests
                .iter()
                .map(|(id, file, duration_ms)| oximut_core::TestIdentity {
                    id: format!("id-{id}"),
                    file: (*file).into(),
                    name: (*id).into(),
                    duration_ms: *duration_ms,
                })
                .collect(),
            hits: vec![],
            reasons: vec![],
            unprobed: Default::default(),
        }
    }

    #[test]
    fn a_per_test_selection_pays_the_files_fixed_cost_plus_only_the_tests_it_runs() {
        let mut timings = suite();
        timings.observe_tests(&coverage(&[
            ("a1", "/a.test.ts", Some(10.0)),
            ("a2", "/a.test.ts", Some(90.0)),
        ]));
        let mut selection = files(&["/a.test.ts"], 1, 10);
        selection
            .file_tests
            .insert("/a.test.ts".into(), vec!["a1".into()]);
        // 200 ms file, 100 ms of it tests: 100 fixed + the 10 ms test.
        assert_eq!(timings.run_time_ms(Some(&selection)), 110.0);
        // A file that runs whole keeps its whole time.
        assert_eq!(
            timings.run_time_ms(Some(&files(&["/a.test.ts"], 2, 10))),
            200.0
        );
    }

    #[test]
    fn a_per_test_selection_falls_back_to_the_file_time_without_complete_test_times() {
        let mut timings = suite();
        // One test of the file has no time: nothing of the file is trusted.
        timings.observe_tests(&coverage(&[
            ("a1", "/a.test.ts", Some(10.0)),
            ("a2", "/a.test.ts", None),
        ]));
        let mut selection = files(&["/a.test.ts"], 1, 10);
        selection
            .file_tests
            .insert("/a.test.ts".into(), vec!["a1".into()]);
        assert_eq!(timings.run_time_ms(Some(&selection)), 200.0);
        // Never below the file's fixed cost, even when concurrent tests overlap it.
        let mut timings = suite();
        timings.observe_tests(&coverage(&[
            ("a1", "/a.test.ts", Some(150.0)),
            ("a2", "/a.test.ts", Some(150.0)),
        ]));
        selection
            .file_tests
            .insert("/a.test.ts".into(), vec!["a1".into()]);
        assert_eq!(timings.run_time_ms(Some(&selection)), 150.0);
    }

    #[test]
    fn the_slowest_baseline_run_of_a_file_counts_and_is_reported() {
        let mut timings = SuiteTimings::new(1);
        timings.observe(&baseline(&[("/a.test.ts", 100.0)], 1), 10.0);
        timings.observe(&baseline(&[("/a.test.ts", 700.0)], 1), 20.0);
        timings.observe(&baseline(&[("/a.test.ts", 300.0)], 1), 5.0);
        assert_eq!(
            timings.file_timings(),
            Some(vec![FileTiming {
                file: "/a.test.ts".into(),
                duration_ms: 700.0
            }])
        );
        assert_eq!(SuiteTimings::new(1).file_timings(), None);
    }
}
