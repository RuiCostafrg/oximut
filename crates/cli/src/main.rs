//! Sequential fresh-reference and persistent-controller runners.
mod cache;
mod coordinator;
mod deadlines;
mod memory;
mod modes;
mod processes;
mod resources;
mod scheduler;
mod trace;
mod wait;
use oximut_core::{
    Coverage, CoverageSelector, Mutant, MutantResult, Mutation, MutatorSelection, Outcome,
    PROTOCOL, Provenance, Report, Request, Response, SourceBinding, Summary, TestOutcome, Tests,
    TimeoutKind,
};
use std::sync::Arc;
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    env, fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Command, ExitCode, Stdio},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

/// The reason an adapter gives for dropping coverage that does not fit a response.
const COVERAGE_TOO_LARGE: &str = "coverage-payload-too-large";
const HELP: &str = "Usage: oximut [--root DIR] [--config FILE] --source FILE [--source FILE ...]\n  --version           Print the Cargo package version\n  --report FILE       JSON report (- for stdout)\n  --timeout-ms N      Fixed deadline in ms for every job (baselines and mutants); by default mutant deadlines are derived from the baseline: the time of the test files the mutant runs * --timeout-factor + --timeout-constant-ms. A mutant that runs out of an N shorter than its tests take in the baseline is an infrastructure-error, not a timeout\n  --baseline-timeout-ms N Deadline of each baseline run (default 600000 ms; --timeout-ms when that is given)\n  --timeout-factor F  Multiplier of the baseline time of a mutant's tests in its derived deadline (default 1.5)\n  --timeout-constant-ms N Added to every derived mutant deadline for worker start-up and collection (default 10000 ms; 5000 ms for a mutant that runs as a rolling lane of the shared controller, whose clock starts when its worker runs; such a mutant is also stopped once its worker has used its tests' time * --timeout-factor + 1000 ms of CPU, unless this flag or --timeout-ms is given)\n  --workers N|auto    Maximum simultaneous mutation jobs / persistent baseline files, 1..1024 (default auto: the CPUs this process may use, per the affinity mask and any cgroup quota, minus one above four, as StrykerJS does; held to what the memory budget carries at about 512 MiB a worker; memory admission can still lower it at run time). The resolved count is in the modes line and the report diagnostics\n  --memory-budget-mib N Aggregate sampled RSS budget in MiB (1 MiB = 1048576 bytes); default host/container limit\n  --memory-reserve-mib N Reserved admission headroom in MiB (default 64)\n  --execution MODE   persistent (default: one reused controller; every mutant still runs in a fresh process) or fresh (a new controller per mutant, the reference for CI)\n  --isolation MODE   fresh-process (default) or fresh-thread (requires persistent)\n  --zygote            Fork Vitest mutant workers from one warm Node process; on by default for persistent runs on Linux with fresh-process isolation and the reference persistent adapter (explicit --zygote errors if those do not hold)\n  --zygote-precollect Fork a mutant's worker from a warm process that already collected its one test file; mutants evaluated at module load keep the ordinary zygote path. On by default when the zygote, test selection and the shared controller are active; explicit --zygote-precollect errors without the zygote or test selection\n  --rolling-lanes     Keep every lane slot busy and start the next mutant as soon as a lane's worker has exited, instead of waiting for the slowest lane of a batch. On by default with the shared controller; explicit --rolling-lanes errors without it\n  --no-zygote         Opt out of the zygote and use normal workers\n  --no-zygote-precollect Opt out of precollected templates\n  --no-rolling-lanes  Opt out of rolling lanes and run lanes in barrier batches\n  --no-shared-controller Use one Vitest controller per worker instead of the default shared controller\n  --test-selection    Collect baseline hits and select the tests that cover each mutant (default)\n  --test-selection-granularity MODE test (default: run only the covering tests of each hit file, as StrykerJS perTest does) or file (run every test of each hit file, the conservative reference)\n  --no-test-selection Run the whole suite for every mutant\n  --mutators FAMILIES Repeatable comma-separated union: arithmetic,array-declaration,arrow-function,assignment-operator,block-statement,boolean-literal,comparison-boundary,conditional-expression,equality-operator,logical-operator,method-expression,object-literal,optional-chaining,regex,string-literal,unary-operator,update-operator (default: all)\n  --order-seed N     Deterministically shuffle mutant execution order\n  --adapter FILE      Node adapter entry point override (an m2-runner.mjs beside m2-worker.ts runs natively)\n  --cache             Cache instrumentation; outcomes require --cache-inputs-complete\n  --cache-policy MODE  auto (default) learns whether outcome caching saves work; always validates/reuses eligible outcomes\n  --cache-inputs-complete Assert all nondeterministic/external inputs are declared\n  --cache-input FILE  Additional input file/directory (repeatable)\n  --cache-env NAME    Additional environment input (repeatable; values stay private)\n  --no-cache, --force Bypass all cache reads and writes\n  --list              Generate mutants as JSON without executing tests\n  --baseline-only     Run original sources without mutants\n  --original-baseline Run the uninstrumented suite before the instrumented baseline (default: only when the instrumented baseline fails)\nExit: 0 complete/no survivors; 1 survivors/no coverage; 2 incomplete/error.\nScore: (killed+timeout)/(killed+timeout+survived+no-coverage)*100, as StrykerJS; empty denominator => null. A timeout (the tests hang or run past the deadline) counts as detected and stays its own outcome; the cache never reuses it.\nInvalid/infrastructure-error/resource-exhausted/skipped are excluded and make a run incomplete.";

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
enum Execution {
    Fresh,
    Persistent,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
enum CachePolicy {
    #[default]
    Auto,
    Always,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Isolation {
    #[default]
    FreshProcess,
    FreshThread,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Options {
    root: PathBuf,
    config: PathBuf,
    sources: Vec<PathBuf>,
    report: Option<PathBuf>,
    deadlines: deadlines::Deadlines,
    adapter: PathBuf,
    list: bool,
    baseline_only: bool,
    /// `--original-baseline`: run the uninstrumented suite before the instrumented
    /// baseline instead of only when the instrumented one fails.
    #[serde(default)]
    original_baseline: bool,
    execution: Execution,
    #[serde(default)]
    isolation: Isolation,
    order_seed: Option<u64>,
    test_selection: bool,
    /// How finely baseline hits select tests (`--test-selection-granularity`).
    #[serde(default)]
    granularity: oximut_core::Granularity,
    cache: bool,
    cache_inputs_complete: bool,
    #[serde(default)]
    cache_policy: CachePolicy,
    no_cache: bool,
    cache_inputs: Vec<PathBuf>,
    cache_env: Vec<String>,
    /// The resolved count: an explicit `--workers N`, or the automatic rule's.
    workers: usize,
    /// How `workers` was chosen, for the summary and report diagnostics.
    #[serde(default)]
    workers_source: String,
    #[serde(default)]
    shared_controller: bool,
    /// Experimental: controllers serve mutant workers from a zygote.
    #[serde(default)]
    zygote: bool,
    /// Why the zygote is off when that is an observable choice or limit.
    #[serde(default)]
    zygote_off_reason: Option<String>,
    /// Experimental: fork each mutant's worker from a zygote that already
    /// collected the mutant's test file (requires `--zygote`).
    #[serde(default)]
    zygote_precollect: bool,
    /// Experimental: lane batches hold many more lanes than the width and the
    /// controller refills each slot as its lane finishes (requires the shared controller).
    #[serde(default)]
    rolling_lanes: bool,
    memory_budget_mib: Option<u64>,
    memory_reserve_mib: u64,
    #[serde(default)]
    mutators: BTreeSet<String>,
    /// How each mode was resolved, for the line printed at the start of a run.
    #[serde(default)]
    modes_summary: String,
}

impl Options {
    /// Whether mutants are planned as rolling lanes of the shared controller, whose
    /// deadlines start when the worker runs (see `deadlines::DEFAULT_LANE_CONSTANT_MS`).
    /// Jobs that end up on an ordinary worker anyway get the difference back.
    fn lanes_expected(&self) -> bool {
        self.shared_controller && self.rolling_lanes
    }
}

fn options() -> Result<Option<Options>, String> {
    parse_options(env::args().skip(1))
}

fn parse_options(args: impl Iterator<Item = String>) -> Result<Option<Options>, String> {
    parse_options_on(args, detect_platform())
}

/// What this machine offers the automatic modes: whether it can run the zygote
/// and the CPU and memory limits the automatic worker count follows.
fn detect_platform() -> modes::Platform {
    let (physical_memory_bytes, cgroup_memory_limit_bytes) = resources::host_memory();
    modes::Platform {
        zygote_platform: cfg!(any(target_os = "linux", target_os = "macos")),
        cpu_limit: resources::cpu_limit(),
        physical_memory_bytes,
        cgroup_memory_limit_bytes,
    }
}

/// `platform` is injected so the automatic modes can be exercised on any host.
fn parse_options_on(
    mut args: impl Iterator<Item = String>,
    platform: modes::Platform,
) -> Result<Option<Options>, String> {
    let mut root = env::current_dir().map_err(|e| e.to_string())?;
    let mut config = PathBuf::from("vitest.config.ts");
    let mut sources = vec![];
    let mut report = None;
    let mut timeout_ms: Option<u64> = None;
    let mut baseline_timeout_ms: Option<u64> = None;
    let mut timeout_factor = deadlines::DEFAULT_TIMEOUT_FACTOR;
    let mut timeout_constant_ms = deadlines::DEFAULT_TIMEOUT_CONSTANT_MS;
    let mut timeout_constant_given = false;
    let mut adapter =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages/vitest-adapter/m1-runner.mjs");
    let mut adapter_override = false;
    let mut execution_flag: Option<Execution> = None;
    let mut isolation = Isolation::default();
    let mut order_seed = None;
    let mut list = false;
    let mut baseline_only = false;
    let mut original_baseline = false;
    let mut test_selection = modes::Choice::Auto;
    let mut granularity = None;
    let mut cache = false;
    let mut cache_inputs_complete = false;
    let mut cache_policy = CachePolicy::Auto;
    let mut no_cache = false;
    let mut cache_inputs = vec![];
    let mut cache_env = vec![];
    let mut workers = modes::Workers::default();
    let mut no_shared_controller = false;
    let mut zygote = modes::Choice::Auto;
    let mut zygote_precollect = modes::Choice::Auto;
    let mut rolling_lanes = modes::Choice::Auto;
    let mut memory_budget_mib = None;
    let mut memory_reserve_mib = 64;
    let mut mutators = BTreeSet::new();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--help" | "-h" => {
                println!("{HELP}");
                return Ok(None);
            }
            "--version" | "-V" => {
                println!("oximut {}", env!("CARGO_PKG_VERSION"));
                return Ok(None);
            }
            "--list" => list = true,
            "--mutators" => {
                let value = args
                    .next()
                    .ok_or_else(|| "missing value for --mutators".to_string())?;
                for family in value.split(',') {
                    if family.is_empty() || !oximut_core::MUTATOR_FAMILIES.contains(&family) {
                        return Err(format!(
                            "unknown or empty mutator family {family:?}; expected {}",
                            oximut_core::MUTATOR_FAMILIES.join(", ")
                        ));
                    }
                    mutators.insert(family.to_string());
                }
            }
            "--no-shared-controller" => no_shared_controller = true,
            "--zygote" | "--no-zygote" => zygote.request("zygote", arg == "--zygote")?,
            "--zygote-precollect" | "--no-zygote-precollect" => {
                zygote_precollect.request("zygote-precollect", arg == "--zygote-precollect")?
            }
            "--rolling-lanes" | "--no-rolling-lanes" => {
                rolling_lanes.request("rolling-lanes", arg == "--rolling-lanes")?
            }
            "--baseline-only" => baseline_only = true,
            "--original-baseline" => original_baseline = true,
            "--test-selection" | "--no-test-selection" => {
                test_selection.request("test-selection", arg == "--test-selection")?
            }
            "--cache" => cache = true,
            "--cache-inputs-complete" => cache_inputs_complete = true,
            "--no-cache" | "--force" => no_cache = true,
            "--root"
            | "--config"
            | "--source"
            | "--report"
            | "--timeout-ms"
            | "--baseline-timeout-ms"
            | "--timeout-factor"
            | "--timeout-constant-ms"
            | "--adapter"
            | "--execution"
            | "--isolation"
            | "--order-seed"
            | "--cache-policy"
            | "--test-selection-granularity"
            | "--cache-input"
            | "--cache-env"
            | "--workers"
            | "--memory-budget-mib"
            | "--memory-reserve-mib" => {
                let value = args
                    .next()
                    .ok_or_else(|| format!("missing value for {arg}"))?;
                match arg.as_str() {
                    "--test-selection-granularity" => {
                        granularity = Some(match value.as_str() {
                            "file" => oximut_core::Granularity::File,
                            "test" => oximut_core::Granularity::Test,
                            _ => {
                                return Err(
                                    "--test-selection-granularity must be file or test".into()
                                );
                            }
                        });
                    }
                    "--cache-policy" => {
                        cache_policy = match value.as_str() {
                            "auto" => CachePolicy::Auto,
                            "always" => CachePolicy::Always,
                            _ => return Err("--cache-policy must be auto or always".into()),
                        };
                    }
                    "--workers" => workers = modes::Workers::parse(&value)?,
                    "--memory-budget-mib" => {
                        memory_budget_mib = Some(
                            value
                                .parse()
                                .map_err(|_| "--memory-budget-mib requires an integer in MiB")?,
                        )
                    }
                    "--memory-reserve-mib" => {
                        memory_reserve_mib = value
                            .parse()
                            .map_err(|_| "--memory-reserve-mib requires an integer in MiB")?
                    }
                    "--root" => root = value.into(),
                    "--cache-input" => cache_inputs.push(PathBuf::from(value)),
                    "--cache-env" => {
                        if value.is_empty() || value.contains('=') || value.contains('\0') {
                            return Err(
                                "--cache-env requires a valid environment variable name".into()
                            );
                        }
                        cache_env.push(value);
                    }
                    "--config" => config = value.into(),
                    "--source" => sources.push(PathBuf::from(value)),
                    "--report" => report = Some(PathBuf::from(value)),
                    "--adapter" => {
                        adapter = value.into();
                        adapter_override = true;
                    }
                    "--isolation" => {
                        isolation = match value.as_str() {
                            "fresh-process" => Isolation::FreshProcess,
                            "fresh-thread" => Isolation::FreshThread,
                            _ => {
                                return Err(
                                    "--isolation must be fresh-process or fresh-thread".into()
                                );
                            }
                        }
                    }
                    "--execution" => {
                        execution_flag = match value.as_str() {
                            "fresh" => Some(Execution::Fresh),
                            "persistent" => Some(Execution::Persistent),
                            _ => return Err("--execution must be fresh or persistent".into()),
                        }
                    }
                    "--order-seed" => {
                        order_seed = Some(
                            value
                                .parse()
                                .map_err(|_| "--order-seed must be an unsigned integer")?,
                        )
                    }
                    "--timeout-ms" => {
                        timeout_ms = Some(
                            value
                                .parse()
                                .map_err(|_| "--timeout-ms must be a positive integer")?,
                        )
                    }
                    "--baseline-timeout-ms" => {
                        baseline_timeout_ms = Some(
                            value
                                .parse()
                                .map_err(|_| "--baseline-timeout-ms must be a positive integer")?,
                        )
                    }
                    "--timeout-constant-ms" => {
                        timeout_constant_given = true;
                        timeout_constant_ms = value
                            .parse()
                            .map_err(|_| "--timeout-constant-ms must be a non-negative integer")?
                    }
                    _ => {
                        timeout_factor = value
                            .parse()
                            .map_err(|_| "--timeout-factor must be a number")?
                    }
                }
            }
            _ => return Err(format!("unknown option {arg}\n{HELP}")),
        }
    }
    // Without --execution, a custom adapter keeps the fresh protocol; the
    // reference adapter (the launcher's default) runs persistent.
    let execution = execution_flag.unwrap_or_else(|| {
        modes::default_execution(
            !adapter_override
                || adapter
                    .canonicalize()
                    .is_ok_and(|adapter| coordinator::native_worker(&adapter).is_some()),
        )
    });
    if isolation == Isolation::FreshThread && execution != Execution::Persistent {
        return Err("--isolation fresh-thread requires --execution persistent".into());
    }
    if execution == Execution::Persistent && !adapter_override {
        adapter = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../packages/vitest-adapter/m2-runner.mjs");
    }
    if memory_budget_mib == Some(0)
        || memory_budget_mib.is_some_and(|n| n > u64::MAX / resources::MIB)
        || memory_reserve_mib > u64::MAX / resources::MIB
    {
        return Err(
            "memory settings require representable integer MiB; budget must be positive".into(),
        );
    }
    if memory_budget_mib.is_some_and(|n| memory_reserve_mib >= n) {
        return Err("--memory-reserve-mib must be smaller than --memory-budget-mib".into());
    }
    let max = deadlines::MAX_TIMEOUT_MS;
    if timeout_ms.is_some_and(|ms| !(1..=max).contains(&ms)) {
        return Err(format!("--timeout-ms must be 1..{max}"));
    }
    if baseline_timeout_ms.is_some_and(|ms| !(1..=max).contains(&ms)) {
        return Err(format!("--baseline-timeout-ms must be 1..{max}"));
    }
    if timeout_constant_ms > max {
        return Err(format!("--timeout-constant-ms must be 0..{max}"));
    }
    if !(timeout_factor.is_finite()
        && (1.0..=deadlines::MAX_TIMEOUT_FACTOR).contains(&timeout_factor))
    {
        return Err(format!(
            "--timeout-factor must be 1..{}",
            deadlines::MAX_TIMEOUT_FACTOR
        ));
    }
    let deadlines = deadlines::Deadlines {
        fixed_ms: timeout_ms,
        baseline_ms: baseline_timeout_ms
            .or(timeout_ms)
            .unwrap_or(deadlines::DEFAULT_BASELINE_TIMEOUT_MS),
        factor: timeout_factor,
        // An explicit constant is the user's for every job; otherwise lanes get the
        // smaller default (docs/deadlines.md).
        lane_constant_ms: if timeout_constant_given {
            timeout_constant_ms
        } else {
            deadlines::DEFAULT_LANE_CONSTANT_MS.min(timeout_constant_ms)
        },
        constant_ms: timeout_constant_ms,
        lane_cpu_constant_ms: (!timeout_constant_given && timeout_ms.is_none())
            .then_some(deadlines::DEFAULT_LANE_CPU_CONSTANT_MS),
    };
    if list && baseline_only {
        return Err("--list and --baseline-only cannot be combined".into());
    }
    if sources.is_empty() && !baseline_only {
        return Err("at least one --source is required".into());
    }
    root = root.canonicalize().map_err(|e| format!("root: {e}"))?;
    if !root.is_dir() {
        return Err("root must be a directory".into());
    }
    let mut unique = BTreeSet::new();
    for source in sources {
        let source = root
            .join(source)
            .canonicalize()
            .map_err(|e| format!("source: {e}"))?;
        if !source.starts_with(&root) {
            return Err(format!("source {} is outside root", source.display()));
        }
        if !source.is_file() {
            return Err(format!("source {} is not a file", source.display()));
        }
        unique.insert(source);
    }
    if !list {
        config = root
            .join(config)
            .canonicalize()
            .map_err(|e| format!("config: {e}"))?;
        adapter = adapter
            .canonicalize()
            .map_err(|e| format!("adapter: {e}"))?;
    }
    // Use the same resolved adapter as backend selection, including symlinks.
    if isolation == Isolation::FreshThread {
        let canonical_adapter = adapter
            .canonicalize()
            .map_err(|e| format!("adapter: {e}"))?;
        if coordinator::native_worker(&canonical_adapter).is_none() {
            return Err("--isolation fresh-thread requires the reference persistent adapter (m2-runner.mjs beside m2-worker.ts)".into());
        }
    }
    let modes = modes::resolve(
        &modes::Requested {
            execution: execution_flag,
            isolation,
            workers,
            memory_budget_mib,
            memory_reserve_mib,
            no_shared_controller,
            test_selection,
            granularity,
            zygote,
            zygote_precollect,
            rolling_lanes,
        },
        &modes::Host {
            platform,
            reference_adapter: adapter
                .canonicalize()
                .map(|adapter| coordinator::native_worker(&adapter).is_some())
                .map_err(|e| format!("adapter: {e}")),
        },
    )?;
    if let Some(path) = &report
        && path != Path::new("-")
        && let Ok(target) = path.canonicalize()
    {
        if unique.contains(&target) || target == config || target == adapter {
            return Err("report path would overwrite a source, config, or adapter file".into());
        }
        if target.starts_with(&root)
            && matches!(
                target.extension().and_then(|ext| ext.to_str()),
                Some("js" | "jsx" | "ts" | "tsx" | "mjs" | "mts" | "cjs" | "cts")
            )
        {
            return Err("report path would overwrite a project source file".into());
        }
    }
    Ok(Some(Options {
        root,
        config,
        sources: unique.into_iter().collect(),
        report,
        deadlines,
        adapter,
        list,
        baseline_only,
        original_baseline,
        execution: modes.execution,
        isolation,
        order_seed,
        test_selection: modes.test_selection,
        granularity: modes.granularity,
        cache,
        cache_inputs_complete,
        cache_policy,
        no_cache,
        cache_inputs,
        cache_env,
        workers: modes.workers,
        workers_source: modes.workers_source,
        shared_controller: modes.shared_controller,
        zygote: modes.zygote,
        zygote_off_reason: modes.zygote_off_reason,
        zygote_precollect: modes.zygote_precollect,
        rolling_lanes: modes.rolling_lanes,
        modes_summary: modes.summary,
        memory_budget_mib,
        memory_reserve_mib,
        mutators,
    }))
}

fn infrastructure(request: &Request, error: impl Into<String>) -> Response {
    Response {
        lanes: None,
        protocol: PROTOCOL,
        run_id: request.run_id.clone(),
        job_id: request.job_id.clone(),
        generation: request.generation,
        outcome: TestOutcome::InfrastructureError,
        tests: Tests::default(),
        errors: vec![error.into()],
        coverage: None,
        coverage_file: None,
        coverage_maps: None,
        resident: None,
        file_timings: None,
        timeout_kind: None,
    }
}

#[cfg(any(target_os = "linux", target_os = "android"))]
fn enable_subreaper() -> Result<(), String> {
    if unsafe { libc::prctl(libc::PR_SET_CHILD_SUBREAPER, 1, 0, 0, 0) } != 0 {
        return Err(format!(
            "could not enable descendant cleanup: {}",
            std::io::Error::last_os_error()
        ));
    }
    Ok(())
}
/// macOS has no child subreaper. Ownership is emulated: supervised children get
/// their own process group (registered via `processes::register_group`) and
/// `processes::identity` attributes orphans left in an owned group to this
/// process. See `processes::mac`.
#[cfg(target_os = "macos")]
fn enable_subreaper() -> Result<(), String> {
    Ok(())
}
#[cfg(not(any(target_os = "linux", target_os = "android", target_os = "macos")))]
fn enable_subreaper() -> Result<(), String> {
    Err("M1 execution requires Linux, Android or macOS process-tree cleanup support".into())
}

#[cfg(any(target_os = "linux", target_os = "android", target_os = "macos"))]
fn process_identity(pid: u32) -> Option<(u32, u64)> {
    processes::identity(pid).ok().flatten()
}

#[cfg(any(target_os = "linux", target_os = "android", target_os = "macos"))]
fn still_owned(pid: u32, start: u64) -> bool {
    process_identity(pid).is_some_and(|(_, actual_start)| actual_start == start)
}
#[cfg(not(any(target_os = "linux", target_os = "android", target_os = "macos")))]
fn still_owned(_: u32, _: u64) -> bool {
    false
}

#[cfg(any(target_os = "linux", target_os = "android", target_os = "macos"))]
fn descendants(parent: u32) -> BTreeMap<u32, u64> {
    // Cleanup always discovers afresh and retains its best-effort handling of
    // unrelated unreadable stat files. Accounting uses the strict reader.
    processes::ProcessTable::read_for_cleanup().descendants(parent)
}
#[cfg(not(any(target_os = "linux", target_os = "android", target_os = "macos")))]
fn descendants(_: u32) -> BTreeMap<u32, u64> {
    BTreeMap::new()
}

/// Periodic ownership snapshots of this subreaper's tree walk its `children`
/// links instead of reading every host process. Any failure, or a kernel
/// without those links, falls back to broad discovery. Termination and
/// shutdown verification always use broad discovery.
#[cfg(any(target_os = "linux", target_os = "android", target_os = "macos"))]
fn owned_snapshot() -> BTreeMap<u32, u64> {
    let root = std::process::id();
    match processes::ProcessTable::read_tree(root) {
        Ok(Some(table)) => table.descendants(root),
        _ => descendants(root),
    }
}
#[cfg(not(any(target_os = "linux", target_os = "android", target_os = "macos")))]
fn owned_snapshot() -> BTreeMap<u32, u64> {
    BTreeMap::new()
}

fn terminate(child: &mut std::process::Child, owned: &BTreeMap<u32, u64>) {
    #[cfg(unix)]
    unsafe {
        for (&pid, &start) in owned {
            if still_owned(pid, start) {
                libc::kill(pid as i32, libc::SIGKILL);
            }
        }
        // The direct child has not been reaped while running, so its PID cannot
        // be reused. After exit, avoid signaling a potentially reused group ID.
        if child.try_wait().ok().flatten().is_none() {
            libc::kill(-(child.id() as i32), libc::SIGKILL);
        }
    }
    let _ = child.kill();
    let _ = child.wait();
    // Without a subreaper (macOS) owned descendants are not our children: launchd
    // reaps them, so wait until they are gone instead of for `waitpid`.
    #[cfg(target_os = "macos")]
    {
        let deadline = Instant::now() + Duration::from_millis(500);
        loop {
            let mut pending = vec![];
            for (&pid, &start) in owned {
                if still_owned(pid, start) {
                    // Reaps a zombie that is our child; a plain descendant is not.
                    unsafe { libc::waitpid(pid as i32, std::ptr::null_mut(), libc::WNOHANG) };
                    if still_owned(pid, start) {
                        pending.push((pid, start));
                    }
                }
            }
            if pending.is_empty() || Instant::now() >= deadline {
                break;
            }
            wait::any_exit_owned(pending, deadline, Duration::from_millis(5), true);
        }
    }
    #[cfg(any(target_os = "linux", target_os = "android"))]
    {
        let deadline = Instant::now() + Duration::from_millis(500);
        loop {
            let mut pending = vec![];
            for (&pid, &start) in owned {
                if still_owned(pid, start)
                    && unsafe { libc::waitpid(pid as i32, std::ptr::null_mut(), libc::WNOHANG) }
                        == 0
                {
                    pending.push(pid);
                }
            }
            if pending.is_empty() || Instant::now() >= deadline {
                break;
            }
            // Pending processes are running children: wake when one exits.
            wait::any_exit(pending, deadline, Duration::from_millis(5), true);
        }
    }
}

/// The directory a slot's processes keep temporary files in. The scheduler owns
/// it and removes it once they are gone, also when it had to kill them.
const TEMP_DIR: &str = "OXIMUT_TEMP_DIR";

fn temporary_root() -> PathBuf {
    env::var_os(TEMP_DIR).map_or_else(env::temp_dir, PathBuf::from)
}

fn temporary_directory() -> std::io::Result<tempfile::TempDir> {
    tempfile::tempdir_in(temporary_root())
}

fn invoke(options: &Options, request: &Request) -> Response {
    let result = (|| -> Result<Response, String> {
        let dir = temporary_directory().map_err(|e| e.to_string())?;
        let request_path = dir.path().join("request.json");
        let response_path = dir.path().join("response.json");
        fs::write(
            &request_path,
            serde_json::to_vec(request).map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;
        let mut command = Command::new("node");
        command
            .arg(&options.adapter)
            .arg(&request_path)
            .arg(&response_path)
            .current_dir(&options.root)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .env("OXIMUT_BUDGETED", "1")
            .env("RAYON_NUM_THREADS", "1")
            .env("UV_THREADPOOL_SIZE", "1");
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            command.process_group(0);
        }
        let mut child = command
            .spawn()
            .map_err(|e| format!("could not start Node adapter: {e}"))?;
        processes::register_group(child.id());
        let started = Instant::now();
        let limit = Duration::from_millis(request.deadline_ms + 5_000);
        let mut owned = BTreeMap::new();
        let mut last_snapshot = Instant::now() - Duration::from_secs(1);
        let status = loop {
            if last_snapshot.elapsed() >= Duration::from_millis(50) {
                owned.extend(owned_snapshot());
                owned.remove(&child.id());
                last_snapshot = Instant::now();
            }
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) => {}
                Err(error) => {
                    // Termination always starts from a fresh broad discovery.
                    owned.extend(descendants(std::process::id()));
                    owned.remove(&child.id());
                    terminate(&mut child, &owned);
                    return Err(format!("adapter wait failed: {error}"));
                }
            }
            if started.elapsed() > limit {
                owned.extend(descendants(std::process::id()));
                owned.remove(&child.id());
                terminate(&mut child, &owned);
                return Err("adapter exceeded controller deadline and was terminated".into());
            }
            // Wake on the adapter's exit, or for the next ownership snapshot.
            let until = (last_snapshot + Duration::from_millis(50)).min(started + limit);
            wait::any_exit([child.id()], until, Duration::from_millis(10), true);
        };
        owned.extend(descendants(std::process::id()));
        owned.remove(&child.id());
        if !status.success() {
            terminate(&mut child, &owned);
            return Err(format!("adapter process exited unsuccessfully: {status}"));
        }
        let live: BTreeMap<_, _> = owned
            .into_iter()
            .filter(|&(pid, start)| still_owned(pid, start))
            .collect();
        if !live.is_empty() {
            terminate(&mut child, &live);
            return Err("adapter exited leaving owned descendant processes".into());
        }
        let metadata =
            fs::metadata(&response_path).map_err(|e| format!("missing adapter response: {e}"))?;
        if metadata.len() > 1_048_576 {
            return Err("adapter response exceeds 1 MiB limit".into());
        }
        let response: Response =
            serde_json::from_slice(&fs::read(&response_path).map_err(|e| e.to_string())?)
                .map_err(|e| format!("malformed adapter response: {e}"))?;
        response.validate(request)?;
        Ok(response)
    })();
    result.unwrap_or_else(|error| infrastructure(request, error))
}

// SplitMix64 supplies a stable shuffle independent of library/platform versions.
fn shuffle<T>(items: &mut [T], mut state: u64) {
    for index in (1..items.len()).rev() {
        state = state.wrapping_add(0x9e3779b97f4a7c15);
        let mut value = state;
        value = (value ^ (value >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        value = (value ^ (value >> 27)).wrapping_mul(0x94d049bb133111eb);
        value ^= value >> 31;
        items.swap(index, (value % (index as u64 + 1)) as usize);
    }
}

/// Responses from an adapter or a scheduler worker are at most 1 MiB.
const RESPONSE_LIMIT: usize = 1_048_576;

fn read_response(path: &Path, request: &Request) -> Result<Response, String> {
    let file = fs::File::open(path).map_err(|e| format!("missing adapter response: {e}"))?;
    let mut bytes = Vec::new();
    file.take(RESPONSE_LIMIT as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    parse_response(&bytes, request)
}

fn parse_response(bytes: &[u8], request: &Request) -> Result<Response, String> {
    if bytes.len() > RESPONSE_LIMIT {
        return Err("adapter response exceeds 1 MiB limit".into());
    }
    let response: Response =
        serde_json::from_slice(bytes).map_err(|e| format!("malformed adapter response: {e}"))?;
    response.validate(request)?;
    Ok(response)
}

struct Session {
    directory: tempfile::TempDir,
    child: std::process::Child,
    sequence: u64,
    owned: BTreeMap<u32, u64>,
    finished: bool,
}

impl Session {
    fn start(options: &Options) -> Result<Self, String> {
        let directory = temporary_directory().map_err(|e| e.to_string())?;
        let mut command = Command::new("node");
        command
            .arg(&options.adapter)
            .arg(directory.path())
            .current_dir(&options.root)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .env("OXIMUT_BUDGETED", "1")
            .env("RAYON_NUM_THREADS", "1")
            .env("UV_THREADPOOL_SIZE", "1");
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            command.process_group(0);
        }
        let child = command
            .spawn()
            .map_err(|e| format!("could not start Node adapter: {e}"))?;
        processes::register_group(child.id());
        Ok(Self {
            directory,
            child,
            sequence: 0,
            owned: BTreeMap::new(),
            finished: false,
        })
    }

    fn snapshot(&mut self) {
        self.owned.extend(descendants(std::process::id()));
        self.owned.remove(&self.child.id());
    }

    fn invoke(&mut self, request: &Request) -> Result<Response, String> {
        let bytes = serde_json::to_vec(request).map_err(|e| e.to_string())?;
        if bytes.len() > 8 * 1024 * 1024 {
            return Err("adapter request exceeds 8 MiB limit".into());
        }
        let request_path = self
            .directory
            .path()
            .join(format!("request-{}.json", self.sequence));
        let response_path = self
            .directory
            .path()
            .join(format!("response-{}.json", self.sequence));
        self.sequence += 1;
        let mut temporary =
            tempfile::NamedTempFile::new_in(self.directory.path()).map_err(|e| e.to_string())?;
        temporary.write_all(&bytes).map_err(|e| e.to_string())?;
        temporary
            .persist(&request_path)
            .map_err(|e| e.to_string())?;
        // The adapter bounds its retry within the original job deadline.
        let deadline = Instant::now() + Duration::from_millis(request.deadline_ms + 10_000);
        let mut last_snapshot = Instant::now() - Duration::from_secs(1);
        loop {
            if last_snapshot.elapsed() >= Duration::from_millis(50) {
                self.owned.extend(owned_snapshot());
                self.owned.remove(&self.child.id());
                last_snapshot = Instant::now();
            }
            if response_path.exists() {
                let response = read_response(&response_path, request)?;
                let _ = fs::remove_file(&response_path);
                let _ = fs::remove_file(&request_path);
                return Ok(response);
            }
            if let Some(status) = self
                .child
                .try_wait()
                .map_err(|e| format!("adapter wait failed: {e}"))?
            {
                return Err(format!(
                    "persistent adapter exited before response: {status}"
                ));
            }
            if Instant::now() >= deadline {
                return Err("persistent adapter exceeded controller deadline".into());
            }
            thread::sleep(Duration::from_millis(10));
        }
    }
}

impl Session {
    fn finish(&mut self) -> Result<(), String> {
        if self.finished {
            return Ok(());
        }
        fs::write(self.directory.path().join("stop"), b"").map_err(|e| e.to_string())?;
        let deadline = Instant::now() + Duration::from_secs(5);
        let result = loop {
            self.snapshot();
            match self.child.try_wait() {
                Ok(Some(status)) if !status.success() => {
                    break Err(format!("persistent adapter shutdown failed: {status}"));
                }
                Ok(Some(_)) => {
                    self.snapshot();
                    if self
                        .owned
                        .iter()
                        .any(|(&pid, &start)| still_owned(pid, start))
                    {
                        break Err("persistent adapter shutdown left owned descendants".into());
                    }
                    break Ok(());
                }
                Err(e) => break Err(format!("persistent adapter shutdown wait failed: {e}")),
                _ => {}
            }
            if Instant::now() >= deadline {
                break Err("persistent adapter shutdown exceeded deadline".into());
            }
            // Wake on exit, or for the next ownership snapshot.
            wait::any_exit(
                [self.child.id()],
                (Instant::now() + Duration::from_millis(10)).min(deadline),
                Duration::from_millis(10),
                true,
            );
        };
        self.snapshot();
        terminate(&mut self.child, &self.owned);
        self.finished = true;
        result
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.finish();
    }
}

/// A slot's persistent execution: the native coordinator for the reference
/// adapter, or the file-protocol relay for any other adapter.
enum Backend {
    Native(Box<coordinator::Coordinator>),
    Relay(Session),
}

impl Backend {
    fn finish(&mut self) -> Result<(), String> {
        match self {
            Backend::Native(coordinator) => coordinator.finish(),
            Backend::Relay(session) => session.finish(),
        }
    }

    /// Distinct controller reuse decisions observed by this slot.
    fn reuse_modes(&self) -> BTreeSet<String> {
        match self {
            Backend::Native(coordinator) => coordinator.reuse_modes.clone(),
            Backend::Relay(session) => {
                let mut modes = BTreeSet::new();
                if let Ok(bytes) = fs::read(session.directory.path().join("events.jsonl")) {
                    for line in bytes.split(|byte| *byte == b'\n') {
                        if let Ok(event) = serde_json::from_slice::<serde_json::Value>(line)
                            && let Some(mode) = event.get("reuse").and_then(|value| value.as_str())
                        {
                            modes.insert(mode.to_owned());
                        }
                    }
                }
                modes
            }
        }
    }
}

fn execute_local(options: &Options, request: &Request, backend: &mut Option<Backend>) -> Response {
    if options.execution == Execution::Fresh {
        return invoke(options, request);
    }
    if backend.is_none() {
        *backend = Some(match coordinator::native_worker(&options.adapter) {
            Some(worker) => Backend::Native(Box::new(coordinator::Coordinator::new(worker))),
            None => match Session::start(options) {
                Ok(started) => Backend::Relay(started),
                Err(error) => return infrastructure(request, error),
            },
        });
    }
    match backend.as_mut().expect("backend initialized") {
        Backend::Native(coordinator) => coordinator.run(options, request),
        Backend::Relay(session) => match session.invoke(request) {
            Ok(response) => response,
            Err(error) => {
                // Never accept another job on a session with untrusted protocol state.
                *backend = None;
                infrastructure(request, error)
            }
        },
    }
}

/// The adapter rejects requests above 8 MiB. Groups are planned within 7/8 of
/// that, keeping headroom for identities, paths, deadlines and selections.
const REQUEST_LIMIT: usize = 8 * 1024 * 1024;
const REQUEST_HEADROOM: usize = REQUEST_LIMIT / 8;

/// The hard limit matching a planning budget: exactly 8 MiB in production.
fn request_limit(budget: usize) -> usize {
    budget.saturating_add(budget / 7)
}

fn request_budget() -> usize {
    // Debug builds accept a smaller budget so tests can exercise grouping.
    #[cfg(debug_assertions)]
    if let Some(budget) = env::var("OXIMUT_DEBUG_REQUEST_BUDGET")
        .ok()
        .and_then(|value| value.parse().ok())
    {
        return budget;
    }
    REQUEST_LIMIT - REQUEST_HEADROOM
}

fn encoded_len<T: serde::Serialize + ?Sized>(value: &T) -> usize {
    serde_json::to_vec(value).map_or(usize::MAX, |bytes| bytes.len())
}

/// A lane's mutation that is just a reference to the module its batch holds
/// resident for that file: an empty `code` and a null `map`, which no real
/// mutation can have (the adapter requires an object source map).
fn resident_reference(mutation: &Mutation) -> Mutation {
    Mutation {
        id: mutation.id.clone(),
        file: mutation.file.clone(),
        code: "".into(),
        map: serde_json::Value::Null.into(),
    }
}

fn is_resident_reference(mutation: &Mutation) -> bool {
    mutation.code.is_empty() && mutation.map.is_null()
}

/// Shared lanes require every lane's mutation to be the resident module of its
/// file, so such a mutation travels as a reference instead of a second copy.
fn lane_mutation_matches_resident(mutation: &Mutation, resident: &[Mutation]) -> bool {
    resident
        .iter()
        .find(|module| module.file == mutation.file)
        .is_some_and(|module| module.code == mutation.code && module.map == mutation.map)
}

/// Omit lane copies only when every lane retains the batch's resident Arc.
/// Lane mutations equal to the resident module of their file become
/// references. The caller must use a wire encoding that restores these.
fn without_duplicate_lane_residents(request: &Request) -> Option<Request> {
    let set = request.resident.as_ref()?;
    let lanes = request.lanes.as_ref()?;
    if set.is_empty()
        || lanes.is_empty()
        || !lanes
            .iter()
            .all(|lane| lane.resident.as_ref().is_some_and(|r| Arc::ptr_eq(r, set)))
    {
        return None;
    }
    let mut wire = request.clone();
    for lane in wire.lanes.iter_mut().flatten() {
        lane.resident = None;
        if let Some(mutation) = &lane.mutation
            && lane_mutation_matches_resident(mutation, set)
        {
            lane.mutation = Some(resident_reference(mutation));
        }
    }
    Some(wire)
}

/// Index references only. Path component order can differ from string order
/// (e.g. src/a/b.ts and src/a.ts), and requests retain the original order.
fn probe_lookup(probes: &[Mutation]) -> impl Fn(&Mutation) -> bool + '_ {
    let mut by_file: Vec<_> = probes.iter().collect();
    by_file.sort_unstable_by_key(|probe| &probe.file);
    move |module| {
        let start = by_file.partition_point(|probe| probe.file < module.file);
        by_file[start..]
            .iter()
            .take_while(|probe| probe.file == module.file)
            .any(|probe| probe.code == module.code && probe.map == module.map)
    }
}

/// Partition switched modules into groups validated and served together. A
/// mutant request carries its group plus another copy of the active module, so
/// a multi-module group must fit `group + largest member`. A lone module is
/// served through `mutation` alone and needs no resident copy.
fn plan_groups(modules: Vec<Mutation>, budget: usize) -> Vec<Vec<Mutation>> {
    let mut groups: Vec<(usize, usize, Vec<Mutation>)> = vec![];
    for module in modules {
        let size = encoded_len(&module);
        match groups.last_mut() {
            Some((total, largest, members))
                if total
                    .saturating_add(size)
                    .saturating_add((*largest).max(size))
                    <= budget =>
            {
                *total += size;
                *largest = (*largest).max(size);
                members.push(module);
            }
            _ => groups.push((size, size, vec![module])),
        }
    }
    groups.into_iter().map(|(_, _, members)| members).collect()
}

/// The largest coverage file the CLI reads: well beyond any suite's inventory and
/// hit runs, bounded so an adapter cannot make the CLI read without end.
const COVERAGE_FILE_LIMIT: u64 = 512 * 1024 * 1024;
/// A report spells out hit lists as test ids while they stay under this many ids.
const REPORT_EXPLICIT_TEST_IDS: u64 = 250_000;

/// The largest set of transforms whose source maps go to a file. Node must hold the
/// file in one string, and the adapter refuses a larger one (`MAX_COVERAGE_MAPS_BYTES`).
const COVERAGE_MAPS_LIMIT: usize = 256 * 1024 * 1024;
const COVERAGE_MAPS_FILE: &str = "source-maps.json";

/// Writes the source maps of `probes` to the run's private directory, in their order.
fn write_coverage_maps(directory: &Path, probes: &[Mutation]) -> std::io::Result<()> {
    use std::os::unix::fs::OpenOptionsExt;
    #[derive(serde::Serialize)]
    struct Entry<'a> {
        file: &'a str,
        map: &'a serde_json::Value,
    }
    let entries: Vec<_> = probes
        .iter()
        .map(|probe| Entry {
            file: &probe.file,
            map: &probe.map,
        })
        .collect();
    let file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(directory.join(COVERAGE_MAPS_FILE))?;
    let mut writer = std::io::BufWriter::new(file);
    serde_json::to_writer(&mut writer, &entries)?;
    writer.flush()
}

/// Reads the coverage an adapter wrote, by name, into the run's private directory.
/// The name is a plain file name; the file must be a regular file (never a link)
/// owned by whoever owns the directory and writable by no one else.
fn load_coverage_file(directory: &Path, name: &str) -> Result<Coverage, String> {
    use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
    let invalid = |why: &str| format!("invalid-coverage-file: {why}");
    if !oximut_core::is_plain_file_name(name) {
        return Err(invalid("not a plain file name"));
    }
    let owner = fs::metadata(directory)
        .map_err(|e| invalid(&e.to_string()))?
        .uid();
    // No symlink may stand in for the file, and a FIFO must not block the open.
    let file = fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(directory.join(name))
        .map_err(|e| invalid(&e.to_string()))?;
    let metadata = file.metadata().map_err(|e| invalid(&e.to_string()))?;
    if !metadata.is_file() || metadata.uid() != owner || metadata.mode() & 0o022 != 0 {
        return Err(invalid("not a private regular file"));
    }
    if metadata.len() > COVERAGE_FILE_LIMIT {
        return Err(COVERAGE_TOO_LARGE.into());
    }
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    file.take(COVERAGE_FILE_LIMIT + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| invalid(&e.to_string()))?;
    if bytes.len() as u64 > COVERAGE_FILE_LIMIT {
        return Err(COVERAGE_TOO_LARGE.into());
    }
    serde_json::from_slice(&bytes).map_err(|e| invalid(&format!("malformed: {e}")))
}

fn validate_coverage(
    coverage: &Coverage,
    inventory: &[String],
    root: &Path,
    tests: &Tests,
) -> Result<(), String> {
    let ids: BTreeSet<_> = coverage.tests.iter().map(|test| &test.id).collect();
    let hits: BTreeSet<_> = coverage.hits.iter().map(|hit| &hit.mutant_id).collect();
    let expected: BTreeSet<_> = inventory.iter().collect();
    if ids.len() != coverage.tests.len()
        || ids.iter().any(|id| id.is_empty())
        || coverage.tests.len() as u64 != tests.passed + tests.failed + tests.skipped
        || hits.len() != coverage.hits.len()
        || inventory.len() != expected.len()
        || hits != expected
        || coverage.hits.iter().any(|hit| {
            let unique: BTreeSet<_> = hit.tests.iter().collect();
            unique.len() != hit.tests.len() || hit.tests.iter().any(|id| !ids.contains(id))
        })
        || coverage
            .tests
            .iter()
            .map(|test| test.file.as_str())
            .collect::<BTreeSet<_>>()
            .into_iter()
            // Once per file, however many tests it holds.
            .any(|file| {
                let file = Path::new(file);
                !file.is_absolute()
                    || !file.starts_with(root)
                    || file.canonicalize().ok().as_deref() != Some(file)
            })
    {
        return Err("invalid-coverage-inventory".into());
    }
    Ok(())
}

fn selection_for(
    baseline: &Response,
    selector: Option<&CoverageSelector<'_>>,
    mutant: &Mutant,
    granularity: oximut_core::Granularity,
) -> Option<oximut_core::Selection> {
    selector.map(|selector| {
        let mut selected = selector.select(&mutant.id, granularity);
        let total = baseline.tests.passed + baseline.tests.failed + baseline.tests.skipped;
        selected.total_tests = total;
        if selected.mode == "full" {
            selected.selected_tests = total;
            selected.expected_skipped = baseline.tests.skipped;
        }
        selected
    })
}

fn reusable_result<'a>(
    indexed: &BTreeMap<&str, &'a MutantResult>,
    mutant: &Mutant,
    selection: &Option<oximut_core::Selection>,
    baseline_ok: bool,
) -> Option<&'a MutantResult> {
    let previous = indexed.get(mutant.id.as_str()).copied()?;
    let no_coverage = baseline_ok
        && selection
            .as_ref()
            .is_some_and(|selected| selected.mode == "none");
    (&previous.selection == selection && (previous.outcome != Outcome::NoCoverage || no_coverage))
        .then_some(previous)
}

struct RetryEvidence {
    diagnostics: Vec<String>,
    resources: serde_json::Value,
    profiles: Vec<oximut_core::FingerprintProfile>,
    runner_hash_ms: u64,
}

enum Attempt {
    Complete(u8),
    Retry(RetryEvidence),
}

fn run(options: Options) -> Result<u8, String> {
    if !options.list {
        eprintln!("oximut: {}", options.modes_summary);
    }
    match run_attempt(&options, None)? {
        Attempt::Complete(code) => Ok(code),
        Attempt::Retry(evidence) => match run_attempt(&options, Some(evidence))? {
            Attempt::Complete(code) => Ok(code),
            Attempt::Retry(_) => unreachable!("the fresh retry cannot request another attempt"),
        },
    }
}

/// Hash of the exact bytes generated from, in the same path form as mutant `file`.
fn source_binding(path: &Path, source: &str, mutants: usize) -> SourceBinding {
    use sha2::{Digest, Sha256};
    SourceBinding {
        file: path.to_string_lossy().into_owned(),
        sha256: Sha256::digest(source.as_bytes())
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect(),
        mutants,
    }
}

fn mutator_selection(requested: &BTreeSet<String>) -> MutatorSelection {
    if requested.is_empty() {
        MutatorSelection {
            selection: "all",
            families: oximut_core::MUTATOR_FAMILIES.map(String::from).to_vec(),
        }
    } else {
        MutatorSelection {
            selection: "subset",
            families: requested.iter().cloned().collect(),
        }
    }
}

fn run_attempt(options: &Options, previous: Option<RetryEvidence>) -> Result<Attempt, String> {
    let preparation_started = Instant::now();
    let mut phase_wall_ms = BTreeMap::new();
    let mut disabled_validation_runs = Vec::new();
    let mut cache = cache::Cache::new(options);
    let mut mutants: Vec<Mutant> = vec![];
    let retry = previous.is_some();
    let (mut diagnostics, previous_resources, previous_profiles, previous_runner_hash_ms) =
        match previous {
            Some(evidence) => (
                evidence.diagnostics,
                Some(evidence.resources),
                evidence.profiles,
                evidence.runner_hash_ms,
            ),
            None => (Vec::new(), None, Vec::new(), 0),
        };
    let mut resident = vec![];
    let mut probe_transforms = vec![];
    // Files that cannot carry probes. Their mutants run the full suite and the
    // inventory the baseline must attribute excludes them; one such file never
    // widens selection for any other file's mutants.
    let mut unprobed: BTreeMap<String, String> = BTreeMap::new();
    let mut inventory = vec![];
    let mut sources = Vec::new();
    for path in &options.sources {
        let source = fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let identity = path
            .strip_prefix(&options.root)
            .map_err(|e| e.to_string())?
            .to_string_lossy();
        let (generated, probe) = cache.artifact(options, &identity, path, &source)?;
        match probe {
            Some(Err(reason)) => {
                if !generated.mutants.is_empty() {
                    diagnostics.push(format!(
                        "{}: test selection falls back to the full suite for this file's {} mutants: {reason}",
                        path.display(),
                        generated.mutants.len()
                    ));
                }
                for mutant in &generated.mutants {
                    unprobed.insert(mutant.id.clone(), format!("{identity}: {reason}"));
                }
            }
            probe => {
                inventory.extend(generated.mutants.iter().map(|mutant| mutant.id.clone()));
                if let Some(Ok(probe)) = probe {
                    probe_transforms.push(probe);
                }
            }
        }
        if options.execution == Execution::Persistent
            && !generated
                .diagnostics
                .iter()
                .any(|d| d.contains("switching fallback"))
        {
            if let Some(first) = generated.mutants.first() {
                // All mutants of a switched file share this module.
                resident.push(Mutation {
                    id: "__oximut_resident__".into(),
                    file: first.file.clone(),
                    code: first.code.clone(),
                    map: first.map.clone(),
                });
            } else if !options.mutators.is_empty()
                && !oximut_instrument::generate(&identity, path, &source, &Default::default())?
                    .mutants
                    .is_empty()
            {
                // A file only unselected families would mutate is still validated.
                resident.push(oximut_instrument::identity_module(path, &source));
            }
        }
        let before = mutants.len();
        // The generator already honours `--mutators`, so these are the selection.
        mutants.extend(generated.mutants);
        sources.push(source_binding(path, &source, mutants.len() - before));
        diagnostics.extend(
            generated
                .diagnostics
                .into_iter()
                .map(|d| format!("{}: {d}", path.display())),
        );
    }
    if let Some(seed) = options.order_seed {
        shuffle(&mut mutants, seed);
    }
    let execution_diagnostic = diagnostics.len();
    diagnostics.push(match options.execution {
        Execution::Fresh => "execution=fresh; isolation=fresh-controller-and-test-process".into(),
        Execution::Persistent => format!(
            "execution=persistent; isolation={}; controller reuse only{}{}{}",
            if options.isolation == Isolation::FreshThread {
                "fresh-test-threads"
            } else {
                "fresh-test-forks"
            },
            match (options.zygote, &options.zygote_off_reason) {
                (true, _) => "; zygote=on".to_string(),
                (false, Some(reason)) => format!("; zygote=off ({reason})"),
                (false, None) => "; zygote=off".to_string(),
            },
            if options.zygote_precollect {
                "; zygote-precollect=on"
            } else {
                ""
            },
            if options.rolling_lanes {
                "; rolling-lanes=on"
            } else {
                ""
            }
        ),
    });
    diagnostics.push(format!(
        "workers={} ({})",
        options.workers, options.workers_source
    ));
    diagnostics.push(if options.mutators.is_empty() {
        "mutator families=all".into()
    } else {
        format!(
            "mutator families={}; exclusions are not part of this run",
            options
                .mutators
                .iter()
                .cloned()
                .collect::<Vec<_>>()
                .join(",")
        )
    });
    if options.list {
        println!(
            "{}",
            serde_json::to_string_pretty(
                &serde_json::json!({"schemaVersion":1,"mutants":mutants,"diagnostics":diagnostics})
            )
            .map_err(|e| e.to_string())?
        );
        return Ok(Attempt::Complete(0));
    }
    enable_subreaper()?;
    let mut cached = if retry {
        cache.prepare_attempt(options, false)
    } else {
        cache.prepare(options)
    };
    let run_id = format!(
        "{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|e| e.to_string())?
            .as_nanos()
    );
    let mut request = Request {
        lanes: None,
        protocol: PROTOCOL,
        run_id: run_id.clone(),
        job_id: "baseline".into(),
        generation: 0,
        kind: "baseline".into(),
        root: options.root.to_string_lossy().into_owned(),
        config: options.config.to_string_lossy().into_owned(),
        deadline_ms: options.deadlines.baseline_ms,
        workers: None,
        pool: (options.execution == Execution::Persistent
            && options.isolation == Isolation::FreshThread)
            .then(|| "threads".into()),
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
    let mut scheduler = scheduler::Scheduler::new(options)?;
    let groups: Vec<Arc<Vec<Mutation>>> = plan_groups(resident, request_budget())
        .into_iter()
        .map(Arc::new)
        .collect();
    if !options.baseline_only && !mutants.is_empty() {
        let mut warm_request = request.clone();
        warm_request.job_id = "spare-warm".into();
        warm_request.deadline_ms = options.deadlines.warm_ms();
        warm_request.resident = groups.first().cloned();
        scheduler.prepare_spares(&warm_request);
    }
    phase_wall_ms.insert(
        "inputAndSchedulerPreparation",
        preparation_started.elapsed().as_secs_f64() * 1000.0,
    );
    let baseline_started = Instant::now();
    // A passing inactive switch run can serve as the control for its mutants.
    let instrumented_first = !options.original_baseline
        && !options.baseline_only
        && !mutants.is_empty()
        && !groups.is_empty();
    let mut baseline = (!instrumented_first).then(|| scheduler.execute(&request));
    // How often the instrumented baseline evaluated the mutants it evaluated very often;
    // `None` when that is unknown, so that no hit limit is derived.
    let mut hit_counts: Option<BTreeMap<String, u64>> = None;
    // The same for the evaluations of whole modules, by file.
    let mut module_evaluations: Option<BTreeMap<String, u64>> = None;
    phase_wall_ms.insert(
        "originalBaseline",
        if instrumented_first {
            0.0
        } else {
            baseline_started.elapsed().as_secs_f64() * 1000.0
        },
    );
    // What the baselines say about how long the suite, and each test file, takes:
    // mutant deadlines are derived from it.
    let mut suite_timings = deadlines::SuiteTimings::new(options.workers);
    if let Some(original) = baseline
        .as_ref()
        .filter(|r| r.outcome == TestOutcome::Passed)
    {
        suite_timings.observe(original, baseline_started.elapsed().as_secs_f64() * 1000.0);
    }
    // Instrumented runs validate inactive switching for the exact module groups
    // mutant jobs serve and, with selection, collect per-test coverage from the
    // same code. Normally one group and one run; groups split only to keep each
    // request within the adapter's limit.
    let instrumented_started = Instant::now();
    let collect = options.test_selection;
    let budget = request_budget();
    let group_of: BTreeMap<String, usize> = groups
        .iter()
        .enumerate()
        .flat_map(|(index, group)| group.iter().map(move |module| (module.file.clone(), index)))
        .collect();
    let mut coverage_size = encoded_len(&probe_transforms);
    // A high resolution map is several times the size of its module, so the maps alone
    // can make the probes too large for one request, and a project with thousands of
    // mutants would lose test selection for want of a few megabytes. The request then
    // carries this copy, with empty maps, and the real maps travel in a file.
    let mut without_maps: Option<Vec<Mutation>> = None;
    if collect && coverage_size > budget && coverage_size <= COVERAGE_MAPS_LIMIT {
        let stripped: Vec<_> = probe_transforms
            .iter()
            .map(|probe| Mutation {
                map: serde_json::json!({
                    "version": 3, "sources": [probe.file], "names": [], "mappings": "",
                })
                .into(),
                ..probe.clone()
            })
            .collect();
        let size = encoded_len(&stripped);
        if size <= budget {
            diagnostics.push(format!(
                "coverage transforms ({coverage_size} bytes) exceed the {budget}-byte request \
                 budget; the coverage run carries their source maps in a file and their code \
                 in the request ({size} bytes)"
            ));
            without_maps = Some(stripped);
        }
        coverage_size = size;
    }
    let coverage_fits = coverage_size <= budget;
    let has_probe = probe_lookup(if collect && coverage_fits && !groups.is_empty() {
        &probe_transforms
    } else {
        &[]
    });
    // Resident modules identical to a coverage transform are not sent twice.
    let residual = |group: &Arc<Vec<Mutation>>, coverage: bool| -> Option<Arc<Vec<Mutation>>> {
        if !coverage {
            return Some(group.clone());
        }
        // Mutant requests carry the maps. A lone module over the budget with its maps
        // keeps its own run, which refuses it when no request can transport it.
        if without_maps.is_some() && encoded_len(&**group) > budget {
            return Some(group.clone());
        }
        let left: Vec<_> = group
            .iter()
            .filter(|module| !has_probe(module))
            .cloned()
            .collect();
        (!left.is_empty()).then(|| Arc::new(left))
    };
    let combined = collect
        && coverage_fits
        && groups.len() == 1
        && coverage_size
            .saturating_add(residual(&groups[0], true).map_or(0, |left| encoded_len(&left)))
            <= budget;
    // Each run: the module group it validates, whether it collects coverage, and the
    // other groups whose code the coverage run already executed.
    let mut runs: Vec<(Option<usize>, bool, Vec<usize>)> = vec![];
    if combined {
        runs.push((Some(0), true, vec![]));
    } else {
        let mut covered = vec![];
        if collect && coverage_fits {
            // The coverage transform is the exact shared module mutants execute, so a group
            // whose modules are all in it was validated by that one inactive run.
            covered = (0..groups.len())
                .filter(|&index| residual(&groups[index], true).is_none())
                .collect();
            runs.push((None, true, covered.clone()));
        }
        runs.extend(
            (0..groups.len())
                .filter(|index| !covered.contains(index))
                .map(|index| (Some(index), false, vec![])),
        );
    }
    diagnostics[execution_diagnostic].push_str(if instrumented_first {
        "; baseline=instrumented-first"
    } else if runs.is_empty() {
        "; baseline=original-only"
    } else {
        "; baseline=original-and-instrumented"
    });
    for (run, (group, coverage, covered)) in runs.iter().map(|(g, c, v)| (*g, *c, v)).enumerate() {
        if baseline
            .as_ref()
            .is_some_and(|r| r.outcome != TestOutcome::Passed)
        {
            break;
        }
        let started = Instant::now();
        request.generation += 1;
        request.job_id = if runs.len() == 1 {
            "instrumented-baseline".into()
        } else {
            format!("instrumented-baseline-{run}")
        };
        request.kind = "baseline".into();
        request.mutation = None;
        request.resident = group.and_then(|index| residual(&groups[index], coverage));
        request.collect_coverage =
            coverage.then(|| without_maps.as_ref().unwrap_or(&probe_transforms).clone());
        // Where the adapter may put coverage too large for a response, and finds source
        // maps too large for the request. Private to this run (mode 0700, owned by us)
        // and removed when the run ends.
        let coverage_directory = coverage
            .then(|| {
                tempfile::Builder::new()
                    .prefix("oximut-coverage-")
                    .permissions(std::os::unix::fs::PermissionsExt::from_mode(0o700))
                    .tempdir_in(temporary_root())
            })
            .transpose()
            .map_err(|e| format!("could not create the coverage directory: {e}"))?;
        request.coverage_dir = coverage_directory
            .as_ref()
            .map(|directory| directory.path().to_string_lossy().into_owned());
        request.coverage_maps = match coverage_directory.as_ref() {
            Some(directory) if without_maps.is_some() => {
                write_coverage_maps(directory.path(), &probe_transforms)
                    .map_err(|e| format!("could not write the coverage run's source maps: {e}"))?;
                Some(COVERAGE_MAPS_FILE.into())
            }
            _ => None,
        };
        // A request over the adapter's hard limit (only possible for a lone
        // module too large to share a request) cannot be transported; refuse
        // it here, naming its largest module, instead of dispatching it.
        let size = encoded_len(&request);
        let limit = request_limit(budget);
        let mut collected = if size > limit {
            let largest = group
                .and_then(|index| {
                    groups[index]
                        .iter()
                        .max_by_key(|module| encoded_len(*module))
                })
                .map_or_else(
                    || "coverage transforms".to_string(),
                    |module| module.file.clone(),
                );
            infrastructure(
                &request,
                format!(
                    "instrumented baseline request ({size} bytes, largest module {largest}) exceeds the {limit}-byte request limit and cannot be validated"
                ),
            )
        } else {
            scheduler.execute(&request)
        };
        // Large coverage arrives as a file the adapter wrote in the directory above; the
        // CLI reads it itself and validates it exactly like an inline payload.
        let mut coverage_file_error = None;
        if let (Some(name), Some(directory)) =
            (collected.coverage_file.take(), coverage_directory.as_ref())
        {
            match load_coverage_file(directory.path(), &name) {
                Ok(loaded) => collected.coverage = Some(loaded),
                Err(reason) => coverage_file_error = Some(reason),
            }
        }
        if collected.outcome == TestOutcome::Passed {
            suite_timings.observe(&collected, started.elapsed().as_secs_f64() * 1000.0);
        }
        if collected.outcome == TestOutcome::Passed
            && baseline.as_ref().is_some_and(|prior| {
                collected.tests.passed != prior.tests.passed
                    || collected.tests.failed != prior.tests.failed
                    || collected.tests.skipped != prior.tests.skipped
            })
        {
            collected = infrastructure(
                &request,
                "instrumented baseline (inactive switching and probes) changed baseline test counts",
            );
        }
        // One record per run, however many groups it validated.
        let validated: Vec<_> = group
            .iter()
            .chain(covered)
            .flat_map(|&index| groups[index].iter().map(|module| module.file.clone()))
            .collect();
        if !validated.is_empty() {
            for file in &validated {
                diagnostics.push(format!(
                    "disabled switching validation: {file}: {:?}",
                    collected.outcome
                ));
            }
            disabled_validation_runs.push(serde_json::json!({
                "files": validated,
                "wallMs": started.elapsed().as_secs_f64() * 1000.0,
                "run": "instrumentedBaseline",
                "coverage": coverage,
            }));
        }
        request.collect_coverage = None;
        request.coverage_dir = None;
        let maps_ignored =
            request.coverage_maps.take().is_some() && collected.coverage_maps.is_none();
        request.resident = None;
        if collected.outcome != TestOutcome::Passed {
            diagnostics.push("instrumented baseline failed; mutation execution blocked".into());
            if maps_ignored && collected.outcome == TestOutcome::Failed {
                diagnostics.push(
                    "the adapter did not read the coverage run's source maps (coverageMaps), so \
                     error positions (line and column) in mutated files were wrong; a test that \
                     checks them can fail for that reason alone. --no-test-selection avoids it, \
                     but runs the whole suite for every mutant; mutating fewer files at a time \
                     (--source) can also avoid it"
                        .into(),
                );
            }
            baseline = Some(collected);
            break;
        }
        // Keep the first passing suite as the control. Move its coverage
        // separately so even a large inventory is never cloned.
        let payload = collected.coverage.take();
        let baseline = baseline.get_or_insert(collected);
        if coverage {
            let mut collected_coverage = payload.unwrap_or(Coverage {
                complete: false,
                tests: vec![],
                hits: vec![],
                reasons: vec![coverage_file_error.unwrap_or_else(|| "missing-coverage".into())],
                unprobed: BTreeMap::new(),
                hit_counts: None,
                module_evaluations: None,
            });
            // Adapters send long hit lists as index runs; selection reads them as runs.
            if collected_coverage.check_ranges().is_err() {
                collected_coverage.complete = false;
                collected_coverage.hits.clear();
                collected_coverage
                    .reasons
                    .push("invalid-coverage-ranges".into());
            }
            // The adapter drops coverage it cannot fit in a response, and says so;
            // there is no inventory left to validate.
            let dropped = collected_coverage
                .reasons
                .iter()
                .any(|reason| reason == COVERAGE_TOO_LARGE);
            if dropped {
                diagnostics.push(
                    "coverage exceeded the transport limit (1 MiB response, or the coverage file limit); test selection falls back to full suites"
                        .into(),
                );
            } else if let Err(reason) = validate_coverage(
                &collected_coverage,
                &inventory,
                &options.root,
                &baseline.tests,
            ) {
                collected_coverage.complete = false;
                collected_coverage.reasons.push(reason);
            }
            if collected_coverage.complete {
                let requested: BTreeSet<_> =
                    mutants.iter().map(|mutant| mutant.id.as_str()).collect();
                collected_coverage
                    .hits
                    .retain(|hit| requested.contains(hit.mutant_id.as_str()));
            }
            if !collected_coverage.reasons.is_empty() {
                collected_coverage.complete = false;
            }
            collected_coverage.unprobed.clone_from(&unprobed);
            let counts = collected_coverage.hit_counts.take();
            let evaluations = collected_coverage.module_evaluations.take();
            if collected_coverage.complete {
                hit_counts = counts;
                module_evaluations = evaluations;
                suite_timings.observe_tests(&collected_coverage);
            }
            baseline.coverage = Some(collected_coverage);
        }
    }
    phase_wall_ms.insert(
        "instrumentedBaseline",
        instrumented_started.elapsed().as_secs_f64() * 1000.0,
    );
    let mut baseline = baseline.ok_or("no baseline was executed")?;
    if instrumented_first && baseline.outcome != TestOutcome::Passed {
        // The failed tests may have modified external state. A rerun can
        // provide context but cannot establish what failed on clean inputs.
        request.generation += 1;
        request.job_id = "baseline".into();
        let original_started = Instant::now();
        let original = scheduler.execute(&request);
        phase_wall_ms.insert(
            "originalBaseline",
            original_started.elapsed().as_secs_f64() * 1000.0,
        );
        diagnostics.push(format!(
            "original suite after failed validation: {:?}. External state may have changed. \
             To check the original suite first, restore test state and use --original-baseline.",
            original.outcome
        ));
    }
    if collect && !coverage_fits && baseline.outcome == TestOutcome::Passed {
        // Coverage cannot be transported; every mutant runs its full suite.
        diagnostics.push(format!(
            "coverage transforms ({coverage_size} bytes) exceed the {budget}-byte request budget; test selection falls back to full suites"
        ));
        baseline.coverage = Some(Coverage {
            complete: false,
            tests: vec![],
            hits: vec![],
            reasons: vec!["coverage-request-exceeds-limit".into()],
            unprobed: BTreeMap::new(),
            hit_counts: None,
            module_evaluations: None,
        });
    }
    if baseline.outcome == TestOutcome::Passed {
        baseline.file_timings = suite_timings.file_timings();
    }
    let generation_offset = request.generation;
    let post_baseline_started = Instant::now();
    let baseline_ok = baseline.outcome == TestOutcome::Passed;
    let coverage_selector = baseline
        .coverage
        .as_ref()
        .filter(|_| !options.baseline_only && !mutants.is_empty())
        .map(Coverage::selector);
    let mut results = vec![];
    let mut jobs = vec![];
    let cached_valid = baseline_ok
        && cached
            .as_ref()
            .is_some_and(|entry| entry.validate(&mutants, &baseline.tests));
    let deferred_check = !retry
        && cached_valid
        && !options.baseline_only
        && !mutants.is_empty()
        && cached.as_ref().is_some_and(|entry| {
            let indexed: BTreeMap<_, _> = entry
                .results
                .iter()
                .map(|result| (result.id.as_str(), result))
                .collect();
            mutants.iter().all(|mutant| {
                reusable_result(
                    &indexed,
                    mutant,
                    &selection_for(
                        &baseline,
                        coverage_selector.as_ref(),
                        mutant,
                        options.granularity,
                    ),
                    baseline_ok,
                )
                .is_some()
            })
        });
    let post_baseline_unchanged = if !deferred_check && (cached.is_some() || retry) {
        cache.inputs_unchanged(options, "post-baseline")
    } else {
        true
    };
    if !post_baseline_unchanged {
        cached = None;
        if cache.report.outcomes_enabled {
            cache.report.reason = "inputs-changed-during-baseline".into();
        }
    }
    if baseline_ok {
        if cached.is_some() && !cached_valid {
            cached = None;
            cache.report.reason = "cached-outcomes-failed-baseline-or-inventory-validation".into();
        }
    } else {
        cached = None;
        if cache.report.outcomes_enabled {
            cache.report.reason = "baseline-did-not-pass".into();
        }
    }
    let indexed: BTreeMap<_, _> = cached.as_ref().map_or_else(BTreeMap::new, |entry| {
        entry
            .results
            .iter()
            .map(|result| (result.id.as_str(), result))
            .collect()
    });
    phase_wall_ms.insert(
        "postBaselineValidation",
        post_baseline_started.elapsed().as_secs_f64() * 1000.0,
    );
    let planning_started = Instant::now();
    // (eligible for a collected template, load time, other ordinary-path reasons)
    let mut precollect_counts = (0usize, 0usize, 0usize);
    let mut short_limits = HashMap::new();
    if !options.baseline_only {
        for (index, mutant) in mutants.into_iter().enumerate() {
            let selection = selection_for(
                &baseline,
                coverage_selector.as_ref(),
                &mutant,
                options.granularity,
            );
            let no_coverage = baseline_ok
                && selection
                    .as_ref()
                    .is_some_and(|selected| selected.mode == "none");
            if let Some(entry) = &cached
                && let Some(previous) = reusable_result(&indexed, &mutant, &selection, baseline_ok)
            {
                let mut reused = previous.clone();
                // Not executed in this run.
                reused.deadline_ms = None;
                reused.provenance = Provenance {
                    source: "cache".into(),
                    reason: "matching-project-fingerprint-and-fresh-baseline".into(),
                    fingerprint: cache.report.fingerprint.clone(),
                    original_run_id: Some(entry.run_id.clone()),
                };
                cache.report.outcome_hits += 1;
                results.push(reused);
                continue;
            }
            if cache.report.outcomes_enabled {
                cache.report.outcome_misses += 1;
            }
            let mut deadline_ms = None;
            let response = if baseline_ok && !no_coverage {
                request.job_id = mutant.id.clone();
                request.generation = generation_offset + index as u64 + 1;
                request.kind = "mutant".into();
                request.selection = selection.clone();
                // Part of the job, so a zygote watchdog rerun keeps it.
                // A lane of the shared controller starts its clock when its worker is
                // asked to run; every other job's covers a cold start too.
                request.deadline_ms = if options.lanes_expected() {
                    options
                        .deadlines
                        .for_lane(&suite_timings, selection.as_ref())
                } else {
                    options
                        .deadlines
                        .for_mutant(&suite_timings, selection.as_ref())
                };
                request.cpu_budget_ms = options
                    .lanes_expected()
                    .then(|| {
                        options
                            .deadlines
                            .cpu_budget_for_lane(&suite_timings, selection.as_ref())
                    })
                    .flatten();
                // Only a probed mutant's baseline evaluations are known.
                request.hit_limit = hit_counts
                    .as_ref()
                    .filter(|_| options.lanes_expected() && !unprobed.contains_key(&mutant.id))
                    .and_then(|counts| {
                        options
                            .deadlines
                            .hit_limit_for_lane(counts.get(&mutant.id).copied().unwrap_or(0))
                    });
                request.evaluation_limit = module_evaluations
                    .as_ref()
                    .filter(|_| request.hit_limit.is_some())
                    .and_then(|evaluations| {
                        options.deadlines.evaluation_limit_for_lane(
                            evaluations.get(&mutant.file).copied().unwrap_or(0),
                        )
                    });
                deadline_ms = Some(request.deadline_ms);
                if let Some(limit) = options
                    .deadlines
                    .short_limit(&suite_timings, selection.as_ref())
                {
                    short_limits.insert(results.len(), limit);
                }
                // A mutant evaluated at load or collection would never see its mutation
                // in a worker that already did both, so it keeps the ordinary zygote
                // path, as does anything that is not a selection of test files.
                request.precollect = options.zygote_precollect.then(|| {
                    !mutant.load_time
                        && selection.as_ref().is_some_and(|selected| {
                            selected.mode == "files"
                                && !selected.files.is_empty()
                                && !selected.evaluated_outside_tests()
                        })
                });
                match request.precollect {
                    Some(true) => precollect_counts.0 += 1,
                    Some(false) if mutant.load_time => precollect_counts.1 += 1,
                    Some(false) => precollect_counts.2 += 1,
                    None => {}
                }
                // A lone module is served through `mutation` alone, except that
                // shared lanes need a resident module for every mutant.
                request.resident = group_of
                    .get(&mutant.file)
                    .map(|&index| groups[index].clone())
                    .filter(|group| options.shared_controller || group.len() > 1);
                request.mutation = Some(Mutation {
                    id: mutant.id.clone(),
                    file: mutant.file.clone(),
                    code: mutant.code,
                    map: mutant.map,
                });
                jobs.push((results.len(), request.clone()));
                infrastructure(&request, "pending scheduler execution")
            } else {
                Response {
                    lanes: None,
                    protocol: PROTOCOL,
                    run_id: run_id.clone(),
                    job_id: mutant.id.clone(),
                    generation: generation_offset + index as u64 + 1,
                    outcome: TestOutcome::Skipped,
                    tests: Tests::default(),
                    errors: if no_coverage {
                        vec![]
                    } else {
                        vec!["baseline did not pass; mutant was not executed".into()]
                    },
                    coverage: None,
                    coverage_file: None,
                    coverage_maps: None,
                    resident: None,
                    file_timings: None,
                    timeout_kind: None,
                }
            };
            results.push(MutantResult {
                id: mutant.id,
                file: mutant.file,
                operator: mutant.operator,
                original: mutant.original,
                replacement: mutant.replacement,
                location: mutant.location,
                outcome: if no_coverage {
                    Outcome::NoCoverage
                } else {
                    response.mutant_outcome()
                },
                tests: response.tests,
                errors: response.errors,
                selection,
                deadline_ms,
                provenance: Provenance {
                    source: if no_coverage {
                        "baseline-coverage"
                    } else if baseline_ok {
                        "executed"
                    } else {
                        "skipped"
                    }
                    .into(),
                    reason: if cached.is_some() {
                        "fresh-selection-differs-from-cached-result".into()
                    } else {
                        cache.report.reason.clone()
                    },
                    fingerprint: cache.report.fingerprint.clone(),
                    original_run_id: None,
                },
            });
        }
    }
    drop(coverage_selector);
    let fresh_work_started = Instant::now();
    phase_wall_ms.insert(
        "mutationPlanning",
        planning_started.elapsed().as_secs_f64() * 1000.0,
    );
    if options.zygote_precollect {
        diagnostics.push(format!(
            "zygote precollect: {} mutants eligible for collected templates, {} load-time and {} other mutants on the ordinary zygote path",
            precollect_counts.0, precollect_counts.1, precollect_counts.2
        ));
    }
    // Planning is over and its working set freed, before anything is measured beside it.
    memory::release_freed();
    scheduler.run_jobs(jobs, &mut results, short_limits);
    phase_wall_ms.insert(
        "mutationExecution",
        fresh_work_started.elapsed().as_secs_f64() * 1000.0,
    );
    let fresh_work_ms = fresh_work_started
        .elapsed()
        .as_millis()
        .min(u64::MAX as u128) as u64;
    let teardown_started = Instant::now();
    let cleanup_ok = scheduler.finish(&mut diagnostics);
    phase_wall_ms.insert(
        "teardown",
        teardown_started.elapsed().as_secs_f64() * 1000.0,
    );
    let mut resources = scheduler.report();
    let input_validation_started = Instant::now();
    let input_check = cache.check_inputs(
        options,
        if deferred_check {
            "post-baseline-and-pre-publication"
        } else {
            "pre-publication"
        },
    );
    phase_wall_ms.insert(
        "finalInputValidation",
        input_validation_started.elapsed().as_secs_f64() * 1000.0,
    );
    resources["phaseWallMs"] = serde_json::to_value(phase_wall_ms).map_err(|e| e.to_string())?;
    resources["disabledValidationRuns"] =
        serde_json::to_value(disabled_validation_runs).map_err(|e| e.to_string())?;
    if deferred_check
        && input_check == cache::InputCheck::Changed
        && cleanup_ok
        && baseline_ok
        && resources
            .get("exhaustion")
            .is_some_and(serde_json::Value::is_null)
        && results
            .iter()
            .all(|result| result.provenance.source == "cache")
    {
        diagnostics.push("inputs changed during baseline or teardown; retrying once with fresh mutation execution".into());
        diagnostics.push(format!("discarded clean attempt {run_id}; resources={resources}; final baseline and outcomes come from the fresh retry"));
        return Ok(Attempt::Retry(RetryEvidence {
            diagnostics,
            resources,
            profiles: cache.report.fingerprint_profiles,
            runner_hash_ms: cache.report.runner_hash_ms,
        }));
    }
    let inputs_unchanged = input_check == cache::InputCheck::Unchanged
        && (!retry || (post_baseline_unchanged && cache.report.fingerprint.is_some()));
    if retry && !inputs_unchanged {
        diagnostics.push(
            "fresh retry input validation failed; run incomplete and outcomes not persisted".into(),
        );
    }
    if let cache::InputCheck::Unreadable(error) = &input_check {
        diagnostics.push(format!("cache input validation failed: {error}"));
    }
    if let Some(previous_resources) = previous_resources {
        // Peak observations cover both attempts; accounting counters are additive.
        // Configuration and exhaustion describe the final attempt; the discarded
        // attempt's complete resource report remains in diagnostics above.
        resources::merge_retry_resources(&mut resources, &previous_resources);
        cache.add_previous_runner_hash_ms(previous_runner_hash_ms);
        let mut profiles = previous_profiles;
        profiles.append(&mut cache.report.fingerprint_profiles);
        cache.report.fingerprint_profiles = profiles;
    }
    if !inputs_unchanged {
        for result in &mut results {
            if result.provenance.source == "cache" {
                result.outcome = Outcome::InfrastructureError;
                result
                    .errors
                    .push("inputs changed during run; cached evidence invalidated".into());
            }
        }
    }
    let mut summary = Summary::from_results(&results);
    summary.complete &= baseline_ok && cleanup_ok && (!retry || inputs_unchanged);
    let code = summary.exit_code();
    let publication = cache.stage(
        options,
        summary.complete,
        inputs_unchanged,
        &run_id,
        &baseline.tests,
        &results,
    );
    // Selection read hit lists as index runs. The report lists explicit test ids, as it
    // always has, unless that would be enormous (a mutant every test of a huge suite
    // reaches): then the runs stay, and a reader expands `testRanges` over `tests`.
    if let Some(coverage) = baseline.coverage.as_mut()
        && coverage.range_ids() <= REPORT_EXPLICIT_TEST_IDS
    {
        let _ = coverage.expand_ranges();
    }
    // The scheduler already checked the adapter's resident module count.
    // That acknowledgement belongs to the wire protocol, not the public report.
    baseline.resident = None;
    let mut report = Report {
        schema_version: 1,
        run_id,
        baseline,
        mutants: results,
        diagnostics,
        summary,
        cache: cache.report.clone(),
        resources,
        sources: if options.baseline_only {
            sources
                .into_iter()
                .map(|source| SourceBinding {
                    mutants: 0,
                    ..source
                })
                .collect()
        } else {
            sources
        },
        mutators: mutator_selection(&options.mutators),
    };
    if let Some(path) = &options.report {
        let json = serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?;
        if path == Path::new("-") {
            println!("{json}");
        } else {
            if let Some(parent) = path
                .parent()
                .filter(|parent| !parent.as_os_str().is_empty())
            {
                fs::create_dir_all(parent).map_err(|e| format!("report directory: {e}"))?;
            }
            let parent = path
                .parent()
                .filter(|parent| !parent.as_os_str().is_empty())
                .unwrap_or(Path::new("."));
            let mut temporary =
                tempfile::NamedTempFile::new_in(parent).map_err(|e| format!("report: {e}"))?;
            writeln!(temporary, "{json}").map_err(|e| format!("report: {e}"))?;
            temporary
                .persist(path)
                .map_err(|e| format!("report: {e}"))?;
        }
    }
    cache.record_policy(report.summary.cacheable(), inputs_unchanged, fresh_work_ms);
    if let Some(publication) = publication {
        report.cache.persistence = match publication.commit() {
            Ok(()) => "complete-run-persisted".into(),
            Err(error) => format!("outcome-commit-failed: {error}"),
        };
    }
    if options.report.as_deref() != Some(Path::new("-")) {
        println!(
            "Baseline: {:?} ({} passed, {} failed, {} skipped)",
            report.baseline.outcome,
            report.baseline.tests.passed,
            report.baseline.tests.failed,
            report.baseline.tests.skipped
        );
        for error in &report.baseline.errors {
            println!("  {error}");
        }
        for mutant in &report.mutants {
            let outcome = serde_json::to_value(mutant.outcome).map_err(|e| e.to_string())?;
            println!(
                "{} {} {}:{}:{} {} -> {}",
                outcome.as_str().unwrap_or("unknown"),
                &mutant.id[..12],
                mutant.file,
                mutant.location.start.line,
                mutant.location.start.column,
                mutant.original,
                mutant.replacement
            );
            for error in &mutant.errors {
                println!("  {error}");
            }
            if let Some(selection) = &mutant.selection {
                println!(
                    "  Selected tests: {}/{} ({}); reasons: {}",
                    selection.selected_tests,
                    selection.total_tests,
                    selection.mode,
                    selection.reasons.join(", ")
                );
            }
        }
        let s = &report.summary;
        println!(
            "Mutants: {} total, {} killed, {} survived, {} no-coverage, {} invalid, {} timeout, {} infrastructure-error, {} resource-exhausted, {} skipped",
            s.total,
            s.killed,
            s.survived,
            s.no_coverage,
            s.invalid,
            s.timeout,
            s.infrastructure_error,
            s.resource_exhausted,
            s.skipped
        );
        let score = s
            .score
            .map_or_else(|| "n/a".into(), |value| format!("{value:.2}%"));
        println!(
            "Score: {score} ({}/{}); complete: {}",
            s.detected, s.score_denominator, s.complete
        );
        println!(
            "Cache: {}; instrumentation hits/misses: {}/{}; outcome hits/misses: {}/{}; {}",
            report.cache.reason,
            report.cache.instrumentation_hits,
            report.cache.instrumentation_misses,
            report.cache.outcome_hits,
            report.cache.outcome_misses,
            report.cache.persistence
        );
        for diagnostic in &report.diagnostics {
            println!("Diagnostic: {diagnostic}");
        }
    }
    Ok(Attempt::Complete(code))
}

fn main() -> ExitCode {
    // macOS: mark everything this run starts, so orphans stay attributable
    // without a subreaper (see `processes::mac`). Only a slot keeps the tag it
    // inherited from its run; every other invocation starts a fresh one, so a run
    // nested inside another (a test that runs Oximut) cannot claim, and then kill,
    // the outer run's orphans.
    #[cfg(target_os = "macos")]
    if env::args().nth(1).as_deref() != Some("--internal-worker")
        || env::var_os(processes::mac::OWNER_TAG).is_none()
    {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |elapsed| elapsed.as_nanos());
        // SAFETY: first statement of main; no other thread exists yet.
        unsafe {
            env::set_var(
                processes::mac::OWNER_TAG,
                format!("{}-{nanos}", std::process::id()),
            );
        }
    }
    if env::args().nth(1).as_deref() == Some("--internal-worker") {
        return match scheduler::worker_main() {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("oximut worker: {error}");
                ExitCode::from(2)
            }
        };
    }
    trace::event("cli_start", || serde_json::json!({}));
    match options().and_then(|options| options.map_or(Ok(0), run)) {
        Ok(code) => ExitCode::from(code),
        Err(error) => {
            eprintln!("oximut: {error}");
            ExitCode::from(2)
        }
    }
}

/// Tests that spawn processes or reap descendants of the test process run
/// one at a time: a global cleanup must never touch another test's children.
#[cfg(test)]
static PROCESS_TEST: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_binding_hashes_exact_bytes_in_mutant_path_form() {
        let path = Path::new("/p/src/a.ts");
        let binding = source_binding(path, "abc", 0);
        assert_eq!(
            binding.sha256,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(binding.file, "/p/src/a.ts");
        assert_eq!(binding.mutants, 0);
        let json = serde_json::to_value(&binding).unwrap();
        assert_eq!(json["sha256"].as_str().unwrap().len(), 64);
        assert_ne!(binding.sha256, source_binding(path, "abc\n", 0).sha256);
    }

    #[test]
    fn source_counts_match_filtered_mutants_and_zero_files_are_listed() {
        let subject = Path::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fixtures/m1/src/subject.ts"
        ));
        let directory = tempfile::tempdir().unwrap();
        let empty = directory.path().join("empty.ts");
        fs::write(&empty, "export const fixed = 1;\n").unwrap();
        let paths = [subject.to_path_buf(), empty.clone()];
        let mut bindings = vec![];
        for path in &paths {
            let source = fs::read_to_string(path).unwrap();
            let generated =
                oximut_instrument::generate("src/subject.ts", path, &source, &Default::default())
                    .unwrap();
            let file = path.to_string_lossy().into_owned();
            assert!(generated.mutants.iter().all(|m| m.file == file));
            let selected = generated
                .mutants
                .iter()
                .filter(|mutant| mutant.operator == "boolean-literal")
                .count();
            bindings.push(source_binding(path, &source, selected));
        }
        // Entries stay in --source order, and a file no mutant survives the
        // --mutators filter for is still listed with its hash.
        assert_eq!(bindings.len(), 2);
        assert_eq!(bindings[0].file, subject.to_string_lossy().into_owned());
        assert!(bindings[0].mutants > 0);
        assert_eq!(bindings[1].file, empty.to_string_lossy().into_owned());
        assert_eq!(bindings[1].mutants, 0);
        assert_eq!(
            bindings[1].sha256,
            source_binding(&empty, "export const fixed = 1;\n", 0).sha256
        );
        // A whole filter family can remove every mutant of a listed file.
        let source = fs::read_to_string(subject).unwrap();
        let generated =
            oximut_instrument::generate("src/subject.ts", subject, &source, &Default::default())
                .unwrap();
        let arithmetic = generated
            .mutants
            .iter()
            .filter(|mutant| mutant.operator == "arithmetic")
            .count();
        assert_eq!(arithmetic, 0);
        let filtered = source_binding(subject, &source, arithmetic);
        assert_eq!(filtered.mutants, 0);
        assert_eq!(filtered.sha256, bindings[0].sha256);
    }

    #[test]
    fn mutator_selection_all_and_sorted_subset() {
        let all = serde_json::to_value(mutator_selection(&BTreeSet::new())).unwrap();
        assert_eq!(
            all,
            serde_json::json!({"selection":"all","families":oximut_core::MUTATOR_FAMILIES})
        );
        let subset: BTreeSet<String> = ["comparison-boundary", "arithmetic"]
            .map(String::from)
            .into();
        assert_eq!(
            serde_json::to_value(mutator_selection(&subset)).unwrap(),
            serde_json::json!({"selection":"subset","families":["arithmetic","comparison-boundary"]})
        );
    }

    #[test]
    fn every_declared_family_is_accepted_and_documented() {
        let parse = |families: &str| {
            parse_options(
                [
                    "--root",
                    concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/m1"),
                    "--source",
                    "src/subject.ts",
                    "--mutators",
                    families,
                ]
                .map(str::to_string)
                .into_iter(),
            )
        };
        for family in oximut_core::MUTATOR_FAMILIES {
            let options = parse(family).unwrap().expect("options");
            assert_eq!(options.mutators, BTreeSet::from([family.to_string()]));
            assert!(HELP.contains(family), "{family} is missing from --help");
        }
        let joined = oximut_core::MUTATOR_FAMILIES.join(",");
        assert_eq!(
            parse(&joined).unwrap().expect("options").mutators.len(),
            oximut_core::MUTATOR_FAMILIES.len()
        );
        let error = parse("logical-operator,regexp").err().unwrap();
        for family in oximut_core::MUTATOR_FAMILIES {
            assert!(error.contains(family), "{error}");
        }
    }

    #[test]
    fn isolation_options_and_legacy_serialization() {
        let parse = |args: &[&str]| {
            parse_options(
                [
                    "--root",
                    concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/m1"),
                ]
                .into_iter()
                .chain(args.iter().copied())
                .map(str::to_string),
            )
        };
        let default = parse(&[
            "--source",
            concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../fixtures/m1/src/subject.ts"
            ),
            "--list",
        ])
        .unwrap()
        .unwrap();
        assert_eq!(default.isolation, Isolation::FreshProcess);
        let thread = parse(&[
            "--source",
            concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../fixtures/m1/src/subject.ts"
            ),
            "--execution",
            "persistent",
            "--isolation",
            "fresh-thread",
        ])
        .unwrap()
        .unwrap();
        assert_eq!(thread.isolation, Isolation::FreshThread);
        let shared_thread_args = [
            "--source",
            concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../fixtures/m1/src/subject.ts"
            ),
            "--execution",
            "persistent",
            "--isolation",
            "fresh-thread",
            "--workers",
            "2",
        ];
        assert!(
            parse(&shared_thread_args)
                .unwrap()
                .unwrap()
                .shared_controller
        );
        assert!(
            !parse(
                &shared_thread_args
                    .into_iter()
                    .chain(["--no-shared-controller"])
                    .collect::<Vec<_>>()
            )
            .unwrap()
            .unwrap()
            .shared_controller
        );

        assert!(
            parse(&["--execution", "fresh", "--isolation", "fresh-thread"])
                .err()
                .unwrap()
                .contains("requires --execution persistent")
        );
        assert!(parse(&["--isolation", "other"]).is_err());
        let mut legacy = serde_json::to_value(default).unwrap();
        legacy.as_object_mut().unwrap().remove("isolation");
        assert_eq!(
            serde_json::from_value::<Options>(legacy).unwrap().isolation,
            Isolation::FreshProcess
        );
    }

    #[test]
    fn zygote_option_checks_its_prerequisites() {
        let subject = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fixtures/m1/src/subject.ts"
        );
        let parse = |args: &[&str]| {
            parse_options(
                [
                    "--root",
                    concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/m1"),
                    "--source",
                    subject,
                ]
                .into_iter()
                .chain(args.iter().copied())
                .map(str::to_string),
            )
        };
        assert!(
            !parse(&["--execution", "persistent", "--no-zygote"])
                .unwrap()
                .unwrap()
                .zygote
        );
        let off = parse(&["--execution", "persistent", "--no-zygote"])
            .unwrap()
            .unwrap();
        assert_eq!(off.zygote_off_reason.as_deref(), Some("--no-zygote"));
        let both = parse(&["--execution", "persistent", "--zygote", "--no-zygote"]);
        assert!(both.err().unwrap().contains("cannot be combined"));
        // Fresh execution silently ignores auto and the opt-out alike.
        assert!(!parse(&["--execution", "fresh"]).unwrap().unwrap().zygote);
        assert!(parse(&["--execution", "fresh", "--no-zygote"]).is_ok());
        let on = parse(&["--execution", "persistent", "--zygote"])
            .unwrap()
            .unwrap();
        assert!(on.zygote);
        assert_eq!(on.isolation, Isolation::FreshProcess);
        // Older serialized options predate the field.
        let mut legacy = serde_json::to_value(on).unwrap();
        legacy.as_object_mut().unwrap().remove("zygote");
        assert!(!serde_json::from_value::<Options>(legacy).unwrap().zygote);
        assert!(
            parse(&["--execution", "fresh", "--zygote"])
                .err()
                .unwrap()
                .contains("--zygote requires --execution persistent")
        );
        assert!(
            parse(&[
                "--execution",
                "persistent",
                "--isolation",
                "fresh-thread",
                "--zygote"
            ])
            .err()
            .unwrap()
            .contains("--zygote requires --isolation fresh-process")
        );
        // An adapter that is not the reference one runs through the relay.
        let unrelated =
            std::env::temp_dir().join(format!("oximut-zygote-{}.mjs", std::process::id()));
        std::fs::write(&unrelated, "").unwrap();
        let error = parse(&[
            "--execution",
            "persistent",
            "--zygote",
            "--adapter",
            unrelated.to_str().unwrap(),
        ])
        .err()
        .unwrap();
        std::fs::remove_file(&unrelated).unwrap();
        assert!(error.contains("--zygote requires the reference persistent adapter"));
        assert!(
            HELP.contains("--zygote")
                && HELP.contains("--no-zygote")
                && HELP.contains("on by default")
        );
        // Persistent execution is the default, so the zygote is automatic on a
        // host that supports it and skipped silently on one that does not.
        let on_linux = |args: &[&str]| {
            parse_options_on(
                [
                    "--root",
                    concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/m1"),
                    "--source",
                    subject,
                ]
                .into_iter()
                .chain(args.iter().copied())
                .map(str::to_string),
                test_platform(true, 8),
            )
            .unwrap()
            .unwrap()
        };
        assert!(on_linux(&[]).zygote);
        assert!(!on_linux(&["--no-zygote"]).zygote);
        assert!(!on_linux(&["--execution", "fresh"]).zygote);
    }

    /// A machine with `cpu_limit` CPUs and plenty of memory, whatever the host is.
    fn test_platform(zygote_platform: bool, cpu_limit: usize) -> modes::Platform {
        modes::Platform {
            zygote_platform,
            cpu_limit,
            physical_memory_bytes: Some(64 << 30),
            cgroup_memory_limit_bytes: None,
        }
    }

    /// Parse against a host whose platform does (or does not) support the zygote,
    /// on the m1 fixture, so the automatic modes behave the same everywhere.
    fn parse_on(zygote_platform: bool, args: &[&str]) -> Result<Option<Options>, String> {
        parse_with(test_platform(zygote_platform, 8), args)
    }

    fn parse_with(platform: modes::Platform, args: &[&str]) -> Result<Option<Options>, String> {
        parse_options_on(
            [
                "--root",
                concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/m1"),
                "--source",
                concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/../../fixtures/m1/src/subject.ts"
                ),
            ]
            .into_iter()
            .chain(args.iter().copied())
            .map(str::to_string),
            platform,
        )
    }

    #[test]
    fn the_default_worker_count_is_automatic_and_each_spelling_resolves_once() {
        let workers = |cpus: usize, args: &[&str]| {
            let options = parse_with(test_platform(true, cpus), args)
                .unwrap()
                .unwrap();
            (
                options.workers,
                options.workers_source,
                options.modes_summary,
            )
        };
        for (cpus, expected) in [(1, 1), (2, 2), (4, 4), (5, 4), (8, 7), (16, 15)] {
            let (count, source, summary) = workers(cpus, &[]);
            assert_eq!(count, expected, "{cpus} CPUs");
            assert_eq!(source, format!("auto: {cpus} CPUs"));
            assert!(summary.contains(&format!("workers={expected} (auto: {cpus} CPUs)")));
            // `--workers auto` is the same request as no flag.
            assert_eq!(workers(cpus, &["--workers", "auto"]).0, expected);
        }
        // A quota-limited container reports its quota as the CPU limit.
        assert_eq!(workers(3, &[]).0, 3);
        let (count, source, summary) = workers(16, &["--workers", "3"]);
        assert_eq!((count, source.as_str()), (3, "explicit"));
        assert!(summary.contains("workers=3 (explicit)"));
        // A single worker stays available, and the fast modes follow it.
        let one = parse_with(test_platform(true, 16), &["--workers", "1"])
            .unwrap()
            .unwrap();
        assert!(!one.shared_controller && !one.rolling_lanes);
        let default = parse_with(test_platform(true, 16), &[]).unwrap().unwrap();
        assert!(default.shared_controller && default.rolling_lanes && default.zygote_precollect);
        let error = |value: &str| parse_on(true, &["--workers", value]).err();
        for bad in ["0", "1025", "many", ""] {
            assert!(error(bad).is_some(), "{bad:?}");
        }
        assert_eq!(error("1025").unwrap(), "--workers must be 1..1024");
        assert_eq!(
            error("many").unwrap(),
            "--workers requires an integer or auto"
        );
    }

    #[test]
    fn test_selection_is_per_test_by_default_and_files_is_an_opt_out() {
        let default = parse_on(true, &["--workers", "2"]).unwrap().unwrap();
        assert_eq!(default.granularity, oximut_core::Granularity::Test);
        assert!(default.modes_summary.contains("granularity=test (default)"));
        let file = parse_on(
            true,
            &["--workers", "2", "--test-selection-granularity", "file"],
        )
        .unwrap()
        .unwrap();
        assert_eq!(file.granularity, oximut_core::Granularity::File);
        assert!(file.test_selection);
        assert!(file.modes_summary.contains("granularity=file (explicit)"));
        let test = parse_on(
            true,
            &["--workers", "2", "--test-selection-granularity", "test"],
        )
        .unwrap()
        .unwrap();
        assert!(test.modes_summary.contains("granularity=test (explicit)"));
        assert!(
            parse_on(true, &["--test-selection-granularity", "suite"])
                .err()
                .unwrap()
                .contains("must be file or test")
        );
        // Without selection there is nothing to refine.
        let off = parse_on(true, &["--workers", "2", "--no-test-selection"])
            .unwrap()
            .unwrap();
        assert!(!off.modes_summary.contains("granularity"));
        assert!(HELP.contains("--test-selection-granularity"));
    }

    #[test]
    fn fast_modes_are_the_defaults_and_each_has_an_opt_out() {
        let default = parse_on(true, &["--workers", "2"]).unwrap().unwrap();
        assert_eq!(default.execution, Execution::Persistent);
        assert!(default.test_selection && default.shared_controller);
        assert!(default.zygote && default.zygote_precollect && default.rolling_lanes);
        assert!(default.adapter.ends_with("m2-runner.mjs"));
        assert!(
            default
                .modes_summary
                .contains("execution=persistent (default)")
        );

        let opt_out = |flag: &str| parse_on(true, &["--workers", "2", flag]).unwrap().unwrap();
        let fresh = parse_on(true, &["--workers", "2", "--execution", "fresh"])
            .unwrap()
            .unwrap();
        assert_eq!(fresh.execution, Execution::Fresh);
        assert!(fresh.adapter.ends_with("m1-runner.mjs"));
        assert!(
            !fresh.zygote
                && !fresh.zygote_precollect
                && !fresh.rolling_lanes
                && !fresh.shared_controller
        );
        let no_selection = opt_out("--no-test-selection");
        assert!(!no_selection.test_selection && !no_selection.zygote_precollect);
        assert!(no_selection.zygote && no_selection.rolling_lanes);
        let no_precollect = opt_out("--no-zygote-precollect");
        assert!(!no_precollect.zygote_precollect && no_precollect.zygote);
        assert!(no_precollect.rolling_lanes && no_precollect.test_selection);
        let no_rolling = opt_out("--no-rolling-lanes");
        assert!(!no_rolling.rolling_lanes && no_rolling.zygote_precollect);
        let no_zygote = opt_out("--no-zygote");
        assert!(!no_zygote.zygote && !no_zygote.zygote_precollect && no_zygote.rolling_lanes);

        for (positive, negative) in [
            ("--test-selection", "--no-test-selection"),
            ("--zygote-precollect", "--no-zygote-precollect"),
            ("--rolling-lanes", "--no-rolling-lanes"),
        ] {
            assert!(
                parse_on(true, &["--workers", "2", positive, negative])
                    .err()
                    .unwrap()
                    .contains("cannot be combined")
            );
        }
        for flag in [
            "--no-test-selection",
            "--no-zygote-precollect",
            "--no-rolling-lanes",
        ] {
            assert!(HELP.contains(flag));
        }
    }

    #[test]
    fn deadlines_are_derived_unless_an_explicit_timeout_fixes_them() {
        let derived = parse_on(true, &[]).unwrap().unwrap().deadlines;
        assert_eq!(derived, deadlines::Deadlines::default());
        assert_eq!(derived.fixed_ms, None);
        assert_eq!(derived.baseline_ms, deadlines::DEFAULT_BASELINE_TIMEOUT_MS);
        // `--timeout-ms` keeps its meaning: every job, baselines included.
        let fixed = parse_on(true, &["--timeout-ms", "5000"])
            .unwrap()
            .unwrap()
            .deadlines;
        assert_eq!((fixed.fixed_ms, fixed.baseline_ms), (Some(5000), 5000));
        // The baseline has a flag of its own, which wins for the baseline only.
        let both = parse_on(
            true,
            &["--timeout-ms", "5000", "--baseline-timeout-ms", "90000"],
        )
        .unwrap()
        .unwrap()
        .deadlines;
        assert_eq!((both.fixed_ms, both.baseline_ms), (Some(5000), 90000));
        let tuned = parse_on(
            true,
            &["--timeout-factor", "2.5", "--timeout-constant-ms", "0"],
        )
        .unwrap()
        .unwrap()
        .deadlines;
        assert_eq!((tuned.factor, tuned.constant_ms), (2.5, 0));
        // The CPU budget of a lane is a default: a deadline the user chose stands alone.
        assert_eq!(
            parse_on(true, &[])
                .unwrap()
                .unwrap()
                .deadlines
                .lane_cpu_constant_ms,
            Some(deadlines::DEFAULT_LANE_CPU_CONSTANT_MS)
        );
        assert_eq!(tuned.lane_cpu_constant_ms, None);
        assert_eq!(both.lane_cpu_constant_ms, None);
        for (args, message) in [
            (
                &["--timeout-ms", "0"][..],
                "--timeout-ms must be 1..86400000",
            ),
            (
                &["--baseline-timeout-ms", "0"][..],
                "--baseline-timeout-ms must be 1..86400000",
            ),
            (
                &["--baseline-timeout-ms", "86400001"][..],
                "--baseline-timeout-ms must be 1..86400000",
            ),
            (
                &["--timeout-factor", "0.5"][..],
                "--timeout-factor must be 1..",
            ),
            (
                &["--timeout-factor", "NaN"][..],
                "--timeout-factor must be 1..",
            ),
            (
                &["--timeout-factor", "x"][..],
                "--timeout-factor must be a number",
            ),
            (
                &["--timeout-constant-ms", "86400001"][..],
                "--timeout-constant-ms must be 0..86400000",
            ),
        ] {
            assert!(
                parse_on(true, args).err().unwrap().contains(message),
                "{args:?}"
            );
        }
    }

    #[test]
    fn automatic_modes_are_skipped_silently_and_explicit_ones_error() {
        // One worker has no shared controller.
        let single = parse_on(true, &["--workers", "1"]).unwrap().unwrap();
        assert!(single.zygote && !single.zygote_precollect && !single.rolling_lanes);
        // A host without the zygote still gets rolling lanes.
        let other = parse_on(false, &["--workers", "2"]).unwrap().unwrap();
        assert!(!other.zygote && !other.zygote_precollect && other.rolling_lanes);
        assert_eq!(other.zygote_off_reason.as_deref(), Some("not Linux"));
        assert!(other.modes_summary.contains("zygote=off (auto: not Linux)"));
        // Explicit requests keep today's errors.
        for (args, message) in [
            (
                &["--no-zygote", "--zygote-precollect"][..],
                "--zygote-precollect requires the zygote",
            ),
            (
                &["--no-test-selection", "--zygote-precollect"][..],
                "--zygote-precollect requires --test-selection",
            ),
            (
                &["--execution", "fresh", "--zygote-precollect"][..],
                "--zygote-precollect requires the zygote",
            ),
            (
                &["--workers", "1", "--rolling-lanes"][..],
                "--rolling-lanes requires the shared controller",
            ),
            (
                &[
                    "--workers",
                    "2",
                    "--no-shared-controller",
                    "--rolling-lanes",
                ][..],
                "--rolling-lanes requires the shared controller",
            ),
            (
                &["--workers", "2", "--execution", "fresh", "--rolling-lanes"][..],
                "--rolling-lanes requires the shared controller",
            ),
        ] {
            assert!(
                parse_on(true, args).err().unwrap().contains(message),
                "{args:?}"
            );
        }
        assert!(
            parse_on(
                true,
                &["--workers", "2", "--rolling-lanes", "--zygote-precollect"]
            )
            .is_ok()
        );
        // Older serialized options predate the fields.
        let mut legacy =
            serde_json::to_value(parse_on(true, &["--workers", "2"]).unwrap().unwrap()).unwrap();
        for field in ["zygote_precollect", "rolling_lanes", "modes_summary"] {
            legacy.as_object_mut().unwrap().remove(field);
        }
        let legacy = serde_json::from_value::<Options>(legacy).unwrap();
        assert!(!legacy.zygote_precollect && !legacy.rolling_lanes);
    }

    #[test]
    fn production_budget_maps_to_the_adapter_limit() {
        assert_eq!(REQUEST_LIMIT - REQUEST_HEADROOM, 7 * 1024 * 1024);
        assert_eq!(
            request_limit(REQUEST_LIMIT - REQUEST_HEADROOM),
            REQUEST_LIMIT
        );
    }

    #[test]
    fn a_coverage_file_is_read_only_when_it_is_a_private_regular_file_in_the_directory() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let directory = tempfile::tempdir().unwrap();
        let write = |name: &str, body: &str, mode: u32| {
            let path = directory.path().join(name);
            fs::write(&path, body).unwrap();
            fs::set_permissions(&path, fs::Permissions::from_mode(mode)).unwrap();
        };
        let body = r#"{"complete":true,"tests":[{"id":"t","file":"/a.test.ts","name":"n"}],
            "hits":[{"mutantId":"m","tests":[],"outsideTest":false,"testRanges":[[0,0]]}],
            "reasons":[]}"#;
        write("coverage-1-0.json", body, 0o600);
        let loaded = load_coverage_file(directory.path(), "coverage-1-0.json").unwrap();
        assert_eq!(loaded.tests.len(), 1);
        assert_eq!(loaded.hits[0].test_ranges, [[0, 0]]);

        let refused = |name: &str| load_coverage_file(directory.path(), name).unwrap_err();
        // A name with a directory part, or a hidden one, is never opened.
        assert!(refused("../coverage-1-0.json").starts_with("invalid-coverage-file"));
        assert!(refused(".coverage").starts_with("invalid-coverage-file"));
        // A link, even to a good file, is not followed.
        symlink(
            directory.path().join("coverage-1-0.json"),
            directory.path().join("link.json"),
        )
        .unwrap();
        assert!(refused("link.json").starts_with("invalid-coverage-file"));
        // Others must not be able to write it.
        write("shared.json", body, 0o666);
        assert!(refused("shared.json").contains("private regular file"));
        // A directory, a missing file and malformed JSON are refused, not trusted.
        fs::create_dir(directory.path().join("folder.json")).unwrap();
        assert!(refused("folder.json").starts_with("invalid-coverage-file"));
        assert!(refused("missing.json").starts_with("invalid-coverage-file"));
        write("garbage.json", "{\"complete\":", 0o600);
        assert!(refused("garbage.json").contains("malformed"));
        // Unknown fields are as unwelcome as in an inline payload.
        write(
            "extra.json",
            r#"{"complete":true,"tests":[],"hits":[],"reasons":[],"x":1}"#,
            0o600,
        );
        assert!(refused("extra.json").contains("malformed"));
    }

    #[test]
    fn coverage_inventory_is_validated_before_subset_projection() {
        use oximut_core::{Hit, TestIdentity};
        let root = std::env::current_dir().unwrap();
        let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/main.rs");
        let inventory = vec!["a".to_string(), "b".to_string()];
        let tests = Tests {
            passed: 1,
            failed: 0,
            skipped: 0,
        };
        let mut coverage = Coverage {
            complete: true,
            tests: vec![TestIdentity {
                id: "t".into(),
                file: file.to_string_lossy().into_owned(),
                name: "test".into(),
                duration_ms: None,
            }],
            hits: vec![
                Hit {
                    mutant_id: "a".into(),
                    tests: vec!["t".into()],
                    outside_test: false,
                    ..Default::default()
                },
                Hit {
                    mutant_id: "b".into(),
                    tests: vec![],
                    outside_test: false,
                    ..Default::default()
                },
            ],
            reasons: vec![],
            unprobed: BTreeMap::new(),
            hit_counts: None,
            module_evaluations: None,
        };
        validate_coverage(&coverage, &inventory, &root, &tests).unwrap();
        let selected = BTreeSet::from(["a"]);
        coverage
            .hits
            .retain(|hit| selected.contains(hit.mutant_id.as_str()));
        assert_eq!(coverage.hits.len(), 1);
        assert_eq!(
            validate_coverage(&coverage, &inventory, &root, &tests).unwrap_err(),
            "invalid-coverage-inventory"
        );
        coverage.hits.push(oximut_core::Hit {
            mutant_id: "bogus".into(),
            tests: vec![],
            outside_test: false,
            ..Default::default()
        });
        assert!(validate_coverage(&coverage, &inventory, &root, &tests).is_err());
        assert!(validate_coverage(&coverage, &["a".into(), "a".into()], &root, &tests).is_err());
    }

    #[test]
    fn probe_lookup_matches_any_exact_transform_in_unsorted_probes() {
        let module = |file: &str, code: &str, map: u32| Mutation {
            id: "probe".into(),
            file: file.into(),
            code: code.into(),
            map: serde_json::json!({"line": map}).into(),
        };
        let probes = [
            module("a/b.ts", "one", 1),
            module("a.ts", "two", 2),
            module("a/b.ts", "three", 3),
        ];
        let matches = probe_lookup(&probes);
        for probe in &probes {
            let mut resident = probe.clone();
            resident.id = "resident".into();
            assert!(matches(&resident));
        }
        assert!(!matches(&module("a/b.ts", "one", 3)));
        assert!(!matches(&module("a/b.ts", "three", 1)));
        assert!(!matches(&module("missing.ts", "two", 2)));
        assert!(!probe_lookup(&[])(&probes[0]));
    }

    #[test]
    fn resident_groups_fit_the_budget_with_a_duplicate_member() {
        let module = |file: &str, bytes: usize| Mutation {
            id: "__oximut_resident__".into(),
            file: file.into(),
            code: "x".repeat(bytes).into(),
            map: serde_json::json!({}).into(),
        };
        let modules = vec![module("/a", 100), module("/b", 100), module("/c", 1000)];
        let sizes: Vec<_> = modules.iter().map(encoded_len).collect();
        fn files(groups: &[Vec<Mutation>]) -> Vec<Vec<&str>> {
            groups
                .iter()
                .map(|group| group.iter().map(|m| m.file.as_str()).collect())
                .collect()
        }
        // Everything fits once: one group, as in the common case.
        let all = sizes.iter().sum::<usize>() + sizes[2];
        assert_eq!(
            files(&plan_groups(modules.clone(), all)),
            vec![vec!["/a", "/b", "/c"]]
        );
        // One byte short splits before the member that overflows.
        assert_eq!(
            files(&plan_groups(modules.clone(), all - 1)),
            vec![vec!["/a", "/b"], vec!["/c"]]
        );
        // A module too large to share a request still gets its own group.
        let pair = sizes[0] + sizes[1] + sizes[0].max(sizes[1]);
        assert!(pair < sizes[2]);
        assert_eq!(
            files(&plan_groups(modules.clone(), pair)),
            vec![vec!["/a", "/b"], vec!["/c"]]
        );
        assert_eq!(
            files(&plan_groups(modules, 1)),
            vec![vec!["/a"], vec!["/b"], vec!["/c"]]
        );
        assert!(plan_groups(vec![], 1).is_empty());
    }

    #[test]
    fn seeded_shuffle_is_reproducible_and_preserves_every_item() {
        let mut a: Vec<_> = (0..100).collect();
        let mut b = a.clone();
        let mut c = a.clone();
        shuffle(&mut a, 42);
        shuffle(&mut b, 42);
        shuffle(&mut c, 43);
        assert_eq!(a, b);
        assert_ne!(a, c);
        a.sort();
        assert_eq!(a, (0..100).collect::<Vec<_>>());
        shuffle::<u8>(&mut [], 0);
    }

    #[test]
    fn bounded_response_reader_rejects_oversize_and_stale_evidence() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("response.json");
        let request = Request {
            lanes: None,
            protocol: PROTOCOL,
            run_id: "run".into(),
            job_id: "job".into(),
            generation: 2,
            kind: "baseline".into(),
            root: "/".into(),
            config: "/config".into(),
            deadline_ms: 100,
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
        fs::write(&path, vec![b' '; 1_048_577]).unwrap();
        assert!(
            read_response(&path, &request)
                .unwrap_err()
                .contains("1 MiB")
        );
        let mut response = infrastructure(&request, "failure");
        response.generation = 1;
        fs::write(&path, serde_json::to_vec(&response).unwrap()).unwrap();
        assert!(
            read_response(&path, &request)
                .unwrap_err()
                .contains("stale")
        );
    }
}
