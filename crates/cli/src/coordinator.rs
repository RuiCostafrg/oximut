//! Native persistent execution coordinator for the reference Vitest adapter.
//!
//! The Rust slot (a subreaper) drives `m2-worker.ts` over a dedicated Node IPC
//! channel, replacing the `m2-runner.mjs` relay and the `supervisor.py`
//! subreaper. It keeps their contract: per-job deadlines that include
//! controller start-up, input-change controller recycling, at most 50 jobs per
//! controller, retirement after timeouts and infrastructure errors, post-job
//! leak detection from fresh broad discovery, and identity-verified cleanup
//! (pidfd) that must prove every owned process exited and was reaped.
// Linux-only parsers (stat/smaps/Pss) are unused on macOS; they stay unit-tested.
#![cfg_attr(target_os = "macos", allow(dead_code))]
use super::*;
use sha2::{Digest, Sha256};
use std::os::fd::AsRawFd;
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::process::Child;
use std::sync::Mutex;

const MAX_JOBS_PER_CONTROLLER: usize = 50;
/// Controller replies carry at most a 1 MiB result plus a small envelope.
const MAX_MESSAGE_BYTES: usize = 1024 * 1024 + 16 * 1024;
const MAX_RESPONSE_BYTES: usize = 1024 * 1024;
const OUTPUT_BYTES: usize = 32 * 1024;
/// Shutdown is bounded: a graceful close reply, the controller's exit, then
/// verified cleanup. The scheduler gives a slot `SHUTDOWN_MS` to finish all three.
const CLOSE_MS: u64 = 3_000;
/// How long a controller that has acknowledged `close` and disconnected may take to
/// disappear. Its own work is done by then (it exits within a few milliseconds of the
/// disconnect), so what remains is the operating system tearing the process down. Traced
/// on macOS CI runners, the median is 25 to 60 ms per job, and one of about 1,300
/// shutdowns took 999 ms between the controller's exit handler and the parent seeing
/// the exit. A second would then declare a healthy controller dead and invalidate the
/// run's evidence; Linux has shown no such tail.
const EXIT_MS: u64 = if cfg!(target_os = "macos") {
    4_000
} else {
    1_000
};
const CLEANUP_MS: u64 = 2_000;
/// The scheduler's bound for one slot's shutdown (7 s on Linux), with a second
/// of margin over the three phases above.
pub const SHUTDOWN_MS: u64 = CLOSE_MS + EXIT_MS + CLEANUP_MS + 1_000;
/// Vitest resolves a run before its pool has awaited fork termination, so the
/// last test fork may still be exiting when the reply arrives. Owned
/// processes get this long (within the job deadline) to exit before leak
/// verification; any that remain are leaks and retire the controller.
const EXIT_GRACE_MS: u64 = 500;
/// Timestamps on coarse filesystems (FAT: 2 s) can hide a same-tick rewrite.
const TIMESTAMP_ALLOWANCE: Duration = Duration::from_secs(2);

/// The reference persistent adapter is executed natively by driving its
/// sibling controller; any other adapter keeps the file-protocol relay.
pub fn native_worker(adapter: &Path) -> Option<PathBuf> {
    let worker = adapter.with_file_name("m2-worker.ts");
    (adapter.file_name()? == "m2-runner.mjs" && worker.is_file()).then_some(worker)
}

/// `--import` takes a specifier, so a path goes to it as a `file:` URL. A path
/// that is not valid UTF-8 has no such URL: the preload is skipped and Node's
/// own TypeScript stripping applies.
fn file_url(path: &Path) -> Option<String> {
    path.to_str()?;
    let mut url = String::from("file://");
    for &byte in path.as_os_str().as_encoded_bytes() {
        if byte.is_ascii_alphanumeric() || b"/-._~".contains(&byte) {
            url.push(char::from(byte));
        } else {
            url.push_str(&format!("%{byte:02X}"));
        }
    }
    Some(url)
}

// ---------------------------------------------------------------------------
// Identity-verified signalling.

#[cfg(not(target_os = "macos"))]
use wait::pidfd_open;

#[cfg(any(target_os = "linux", target_os = "android"))]
fn pidfd_signal(fd: &std::os::fd::OwnedFd, signal: libc::c_int) -> std::io::Result<()> {
    let result = unsafe {
        libc::syscall(
            libc::SYS_pidfd_send_signal,
            fd.as_raw_fd(),
            signal,
            std::ptr::null::<libc::siginfo_t>(),
            0,
        )
    };
    if result < 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(())
}

/// macOS has no pidfd: identity-bound signalling degrades to an identity re-read
/// immediately before `kill(2)`, which leaves only the window between those two
/// calls in which the PID could be reused.
#[cfg(target_os = "macos")]
fn probe_pidfd() -> Result<(), String> {
    Ok(())
}

/// Both syscalls can be denied independently (e.g. by seccomp); test each.
#[cfg(not(target_os = "macos"))]
fn probe_pidfd() -> Result<(), String> {
    let fd = pidfd_open(std::process::id())
        .map_err(|error| format!("pidfd identity-bound signalling unavailable: {error}"))?;
    pidfd_signal(&fd, 0)
        .map_err(|error| format!("pidfd identity-bound signalling unavailable: {error}"))
}

/// Signal only the generation pinned before its identity was re-read. A
/// numeric kill after an identity check can hit a reused PID; a pidfd opened
/// first pins the generation, and a signal after its exit fails with ESRCH.
#[cfg(target_os = "macos")]
fn signal_verified(pid: u32, start: u64) {
    if processes::identity(pid)
        .ok()
        .flatten()
        .is_some_and(|(_, current)| current == start)
    {
        unsafe {
            libc::kill(pid as libc::pid_t, libc::SIGKILL);
        }
    }
}

#[cfg(not(target_os = "macos"))]
fn signal_verified(pid: u32, start: u64) {
    let Ok(fd) = pidfd_open(pid) else {
        return; // Gone, or unverifiable: never fall back to kill(2).
    };
    if processes::identity(pid)
        .ok()
        .flatten()
        .is_some_and(|(_, current)| current == start)
    {
        let _ = pidfd_signal(&fd, libc::SIGKILL);
    }
}

/// Every descendant of this slot. Only the controller tree lives under it, and
/// as a subreaper it adopts every orphan, so this is the complete owned set.
/// Strict: an unreadable process table is a verification failure, never an
/// empty (clean-looking) tree.
#[cfg(target_os = "macos")]
fn owned() -> Result<BTreeMap<u32, u64>, String> {
    let discover = || {
        let pids = processes::mac::list_pids().map_err(|error| error.to_string())?;
        let mut table = BTreeMap::new();
        for pid in pids {
            let mut attempts = 0;
            let info = loop {
                match processes::mac::bsd_info(pid) {
                    // Most unreadable processes are foreign system daemons: skip
                    // them at once. Only one in a group this run started is worth
                    // a retry (it may be caught mid-exec), and else fails.
                    Err(error)
                        if error.kind() == std::io::ErrorKind::PermissionDenied
                            && processes::mac::in_owned_group(pid)
                            && attempts < 3 =>
                    {
                        attempts += 1;
                        std::thread::sleep(Duration::from_millis(1));
                    }
                    other => break other,
                }
            };
            match info {
                Ok(Some(info)) => {
                    table.insert(pid, processes::mac::attributed(pid, &info));
                }
                Ok(None) => {}
                Err(error)
                    if error.kind() == std::io::ErrorKind::PermissionDenied
                        && !processes::mac::in_owned_group(pid) => {}
                Err(error) => {
                    return Err(format!(
                        "process identity unavailable for PID {pid}: {error}"
                    ));
                }
            }
        }
        processes::ProcessTable::collect(table.keys().map(|&pid| Ok(Some(pid))), |pid| {
            Ok(table.get(&pid).copied())
        })
        .map(|table| table.descendants(std::process::id()))
    };
    discover().map_err(|error| format!("owned-process verification unavailable: {error}"))
}

#[cfg(not(target_os = "macos"))]
fn owned() -> Result<BTreeMap<u32, u64>, String> {
    let discover = || {
        let entries = fs::read_dir("/proc").map_err(|error| error.to_string())?;
        let pids = entries.map(|entry| {
            entry
                .map(|entry| entry.file_name().to_string_lossy().parse::<u32>().ok())
                .map_err(|error| error.to_string())
        });
        strict_owned(
            pids,
            |pid| processes::read_proc(format!("/proc/{pid}/stat")),
            std::process::id(),
        )
    };
    discover().map_err(|error| format!("owned-process verification unavailable: {error}"))
}

/// Unlike accounting's best-effort discovery, verification must not lose a
/// descendant because its identity could not be read. Permission-denied stats
/// belong to foreign processes on hardened hosts; owned stats are readable.
fn strict_owned(
    pids: impl IntoIterator<Item = Result<Option<u32>, String>>,
    mut read: impl FnMut(u32) -> std::io::Result<String>,
    root: u32,
) -> Result<BTreeMap<u32, u64>, String> {
    let mut table = BTreeMap::new();
    for pid in pids {
        let Some(pid) = pid? else { continue };
        let stat = match read(pid) {
            Ok(stat) => stat,
            Err(error)
                if matches!(
                    error.kind(),
                    std::io::ErrorKind::NotFound | std::io::ErrorKind::PermissionDenied
                ) || error.raw_os_error() == Some(libc::ESRCH) =>
            {
                continue;
            }
            Err(error) => {
                return Err(format!(
                    "process identity unavailable for PID {pid}: {error}"
                ));
            }
        };
        // Same field positions and final ')' handling as processes::identity.
        let identity = || {
            let mut fields = stat.rsplit_once(')')?.1.split_whitespace();
            let parent = fields.nth(1)?.parse::<u32>().ok()?;
            let start = fields.nth(17)?.parse::<u64>().ok()?;
            Some((parent, start))
        };
        table.insert(
            pid,
            identity().ok_or_else(|| format!("invalid process identity for PID {pid}"))?,
        );
    }
    // Reuse the shared pure projection only after every identity was verified.
    processes::ProcessTable::collect(table.keys().map(|&pid| Ok(Some(pid))), |pid| {
        Ok(table.get(&pid).copied())
    })
    .map(|table| table.descendants(root))
}

/// Cheap polling view of the owned tree for exit waits; never used to
/// conclude cleanup or the absence of leaks.
fn owned_hint() -> BTreeMap<u32, u64> {
    let root = std::process::id();
    match processes::ProcessTable::read_tree(root) {
        Ok(Some(table)) => table.descendants(root),
        _ => descendants(root),
    }
}

// ---------------------------------------------------------------------------
// Controller input fingerprint.

#[derive(Clone, Debug, PartialEq)]
struct Entry {
    path: PathBuf,
    size: u64,
    modified: Option<SystemTime>,
    changed: (i64, i64),
    /// Content hash, taken while timestamps could hide a same-tick write
    /// and once more in the following snapshot for comparison.
    digest: Option<[u8; 32]>,
    /// Timestamps not strictly older than this snapshot's start minus the
    /// precision allowance: the next snapshot must compare content.
    racy: bool,
}

#[derive(Debug)]
enum TakeError {
    Deadline,
    Io(String),
}

impl From<String> for TakeError {
    fn from(error: String) -> Self {
        TakeError::Io(error)
    }
}

/// Streams a file through SHA-256, checking the job deadline between chunks.
fn hash_file(path: &Path, deadline: Instant) -> Result<[u8; 32], TakeError> {
    let mut file = fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut hasher = Sha256::new();
    let mut chunk = vec![0u8; 1 << 16];
    loop {
        if Instant::now() >= deadline {
            return Err(TakeError::Deadline);
        }
        let read = file
            .read(&mut chunk)
            .map_err(|e| format!("{}: {e}", path.display()))?;
        if read == 0 {
            return Ok(hasher.finalize().into());
        }
        hasher.update(&chunk[..read]);
    }
}

#[derive(Clone, Debug)]
struct Fingerprint {
    root: PathBuf,
    config: PathBuf,
    entries: Vec<Entry>,
    symlink: bool,
}

impl Fingerprint {
    /// Same comparison as the JS relay (path, size, mtime, ctime for every
    /// project input plus the config; any symlink forces a fresh controller),
    /// plus git's racily-clean rule: entries whose timestamps are not strictly
    /// older than a snapshot's start (minus a precision allowance) are hashed
    /// then and in the next snapshot, so an equal-size same-tick rewrite with
    /// restored timestamps still changes the fingerprint.
    fn take(
        root: &Path,
        config: &Path,
        previous: Option<&Fingerprint>,
        deadline: Instant,
    ) -> Result<Self, TakeError> {
        let started = SystemTime::now();
        let mut entries = vec![];
        let mut symlink = false;
        let hashed: BTreeSet<&Path> = previous.map_or_else(BTreeSet::new, |previous| {
            previous
                .entries
                .iter()
                .filter(|entry| entry.racy)
                .map(|entry| entry.path.as_path())
                .collect()
        });
        let cutoff = started
            .checked_sub(TIMESTAMP_ALLOWANCE)
            .unwrap_or(UNIX_EPOCH);
        let mut record = |path: PathBuf, metadata: &fs::Metadata| -> Result<(), TakeError> {
            if Instant::now() >= deadline {
                return Err(TakeError::Deadline);
            }
            use std::os::unix::fs::MetadataExt;
            let modified = metadata.modified().ok();
            let changed = (metadata.ctime(), metadata.ctime_nsec());
            let changed_time = UNIX_EPOCH
                .checked_add(Duration::new(
                    changed.0.max(0) as u64,
                    changed.1.clamp(0, 999_999_999) as u32,
                ))
                .unwrap_or(UNIX_EPOCH);
            let racy = modified.is_none_or(|time| time >= cutoff) || changed_time >= cutoff;
            let digest = if metadata.is_file() && (racy || hashed.contains(path.as_path())) {
                Some(hash_file(&path, deadline)?)
            } else {
                None
            };
            entries.push(Entry {
                path,
                size: metadata.len(),
                modified,
                changed,
                digest,
                racy,
            });
            Ok(())
        };
        let mut pending = vec![root.to_path_buf()];
        while let Some(directory) = pending.pop() {
            let listing =
                fs::read_dir(&directory).map_err(|e| format!("{}: {e}", directory.display()))?;
            for item in listing {
                let item = item.map_err(|e| e.to_string())?;
                let name = item.file_name();
                if [".git", "node_modules", ".oximut"]
                    .iter()
                    .any(|skipped| name == *skipped)
                {
                    continue;
                }
                let path = item.path();
                let metadata =
                    fs::symlink_metadata(&path).map_err(|e| format!("{}: {e}", path.display()))?;
                if metadata.file_type().is_symlink() {
                    symlink = true;
                    record(path, &metadata)?;
                } else if metadata.is_dir() {
                    pending.push(path);
                } else {
                    record(path, &metadata)?;
                }
            }
        }
        let metadata = fs::metadata(config).map_err(|e| format!("{}: {e}", config.display()))?;
        record(config.to_path_buf(), &metadata)?;
        entries.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(Self {
            root: root.to_path_buf(),
            config: config.to_path_buf(),
            entries,
            symlink,
        })
    }

    /// Content hashes taken only by one side do not differ by themselves;
    /// metadata still must match, and a hash present on both sides must match.
    fn same(&self, other: &Fingerprint) -> bool {
        self.root == other.root
            && self.config == other.config
            && self.entries.len() == other.entries.len()
            && self.entries.iter().zip(&other.entries).all(|(a, b)| {
                a.path == b.path
                    && a.size == b.size
                    && a.modified == b.modified
                    && a.changed == b.changed
                    && match (a.digest, b.digest) {
                        (Some(a), Some(b)) => a == b,
                        _ => true,
                    }
            })
    }
}

// ---------------------------------------------------------------------------
// Node IPC channel (JSON serialization: one JSON document per line).

/// Only the new chunk can contain delimiters. Keep the unfinished line across requests.
fn take_messages(buffer: &mut Vec<u8>, chunk: &[u8]) -> Result<Vec<serde_json::Value>, String> {
    let mut messages = vec![];
    for part in chunk.split_inclusive(|&byte| byte == b'\n') {
        // The delimiter counts toward the limit, even when it arrives separately.
        if buffer.len() + part.len() > MAX_MESSAGE_BYTES {
            return Err("controller message exceeds the response limit".into());
        }
        buffer.extend_from_slice(part);
        if let Some(line) = buffer.strip_suffix(b"\n") {
            let message = serde_json::from_slice(line);
            buffer.clear();
            messages.push(message.map_err(|e| format!("malformed controller message: {e}"))?);
        }
    }
    Ok(messages)
}

enum Reply {
    Result(serde_json::Value),
    Error(String),
}

enum Wait {
    Deadline,
    Failed(String),
}

#[derive(Default)]
struct Output {
    text: Vec<u8>,
    truncated: bool,
}

struct Controller {
    child: Child,
    channel: UnixStream,
    buffer: Vec<u8>,
    next_id: u64,
    reuse: String,
    shared_lane_resident: bool,
    baseline: BTreeMap<u32, u64>,
    output: Arc<Mutex<Output>>,
    reaped: bool,
}

fn drain(mut stream: impl Read + Send + 'static, output: Arc<Mutex<Output>>) {
    thread::spawn(move || {
        let mut chunk = [0u8; 8192];
        while let Ok(read) = stream.read(&mut chunk) {
            if read == 0 {
                break;
            }
            let mut output = output.lock().expect("controller output");
            let room = OUTPUT_BYTES.saturating_sub(output.text.len());
            output.text.extend_from_slice(&chunk[..read.min(room)]);
            output.truncated |= read > room;
        }
    });
}

fn poll(fd: i32, events: libc::c_short, timeout: Duration) -> Result<libc::c_short, String> {
    let mut item = libc::pollfd {
        fd,
        events,
        revents: 0,
    };
    let millis = timeout.as_millis().min(i32::MAX as u128) as i32;
    let ready = unsafe { libc::poll(&mut item, 1, millis) };
    if ready < 0 {
        let error = std::io::Error::last_os_error();
        if error.kind() == std::io::ErrorKind::Interrupted {
            return Ok(0);
        }
        return Err(format!("controller channel poll failed: {error}"));
    }
    Ok(if ready == 0 { 0 } else { item.revents })
}

/// Default cap on the controller's V8 semi-spaces, in MiB (see `semi_space_flag`).
const DEFAULT_MAX_SEMI_SPACE_MIB: u64 = 8;

/// The Node flag that bounds the controller's young generation, or none.
///
/// Node grows each of the two semi-spaces to 31 MiB on a busy process and keeps every page it
/// touched, used or not: measured on the controller after a forced collection, 62 MiB resident
/// with nothing in it out of 350 to 440 MiB. An 8 MiB cap cut tslog's peak aggregate Pss by 15%
/// with no change in wall or CPU time. `OXIMUT_MAX_SEMI_SPACE_MIB` overrides the cap (0 leaves
/// Node's default), and the user's own `--max-semi-space-size` in `NODE_OPTIONS` wins. The
/// adapter applies the same rule to the workers (`packages/vitest-adapter/heap-flags.ts`).
fn semi_space_flag(override_mib: Option<&str>, node_options: Option<&str>) -> Option<String> {
    let mib = match override_mib {
        None | Some("") => DEFAULT_MAX_SEMI_SPACE_MIB,
        Some(value) => value.parse::<u64>().ok()?,
    };
    if mib == 0
        || node_options.is_some_and(|options| {
            options
                .split_whitespace()
                .any(|a| a.starts_with("--max-semi-space-size"))
        })
    {
        return None;
    }
    Some(format!("--max-semi-space-size={mib}"))
}

/// Initial old-generation size of the controller's V8 heap, in MiB (see `old_generation_flags`).
const DEFAULT_INITIAL_OLD_SPACE_MIB: u64 = 16;
/// How far the controller's old generation may grow past its live size before V8 collects it.
const DEFAULT_HEAP_GROWING_PERCENT: u64 = 100;

/// The Node flags that keep the controller's old generation near what is live.
///
/// V8 collects the old generation only after it has grown past a floor and a growing factor
/// tuned for throughput: measured on tslog and ufo, the controller's old space reached 80 to
/// 134 MiB with 27 to 45 MiB of it live before a full collection, and the process held that peak
/// for seconds after the collection had freed it. That was the largest process in a small
/// project's peak (430 to 470 MiB Pss of 620 to 780). A 16 MiB floor and a growing percent of 100
/// keep the heap within twice what is live, at about 1% more CPU time (40 and 70 cut a little
/// more memory and cost more: 5% wall on colord-scale at 40). `OXIMUT_INITIAL_OLD_SPACE_MIB` and `OXIMUT_HEAP_GROWING_PERCENT`
/// override the values (0 leaves V8's own), and a flag of the same name in `NODE_OPTIONS`
/// wins.
fn old_generation_flags(
    initial_mib: Option<&str>,
    growing_percent: Option<&str>,
    node_options: Option<&str>,
) -> Vec<String> {
    let value = |raw: Option<&str>, default: u64| match raw {
        None | Some("") => Some(default),
        Some(raw) => raw.parse::<u64>().ok(),
    };
    let own = |name: &str| {
        node_options.is_some_and(|options| options.split_whitespace().any(|a| a.starts_with(name)))
    };
    let mut flags = vec![];
    if let Some(mib) = value(initial_mib, DEFAULT_INITIAL_OLD_SPACE_MIB)
        && mib > 0
        && !own("--initial-old-space-size")
    {
        flags.push(format!("--initial-old-space-size={mib}"));
    }
    if let Some(percent) = value(growing_percent, DEFAULT_HEAP_GROWING_PERCENT)
        && percent > 0
        && !own("--heap-growing-percent")
    {
        flags.push(format!("--heap-growing-percent={percent}"));
    }
    flags
}

impl Controller {
    fn spawn(options: &Options, worker: &Path) -> Result<Self, String> {
        probe_pidfd()?;
        let (ours, theirs) = UnixStream::pair().map_err(|e| format!("controller channel: {e}"))?;
        let fd = theirs.as_raw_fd();
        let mut command = Command::new("node");
        if let Some(flag) = semi_space_flag(
            env::var("OXIMUT_MAX_SEMI_SPACE_MIB").ok().as_deref(),
            env::var("NODE_OPTIONS").ok().as_deref(),
        ) {
            command.arg(flag);
        }
        command.args(old_generation_flags(
            env::var("OXIMUT_INITIAL_OLD_SPACE_MIB").ok().as_deref(),
            env::var("OXIMUT_HEAP_GROWING_PERCENT").ok().as_deref(),
            env::var("NODE_OPTIONS").ok().as_deref(),
        ));
        let prestrip = worker.with_file_name("prestrip.mjs");
        if prestrip.is_file()
            && let Some(url) = file_url(&prestrip)
        {
            command.arg(format!("--import={url}"));
        }
        command
            .arg(worker)
            .current_dir(&options.root)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .env("NODE_CHANNEL_FD", fd.to_string())
            .env("NODE_CHANNEL_SERIALIZATION_MODE", "json")
            .env("OXIMUT_BUDGETED", "1")
            .env("RAYON_NUM_THREADS", "1")
            .env("UV_THREADPOOL_SIZE", "1")
            .process_group(0);
        if options.zygote {
            command.env("OXIMUT_ZYGOTE", "1");
        } else {
            command.env_remove("OXIMUT_ZYGOTE");
        }
        // The child keeps its channel end at the same descriptor number.
        unsafe {
            command.pre_exec(move || {
                if libc::fcntl(fd, libc::F_SETFD, 0) < 0 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
        let mut child = command
            .spawn()
            .map_err(|e| format!("could not start Vitest controller: {e}"))?;
        processes::register_group(child.id());
        drop(theirs);
        ours.set_nonblocking(true)
            .map_err(|e| format!("controller channel: {e}"))?;
        let output = Arc::new(Mutex::new(Output::default()));
        if let Some(stdout) = child.stdout.take() {
            drain(stdout, output.clone());
        }
        if let Some(stderr) = child.stderr.take() {
            drain(stderr, output.clone());
        }
        Ok(Self {
            child,
            channel: ours,
            buffer: vec![],
            next_id: 0,
            reuse: String::new(),
            shared_lane_resident: false,
            baseline: BTreeMap::new(),
            output,
            reaped: false,
        })
    }

    fn diagnostics(&self) -> String {
        let output = self.output.lock().expect("controller output");
        let mut text = String::from_utf8_lossy(&output.text).into_owned();
        if output.truncated {
            text.push_str("\n[controller output truncated]");
        }
        text
    }

    fn send(
        &mut self,
        id: u64,
        command: &str,
        args: &serde_json::Value,
        deadline: Instant,
    ) -> Result<(), Wait> {
        let bytes = encode_message(id, command, args).map_err(|e| Wait::Failed(e.to_string()))?;
        let mut written = 0;
        while written < bytes.len() {
            match self.channel.write(&bytes[written..]) {
                Ok(0) => return Err(Wait::Failed("Controller channel closed".into())),
                Ok(count) => written += count,
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    let now = Instant::now();
                    if now >= deadline {
                        return Err(Wait::Deadline);
                    }
                    poll(
                        self.channel.as_raw_fd(),
                        libc::POLLOUT,
                        (deadline - now).min(Duration::from_millis(50)),
                    )
                    .map_err(Wait::Failed)?;
                }
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
                Err(error) => {
                    return Err(Wait::Failed(format!("Controller channel closed: {error}")));
                }
            }
        }
        Ok(())
    }

    /// One request, bounded by `deadline`; only the matching reply counts.
    fn request(
        &mut self,
        command: &str,
        args: &serde_json::Value,
        deadline: Instant,
    ) -> Result<Reply, Wait> {
        self.next_id += 1;
        let id = self.next_id;
        self.send(id, command, args, deadline)?;
        let mut chunk = [0u8; 65536];
        loop {
            let count = match self.channel.read(&mut chunk) {
                Ok(0) => {
                    // Never block on the child here; cleanup reaps it.
                    let status = self.child.try_wait().ok().flatten();
                    self.reaped |= status.is_some();
                    return Err(Wait::Failed(format!(
                        "Controller exited ({})",
                        status.map_or_else(|| "channel closed".into(), |s| s.to_string())
                    )));
                }
                Ok(count) => count,
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    let now = Instant::now();
                    if now >= deadline {
                        return Err(Wait::Deadline);
                    }
                    poll(
                        self.channel.as_raw_fd(),
                        libc::POLLIN,
                        (deadline - now).min(Duration::from_millis(100)),
                    )
                    .map_err(Wait::Failed)?;
                    continue;
                }
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(error) => {
                    return Err(Wait::Failed(format!("Controller channel closed: {error}")));
                }
            };
            for message in take_messages(&mut self.buffer, &chunk[..count]).map_err(Wait::Failed)? {
                if message.get("protocol") != Some(&serde_json::json!(1))
                    || message.get("id").and_then(serde_json::Value::as_u64) != Some(id)
                {
                    continue;
                }
                // A reply that arrives after the deadline is never accepted.
                if Instant::now() >= deadline {
                    return Err(Wait::Deadline);
                }
                if let Some(error) = message.get("error") {
                    return Ok(Reply::Error(
                        error.as_str().unwrap_or("controller error").into(),
                    ));
                }
                return Ok(Reply::Result(
                    message
                        .get("result")
                        .cloned()
                        .unwrap_or(serde_json::Value::Null),
                ));
            }
        }
    }

    /// Verified cleanup of the whole controller tree within its own bound.
    /// Success requires every owned process to have exited and been reaped.
    fn terminate(&mut self) -> Result<(), String> {
        let deadline = Instant::now() + Duration::from_millis(CLEANUP_MS);
        // The unreaped direct child pins its PID; descendants are signalled
        // individually through verified identities below.
        if !self.reaped {
            let _ = self.child.kill();
        }
        loop {
            if !self.reaped && self.child.try_wait().ok().flatten().is_some() {
                self.reaped = true;
            }
            // Reap adopted orphans; only owned processes are our children.
            loop {
                let pid = unsafe { libc::waitpid(-1, std::ptr::null_mut(), libc::WNOHANG) };
                if pid <= 0 {
                    break;
                }
                if pid as u32 == self.child.id() {
                    self.reaped = true;
                }
            }
            let remaining = owned()?;
            if remaining.is_empty() && self.reaped {
                return Ok(());
            }
            for (&pid, &start) in &remaining {
                signal_verified(pid, start);
            }
            if Instant::now() >= deadline {
                return Err(format!(
                    "Incomplete owned-process cleanup: {} processes survived",
                    remaining.len()
                ));
            }
            // Orphans become this subreaper's children: reaped at the top.
            wait::any_exit_owned(
                remaining.iter().map(|(&pid, &start)| (pid, start)),
                deadline,
                Duration::from_millis(5),
                true,
            );
        }
    }

    /// Graceful close, falling back to verified cleanup. Either way, success
    /// requires an empty owned tree afterwards; `Ok(Some(why))` reports that the
    /// controller had to be killed (it did not close gracefully) and why.
    fn close(mut self) -> Result<Option<String>, String> {
        let started = Instant::now();
        let deadline = started + Duration::from_millis(CLOSE_MS);
        let graceful = match self.request("close", &serde_json::json!({}), deadline) {
            Ok(Reply::Result(_)) => {
                let replied = started.elapsed();
                let _ = self.channel.shutdown(std::net::Shutdown::Both);
                let exit_by = Instant::now() + Duration::from_millis(EXIT_MS);
                let exited = wait::child_exit(&mut self.child, exit_by)
                    .ok()
                    .flatten()
                    .is_some();
                self.reaped |= exited;
                (!exited).then(|| {
                    format!(
                        "no exit within {EXIT_MS} ms of the close reply, which took {} ms",
                        replied.as_millis()
                    )
                })
            }
            Ok(Reply::Error(error)) => Some(format!("close was refused: {error}")),
            Err(Wait::Deadline) => Some(format!("no close reply within {CLOSE_MS} ms")),
            Err(Wait::Failed(error)) => Some(format!("close failed: {error}")),
        };
        self.terminate().map(|()| graceful)
    }
}

// ---------------------------------------------------------------------------
// Jobs.

fn empty(request: &Request, outcome: TestOutcome, error: impl Into<String>) -> Response {
    let mut response = infrastructure(request, error);
    response.outcome = outcome;
    response
}

/// The JS relay's envelope: request identity plus the controller's result,
/// with at most eight errors of at most 2048 characters, within 1 MiB.
fn envelope(request: &Request, result: serde_json::Value) -> Result<Response, String> {
    let serde_json::Value::Object(mut fields) = result else {
        return Err("controller result is not an object".into());
    };
    if let Some(serde_json::Value::Array(errors)) = fields.get_mut("errors") {
        errors.truncate(8);
        for error in errors.iter_mut() {
            if let serde_json::Value::String(text) = error {
                *text = text.chars().take(2048).collect();
            }
        }
    }
    fields.insert("protocol".into(), request.protocol.into());
    fields.insert("runId".into(), request.run_id.clone().into());
    fields.insert("jobId".into(), request.job_id.clone().into());
    fields.insert("generation".into(), request.generation.into());
    let value = serde_json::Value::Object(fields);
    if encoded_len(&value) > MAX_RESPONSE_BYTES {
        return Err("Response exceeds 1 MiB".into());
    }
    let response: Response =
        serde_json::from_value(value).map_err(|e| format!("malformed controller result: {e}"))?;
    // The CLI validates every slot response again; checking here retires an
    // untrusted controller before its result leaves the slot.
    response.validate(request)?;
    Ok(response)
}

pub struct Coordinator {
    worker: PathBuf,
    controller: Option<Controller>,
    fingerprint: Option<Fingerprint>,
    jobs: usize,
    pub reuse_modes: BTreeSet<String>,
    /// Controllers started and jobs run, reported as reuse evidence.
    pub controllers_started: usize,
    pub jobs_run: usize,
    /// Precollect templates the controller found unfit to fork from.
    pub ineligible: Ineligible,
    /// Set when cleanup could not prove the slot owns nothing: no later job
    /// may run beside processes that may have survived.
    poisoned: Option<String>,
}

impl Coordinator {
    pub fn new(worker: PathBuf) -> Self {
        Self {
            worker,
            controller: None,
            fingerprint: None,
            jobs: 0,
            reuse_modes: BTreeSet::new(),
            controllers_started: 0,
            jobs_run: 0,
            ineligible: Ineligible::default(),
            poisoned: None,
        }
    }

    /// Retires the controller. Only a failed verified cleanup is an error
    /// (and poisons the slot); `Ok(Some(why))` means it had to be killed.
    fn close(&mut self) -> Result<Option<String>, String> {
        let closed = self.controller.take().map_or(Ok(None), Controller::close);
        if let Err(error) = &closed {
            self.poisoned.get_or_insert_with(|| error.clone());
        }
        closed
    }

    /// Verified cleanup of a controller that never joined the coordinator.
    fn discard(&mut self, mut controller: Controller) -> Result<(), String> {
        let cleaned = controller.terminate();
        if let Err(error) = &cleaned {
            self.poisoned.get_or_insert_with(|| error.clone());
        }
        cleaned
    }

    /// Retire the controller and report `response`, unless cleanup fails:
    /// then ownership is uncertain and the job is an infrastructure error.
    fn retire_with(&mut self, request: &Request, response: Response) -> Response {
        match self.close() {
            Ok(_) => response,
            Err(error) => infrastructure(request, error),
        }
    }

    /// Experimental, behind --zygote: admit declared helpers to the leak
    /// baseline. Each must be a live direct child of the controller;
    /// everything else is still verified as a leak, and shutdown still reaps
    /// the whole tree.
    fn admit_helpers(&mut self, helpers: &[u32]) -> Result<(), String> {
        let controller = self.controller.as_mut().expect("controller");
        let parent = controller.child.id();
        for &pid in helpers {
            match processes::identity(pid)? {
                Some((ppid, start)) if ppid == parent => {
                    controller.baseline.insert(pid, start);
                }
                _ => {
                    return Err(format!(
                        "resident helper {pid} is not a live child of the controller"
                    ));
                }
            }
        }
        Ok(())
    }

    /// Processes owned now that were not owned when the controller started.
    /// A test fork can exit during enumeration: an empty second scan alone
    /// cannot prove disappearance, so every observed PID is checked too.
    fn leaked(&self, deadline: Instant) -> Result<bool, Wait> {
        let baseline = &self.controller.as_ref().expect("controller").baseline;
        let check = || {
            if Instant::now() >= deadline {
                Err(Wait::Deadline)
            } else {
                Ok(())
            }
        };
        // Let exiting test forks finish (bounded); a process still present
        // afterwards is judged by the strict verification below.
        // Wakes as each exits rather than on a fixed interval; their parent
        // (the controller) reaps them, so this slot never reaps here.
        let grace = (Instant::now() + Duration::from_millis(EXIT_GRACE_MS)).min(deadline);
        loop {
            let exiting: Vec<(u32, u64)> = owned_hint()
                .into_iter()
                .filter(|(pid, start)| baseline.get(pid) != Some(start))
                .collect();
            if exiting.is_empty() || Instant::now() >= grace {
                break;
            }
            wait::any_exit_owned(exiting, grace, Duration::from_millis(2), false);
        }
        let unexpected = || -> Result<Vec<(u32, u64)>, Wait> {
            Ok(owned()
                .map_err(Wait::Failed)?
                .into_iter()
                .filter(|(pid, start)| baseline.get(pid) != Some(start))
                .collect())
        };
        check()?;
        let observed = unexpected()?;
        check()?;
        if observed.is_empty() {
            return Ok(false);
        }
        if !unexpected()?.is_empty() {
            return Ok(true);
        }
        for &(pid, start) in &observed {
            check()?;
            if still_owned(pid, start) {
                return Ok(true);
            }
        }
        check()?;
        // A fork by an exiting process can be missed while it is reparented
        // mid-scan; every observed process is now gone, so rescan once more.
        Ok(!unexpected()?.is_empty())
    }

    pub fn run(&mut self, options: &Options, request: &Request) -> Response {
        self.run_inner(options, request, false)
    }

    pub fn warm(&mut self, options: &Options, request: &Request) -> Response {
        self.run_inner(options, request, true)
    }

    fn run_inner(&mut self, options: &Options, request: &Request, warm: bool) -> Response {
        let started = Instant::now();
        let deadline = started + Duration::from_millis(request.deadline_ms);
        let timeout = |message: &str| empty(request, TestOutcome::Timeout, message);
        // A timeout counts as a detected mutant, so a mutant whose tests never started
        // is a failure of the run instead.
        let unstarted = |message: &str| {
            if request.kind == "mutant" {
                infrastructure(request, message)
            } else {
                timeout(message)
            }
        };
        if let Some(error) = &self.poisoned {
            return infrastructure(
                request,
                format!("slot cleanup could not be verified earlier: {error}"),
            );
        }
        let snapshot = match Fingerprint::take(
            &options.root,
            &options.config,
            self.fingerprint.as_ref(),
            deadline,
        ) {
            Ok(snapshot) => snapshot,
            // A timed-out job always retires its controller.
            Err(TakeError::Deadline) => {
                return self.retire_with(
                    request,
                    unstarted("Job deadline exceeded before the tests started"),
                );
            }
            Err(TakeError::Io(error)) => {
                let failure = infrastructure(request, error);
                return self.retire_with(request, failure);
            }
        };
        let changed = self
            .fingerprint
            .as_ref()
            .is_none_or(|previous| !previous.same(&snapshot));
        if (snapshot.symlink || changed || self.jobs >= MAX_JOBS_PER_CONTROLLER)
            && let Err(error) = self.close()
        {
            return infrastructure(request, error);
        }
        let symlink = snapshot.symlink;
        self.fingerprint = Some(snapshot);
        if Instant::now() >= deadline {
            return self.retire_with(
                request,
                unstarted("Job deadline exceeded before the tests started"),
            );
        }
        let mut initialize_args = None;
        if self.controller.is_none() {
            let args = match initialization_args(request) {
                Ok(args) => args,
                Err(error) => return infrastructure(request, error.to_string()),
            };
            let mut controller = match Controller::spawn(options, &self.worker) {
                Ok(controller) => controller,
                Err(error) => return infrastructure(request, error),
            };
            self.controllers_started += 1;
            let failure = match controller.request("initialize", &args, deadline) {
                Ok(Reply::Result(initialized)) => {
                    let pool_ok = match request.pool.as_deref() {
                        Some("threads") => {
                            initialized.get("pool").and_then(serde_json::Value::as_str)
                                == Some("threads")
                        }
                        _ => initialized
                            .get("pool")
                            .and_then(serde_json::Value::as_str)
                            .is_none_or(|pool| pool == "forks"),
                    };
                    if !pool_ok {
                        Some(infrastructure(
                            request,
                            "controller initialize result pool does not match requested pool",
                        ))
                    } else {
                        match initialized.get("reuse").and_then(serde_json::Value::as_str) {
                            Some(reuse) => {
                                controller.reuse = if symlink {
                                    "fresh: symlink inputs require fresh evaluation".into()
                                } else {
                                    reuse.into()
                                };
                                controller.shared_lane_resident =
                                    supports_shared_lane_resident(&initialized);
                                None
                            }
                            None => Some(infrastructure(
                                request,
                                "controller initialize result must contain a string reuse",
                            )),
                        }
                    }
                }
                Ok(Reply::Error(error)) | Err(Wait::Failed(error)) => Some(infrastructure(
                    request,
                    format!("{error}\n{}", controller.diagnostics()),
                )),
                Err(Wait::Deadline) => Some(unstarted(
                    "Controller initialization timed out after verified cleanup",
                )),
            };
            if let Some(failure) = failure {
                return match self.discard(controller) {
                    Ok(()) => failure,
                    Err(error) => infrastructure(request, error),
                };
            }
            controller.baseline = match owned() {
                Ok(baseline) => baseline,
                Err(error) => {
                    let _ = self.discard(controller);
                    return infrastructure(request, error);
                }
            };
            self.reuse_modes.insert(controller.reuse.clone());
            self.jobs = 0;
            self.controller = Some(controller);
            // A single job's run repeats these arguments; a lane batch's adds its lanes.
            initialize_args = request.lanes.is_none().then_some(args);
        }
        let controller = self.controller.as_mut().expect("controller");
        if warm && controller.reuse != "controller" {
            return self.retire_with(
                request,
                infrastructure(request, "spare controller cannot be reused"),
            );
        }
        let (command, mut args) = match encode_controller_run(
            request,
            warm,
            controller.shared_lane_resident,
            initialize_args,
        ) {
            Ok(encoded) => encoded,
            Err(error) => return infrastructure(request, error.to_string()),
        };
        charge_lane_startup(&mut args, started.elapsed());
        if Instant::now() >= deadline {
            return self.retire_with(
                request,
                unstarted("Job deadline exceeded before the tests started"),
            );
        }
        let reply = controller.request(command, &serde_json::json!({ "request": args }), deadline);
        if !warm {
            self.jobs += 1;
            self.jobs_run += 1;
        }
        // Long-lived helpers the controller started during this job (a worker
        // zygote). Never part of the result itself.
        let mut helpers = Vec::new();
        let response = match reply {
            Ok(Reply::Result(mut result)) => {
                let declared = take_helpers(&mut result, options.zygote);
                self.ineligible.note(take_ineligible(&mut result));
                if let Err(error) = &declared {
                    Err(error.clone())
                } else if warm
                    && result.get("warmed").and_then(serde_json::Value::as_bool) != Some(true)
                {
                    Err("controller did not acknowledge warm".into())
                } else {
                    if warm && let Some(fields) = result.as_object_mut() {
                        fields.remove("warmed");
                        fields.remove("transformed");
                    }
                    helpers = declared.unwrap_or_default();
                    envelope(request, result)
                }
            }
            Ok(Reply::Error(error)) | Err(Wait::Failed(error)) => Err(error),
            Err(Wait::Deadline) => {
                return self.retire_with(
                    request,
                    timeout("Job deadline exceeded; owned processes reaped"),
                );
            }
        };
        let response = match response {
            Ok(response) => response,
            // Never accept another job on a controller with untrusted state.
            Err(error) => {
                let failure = infrastructure(request, error);
                return self.retire_with(request, failure);
            }
        };
        let lane_failure = lanes_taint_controller(&response);
        let retire = lane_failure
            || matches!(
                response.outcome,
                TestOutcome::Timeout | TestOutcome::InfrastructureError
            )
            || self
                .controller
                .as_ref()
                .is_some_and(|c| c.reuse != "controller");
        if !retire
            && !helpers.is_empty()
            && let Err(error) = self.admit_helpers(&helpers)
        {
            let failure = infrastructure(request, error);
            return self.retire_with(request, failure);
        }
        let leaked = if retire {
            false
        } else {
            match self.leaked(deadline) {
                Ok(leaked) => leaked,
                // Verification may cross the deadline; never publish late.
                Err(Wait::Deadline) => {
                    let late = timeout("Job deadline exceeded during descendant verification");
                    return self.retire_with(request, late);
                }
                Err(Wait::Failed(error)) => {
                    let failure = infrastructure(request, error);
                    return self.retire_with(request, failure);
                }
            }
        };
        if warm && leaked {
            return self.retire_with(
                request,
                infrastructure(request, "warm left owned descendants"),
            );
        }
        // Never publish a result after the deadline, retiring or not.
        if Instant::now() >= deadline {
            let late = timeout("Job deadline exceeded during descendant verification");
            return self.retire_with(request, late);
        }
        // Retiring is not job time: cleanup has its own bound.
        if retire || leaked {
            return self.retire_with(request, response);
        }
        response
    }

    /// Final shutdown: close the controller and prove the slot owns nothing.
    pub fn finish(&mut self) -> Result<(), String> {
        // A controller that must be killed at shutdown invalidates evidence.
        let closed = self.close().and_then(|killed| {
            killed.map_or(Ok(()), |why| {
                Err(format!(
                    "Controller did not close ({why}); owned processes reaped"
                ))
            })
        });
        let deadline = Instant::now() + Duration::from_millis(CLEANUP_MS);
        loop {
            loop {
                let pid = unsafe { libc::waitpid(-1, std::ptr::null_mut(), libc::WNOHANG) };
                if pid <= 0 {
                    break;
                }
            }
            let remaining = owned()?;
            if remaining.is_empty() {
                break;
            }
            for (&pid, &start) in &remaining {
                signal_verified(pid, start);
            }
            if Instant::now() >= deadline {
                return Err("persistent adapter shutdown left owned descendants".into());
            }
            wait::any_exit_owned(
                remaining.iter().map(|(&pid, &start)| (pid, start)),
                deadline,
                Duration::from_millis(5),
                true,
            );
        }
        closed.map_err(|error| format!("persistent adapter shutdown failed: {error}"))
    }
}

impl Drop for Coordinator {
    fn drop(&mut self) {
        let _ = self.finish();
    }
}

/// Remove the controller's `residentHelpers` declaration from a result, so it
/// never reaches result decoding. Declaring helpers needs the opt-in.
fn take_helpers(result: &mut serde_json::Value, opted_in: bool) -> Result<Vec<u32>, String> {
    let Some(declared) = result
        .as_object_mut()
        .and_then(|fields| fields.remove("residentHelpers"))
    else {
        return Ok(vec![]);
    };
    if !opted_in {
        return Err("controller declared resident helpers without opting in".into());
    }
    declared
        .as_array()
        .and_then(|pids| {
            pids.iter()
                .map(|pid| pid.as_u64().and_then(|pid| u32::try_from(pid).ok()))
                .collect()
        })
        .ok_or_else(|| "controller declared malformed resident helpers".into())
}

/// Precollect templates whose collect left state that concurrent forks would
/// share (open handles, files written, child processes, timers), counted with
/// what left it. Such a template is not used: its mutants take the ordinary zygote
/// path, which is correct and only slower.
#[derive(Default)]
pub struct Ineligible {
    templates: usize,
    reasons: BTreeMap<&'static str, BTreeSet<String>>,
}

impl Ineligible {
    fn note(&mut self, reports: Vec<BTreeMap<String, Vec<String>>>) {
        for report in reports {
            self.templates += 1;
            for (key, label) in [
                ("handles", "active handles"),
                ("timers", "timers"),
                ("fsWrites", "fs writes"),
                ("children", "child processes"),
            ] {
                // "Timeout x2" and "mkdtempSync /tmp/x": the kind, without detail.
                let kinds = report
                    .get(key)
                    .into_iter()
                    .flatten()
                    .filter_map(|reason| reason.split_whitespace().next())
                    .map(String::from);
                self.reasons.entry(label).or_default().extend(kinds);
            }
        }
    }

    /// The diagnostic line, if any template was ineligible.
    pub fn summary(&self) -> Option<String> {
        if self.templates == 0 {
            return None;
        }
        let causes: Vec<String> = self
            .reasons
            .iter()
            .filter(|(_, kinds)| !kinds.is_empty())
            .map(|(label, kinds)| {
                format!(
                    "{label}: {}",
                    kinds
                        .iter()
                        .map(String::as_str)
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            })
            .collect();
        let plural = if self.templates == 1 { "" } else { "s" };
        Some(format!(
            "zygote precollect: {} template{plural} ineligible ({}); their mutants used the ordinary zygote path",
            self.templates,
            causes.join("; ")
        ))
    }
}

/// Remove the controller's `precollectIneligible` report from a result:
/// one `{ template, reasons: { handles, timers, fsWrites, children } }` per template.
fn take_ineligible(result: &mut serde_json::Value) -> Vec<BTreeMap<String, Vec<String>>> {
    let Some(reports) = result
        .as_object_mut()
        .and_then(|fields| fields.remove("precollectIneligible"))
    else {
        return vec![];
    };
    reports
        .as_array()
        .into_iter()
        .flatten()
        .map(|report| {
            serde_json::from_value(report.get("reasons").cloned().unwrap_or_default())
                .unwrap_or_default()
        })
        .collect()
}

fn encode_message(id: u64, command: &str, args: &serde_json::Value) -> serde_json::Result<Vec<u8>> {
    let mut bytes = serde_json::to_vec(&serde_json::json!({
        "protocol": 1, "id": id, "command": command, "args": args,
    }))?;
    bytes.push(b'\n');
    Ok(bytes)
}

/// What `initialize` gets. A lane batch goes without its lanes: the controller prepares from
/// the job itself (its mutation and the resident modules), and this message comes before the
/// controller can say that it reads the compact form, so spelling out the lanes would repeat
/// the resident modules once per lane. For a rolling batch that is dozens of copies of several
/// MiB, which this process and the controller then both held at once.
fn initialization_args(request: &Request) -> serde_json::Result<serde_json::Value> {
    if request.lanes.is_none() {
        return serde_json::to_value(request);
    }
    let mut job = request.clone();
    job.lanes = None;
    serde_json::to_value(job)
}

// Private IPC command and exact initialize capability. Older controllers
// continue to receive the original run command with the expanded request.
const SHARED_LANE_RESIDENT: &str = "run-shared-lane-resident-v2";

fn supports_shared_lane_resident(initialized: &serde_json::Value) -> bool {
    initialized
        .get("laneResidentEncoding")
        .and_then(serde_json::Value::as_str)
        == Some(SHARED_LANE_RESIDENT)
}

fn encode_controller_run(
    request: &Request,
    warm: bool,
    shared_lane_resident: bool,
    initialize_args: Option<serde_json::Value>,
) -> serde_json::Result<(&'static str, serde_json::Value)> {
    if !warm
        && shared_lane_resident
        && let Some(wire) = without_duplicate_lane_residents(request)
    {
        drop(initialize_args);
        return Ok((SHARED_LANE_RESIDENT, serde_json::to_value(wire)?));
    }
    let args = match initialize_args {
        Some(args) => args,
        None => serde_json::to_value(request)?,
    };
    Ok((if warm { "warm" } else { "run" }, args))
}

/// Job deadlines include controller start-up. Lanes start counting when the
/// adapter receives them, so they only get what is left of the job's budget,
/// less the time the job allows its lanes to report. A rolling batch's budget
/// covers its lanes one after another, so only a batch of a single round
/// ever has less than a lane's full deadline.
fn charge_lane_startup(args: &mut serde_json::Value, spent: Duration) {
    let spent = u64::try_from(spent.as_millis()).unwrap_or(u64::MAX);
    let job = args
        .get("deadlineMs")
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(u64::MAX);
    let lanes = args
        .get_mut("lanes")
        .and_then(serde_json::Value::as_array_mut);
    for lane in lanes.into_iter().flatten() {
        if let Some(budget) = lane.get("deadlineMs").and_then(serde_json::Value::as_u64) {
            let left = job
                .saturating_sub(crate::scheduler::LANE_REPORT_MS)
                .saturating_sub(spent);
            lane["deadlineMs"] = budget.min(left).max(1).into();
        }
    }
}

/// Whether a lane batch's result leaves the controller in doubt. A lane that failed
/// the infrastructure, or that stopped at its deadline without using the CPU (what a
/// stalled zygote child looks like), does. A lane stopped at its deadline while its
/// worker was running a loop, or answering with the test runner's timeout, is the
/// mutant's own: the adapter killed that worker's tree and checked its exit, and
/// the controller kept running other lanes beside it. Retiring the controller then
/// cost a cold start and every template the batch had built, once per batch.
fn lanes_taint_controller(response: &Response) -> bool {
    response.lanes.as_ref().is_some_and(|lanes| {
        lanes.iter().any(|lane| match lane.outcome {
            TestOutcome::InfrastructureError => true,
            TestOutcome::Timeout => !lane.timeout_kind.is_some_and(TimeoutKind::is_genuine),
            _ => false,
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    #[test]
    fn the_controller_young_generation_is_capped_unless_the_user_chose() {
        assert_eq!(
            semi_space_flag(None, None).as_deref(),
            Some("--max-semi-space-size=8")
        );
        assert_eq!(
            semi_space_flag(Some(""), Some("--no-warnings --max-old-space-size=4096")).as_deref(),
            Some("--max-semi-space-size=8")
        );
        assert_eq!(
            semi_space_flag(Some("4"), None).as_deref(),
            Some("--max-semi-space-size=4")
        );
        // 0, anything unusable and the user's own size leave Node's default alone.
        assert_eq!(semi_space_flag(Some("0"), None), None);
        assert_eq!(semi_space_flag(Some("-1"), None), None);
        assert_eq!(semi_space_flag(Some("many"), None), None);
        assert_eq!(
            semi_space_flag(None, Some("--max-semi-space-size=32 --no-warnings")),
            None
        );
    }

    #[test]
    fn the_controller_old_generation_is_kept_near_its_live_size_unless_the_user_chose() {
        assert_eq!(
            old_generation_flags(None, None, None),
            ["--initial-old-space-size=16", "--heap-growing-percent=100"]
        );
        assert_eq!(
            old_generation_flags(
                Some("32"),
                Some(""),
                Some("--no-warnings --max-old-space-size=4096")
            ),
            ["--initial-old-space-size=32", "--heap-growing-percent=100"]
        );
        // 0 and anything unusable leave V8's own value for that flag.
        assert_eq!(
            old_generation_flags(Some("0"), Some("many"), None),
            Vec::<String>::new()
        );
        assert_eq!(
            old_generation_flags(None, Some("0"), None),
            ["--initial-old-space-size=16"]
        );
        // A flag of the user's own is never overridden.
        assert_eq!(
            old_generation_flags(None, None, Some("--heap-growing-percent=200")),
            ["--initial-old-space-size=16"]
        );
        assert_eq!(
            old_generation_flags(None, None, Some("--initial-old-space-size=256")),
            ["--heap-growing-percent=100"]
        );
    }

    #[test]
    fn only_a_lane_that_could_have_been_a_stalled_worker_taints_the_controller() {
        let base = infrastructure(&request(), "");
        let batch = |lane: Response| Response {
            lanes: Some(vec![empty(&request(), TestOutcome::Failed, ""), lane]),
            ..base.clone()
        };
        let lane = |outcome, kind| {
            let mut lane = empty(&request(), outcome, "");
            lane.timeout_kind = kind;
            lane
        };
        assert!(!lanes_taint_controller(&base));
        assert!(!lanes_taint_controller(&batch(lane(
            TestOutcome::Passed,
            None
        ))));
        // A loop, or the runner's own timeout, is the mutant's.
        assert!(!lanes_taint_controller(&batch(lane(
            TestOutcome::Timeout,
            Some(TimeoutKind::Busy)
        ))));
        assert!(!lanes_taint_controller(&batch(lane(
            TestOutcome::Timeout,
            Some(TimeoutKind::TestTimeout)
        ))));
        // A worker that sat idle, or one nothing is known about, may be a stalled fork.
        assert!(lanes_taint_controller(&batch(lane(
            TestOutcome::Timeout,
            Some(TimeoutKind::Idle)
        ))));
        assert!(lanes_taint_controller(&batch(lane(
            TestOutcome::Timeout,
            None
        ))));
        assert!(lanes_taint_controller(&batch(lane(
            TestOutcome::InfrastructureError,
            None
        ))));
    }

    #[test]
    fn ineligible_templates_are_counted_and_named_by_kind_only() {
        let mut result = json!({
            "outcome": "skipped",
            "precollectIneligible": [
                { "template": "[\"/a\"]", "reasons": {
                    "handles": ["Timeout x2"], "timers": [],
                    "fsWrites": ["mkdtempSync /tmp/secret", "writeFileSync /tmp/other"],
                    "children": [] } },
                { "template": "[\"/b\"]", "reasons": {
                    "handles": ["TCPServerWrap"], "timers": ["setTimeout"], "fsWrites": [],
                    "children": ["spawn node"] } },
            ],
        });
        let mut ineligible = Ineligible::default();
        assert_eq!(ineligible.summary(), None);
        ineligible.note(take_ineligible(&mut result));
        assert!(result.get("precollectIneligible").is_none(), "{result}");
        assert_eq!(
            ineligible.summary().unwrap(),
            "zygote precollect: 2 templates ineligible (active handles: TCPServerWrap, Timeout; \
             child processes: spawn; fs writes: mkdtempSync, writeFileSync; timers: setTimeout); \
             their mutants used the ordinary zygote path"
        );
        // A malformed report still counts as an ineligible template.
        let mut malformed = json!({ "precollectIneligible": [{ "reasons": 7 }] });
        let mut other = Ineligible::default();
        other.note(take_ineligible(&mut malformed));
        assert!(other.summary().unwrap().contains("1 template ineligible"));
    }

    fn stat(parent: u32, start: u64) -> String {
        // Include spaces and ')' in comm to exercise the final-delimiter rule.
        let mut fields = vec!["0".to_string(); 20];
        fields[0] = "S".into();
        fields[1] = parent.to_string();
        fields[19] = start.to_string();
        format!("42 (name ) with spaces) {}", fields.join(" "))
    }

    #[test]
    fn strict_scan_classifies_errors_and_projects_descendants() {
        use std::io::{Error, ErrorKind};
        let table = strict_owned(
            [Ok(None), Ok(Some(1)), Ok(Some(2)), Ok(Some(3)), Ok(Some(4))],
            |pid| match pid {
                1 => Err(Error::from(ErrorKind::NotFound)),
                2 => Err(Error::from(ErrorKind::PermissionDenied)),
                3 => Err(Error::from_raw_os_error(libc::ESRCH)),
                4 => Ok(stat(10, 40)),
                _ => unreachable!(),
            },
            10,
        )
        .unwrap();
        assert_eq!(table, BTreeMap::from([(4, 40)]));
        for kind in [
            ErrorKind::Interrupted,
            ErrorKind::InvalidData,
            ErrorKind::Other,
        ] {
            let error = strict_owned([Ok(Some(4))], |_| Err(Error::from(kind)), 10).unwrap_err();
            assert!(error.contains("process identity unavailable for PID 4"));
        }
        for malformed in ["invalid".to_string(), stat(10, 40).replace("40", "bad")] {
            assert!(
                strict_owned([Ok(Some(4))], |_| Ok(malformed.clone()), 10)
                    .unwrap_err()
                    .contains("invalid process identity for PID 4")
            );
        }
        assert_eq!(
            strict_owned([Err("directory entry".into())], |_| unreachable!(), 10).unwrap_err(),
            "directory entry"
        );
        let data = BTreeMap::from([
            (10, (1, 100)),
            (20, (10, 200)),
            (15, (20, 300)),
            (30, (10, 400)),
            (40, (10, 500)),
            (90, (1, 600)),
            (91, (90, 700)),
        ]);
        let project = |root| {
            strict_owned(
                data.keys().map(|&pid| Ok(Some(pid))),
                |pid| {
                    let (parent, start) = data[&pid];
                    Ok(stat(parent, start))
                },
                root,
            )
            .unwrap()
        };
        assert_eq!(
            project(10),
            BTreeMap::from([(15, 300), (20, 200), (30, 400), (40, 500)])
        );
        assert_eq!(project(20), BTreeMap::from([(15, 300)]));
        assert!(project(15).is_empty());
    }

    #[test]
    fn messages_split_on_lines_and_report_malformed_json() {
        let mut buffer = vec![];
        let messages = take_messages(&mut buffer, b"{\"id\":1}\n{\"id\":2}\n{\"id\":").unwrap();
        assert_eq!(
            messages,
            vec![serde_json::json!({"id": 1}), serde_json::json!({"id": 2})]
        );
        assert_eq!(buffer, b"{\"id\":");
        assert_eq!(
            take_messages(&mut buffer, b"3}\n").unwrap(),
            vec![serde_json::json!({"id": 3})]
        );
        assert!(buffer.is_empty());
        assert!(take_messages(&mut buffer, b"{bad").unwrap().is_empty());
        assert!(
            take_messages(&mut buffer, b"\n")
                .unwrap_err()
                .starts_with("malformed controller message")
        );
    }

    #[test]
    fn fragmented_messages_count_the_newline_toward_the_limit() {
        let mut buffer = vec![];
        let mut line = vec![b' '; MAX_MESSAGE_BYTES - 1];
        line[0] = b'1';
        for part in line.chunks(256) {
            assert!(take_messages(&mut buffer, part).unwrap().is_empty());
        }
        assert_eq!(
            take_messages(&mut buffer, b"\n").unwrap(),
            vec![serde_json::json!(1)]
        );
        assert!(buffer.is_empty());
        line.push(b' ');
        assert!(take_messages(&mut buffer, &line).unwrap().is_empty());
        for suffix in [b"\n", b" "] {
            assert_eq!(
                take_messages(&mut buffer.clone(), suffix).unwrap_err(),
                "controller message exceeds the response limit"
            );
        }
    }

    #[test]
    fn lanes_only_get_what_is_left_of_the_job_budget() {
        let mut args = serde_json::json!({
            "deadlineMs": 6000,
            "lanes": [{ "deadlineMs": 5000 }, { "deadlineMs": 5000 }],
        });
        charge_lane_startup(&mut args, Duration::from_millis(1500));
        assert_eq!(args["deadlineMs"], 6000);
        assert_eq!(args["lanes"][0]["deadlineMs"], 3500);
        assert_eq!(args["lanes"][1]["deadlineMs"], 3500);
        charge_lane_startup(&mut args, Duration::from_secs(60));
        assert_eq!(args["lanes"][1]["deadlineMs"], 1);
    }

    #[test]
    fn rolling_lanes_keep_their_full_deadline_when_the_batch_has_room() {
        // Three rounds of 5 s lanes and their 1 s to report: the lanes' own
        // deadline is untouched by 1.5 s of start-up, as the first round's would be
        // if it had the whole job to itself.
        let mut args = serde_json::json!({
            "deadlineMs": 18000,
            "lanes": [{ "deadlineMs": 5000 }, { "deadlineMs": 5000 }],
        });
        charge_lane_startup(&mut args, Duration::from_millis(1500));
        assert_eq!(args["lanes"][0]["deadlineMs"], 5000);
        // Only what the job lacks is taken from them.
        charge_lane_startup(&mut args, Duration::from_secs(16));
        assert_eq!(args["lanes"][1]["deadlineMs"], 1000);
    }

    #[test]
    fn controller_run_compacts_only_negotiated_identical_arcs() {
        let mut first = request();
        first.kind = "mutant".into();
        first.mutation = Some(Mutation {
            id: first.job_id.clone(),
            file: "/p/module.ts".into(),
            code: "export const n = 1; // é\n".into(),
            map: json!({"version": 3, "sources": ["é\".ts"], "mappings": "AAAA"}).into(),
        });
        first.resident = Some(Arc::new(vec![first.mutation.clone().unwrap()]));
        first.selection = Some(
            serde_json::from_value(json!({
                "mode": "files", "files": ["/p/a.test.ts"], "selectedTests": 2,
                "totalTests": 4, "expectedSkipped": 1, "reasons": [],
            }))
            .unwrap(),
        );
        let mut second = first.clone();
        second.job_id = "j2".into();
        second.generation += 1;
        second.mutation.as_mut().unwrap().id = second.job_id.clone();
        let mut batch = first.clone();
        batch.deadline_ms += 1000;
        batch.lanes = Some(vec![first.clone(), second]);
        let expanded = serde_json::to_value(&batch).unwrap();
        let capable = supports_shared_lane_resident(&json!({
            "reuse": "controller", "laneResidentEncoding": SHARED_LANE_RESIDENT,
        }));
        assert!(capable);

        // The controller is initialized from the job alone, never from its lanes.
        let mut job = batch.clone();
        job.lanes = None;
        assert_eq!(
            initialization_args(&batch).unwrap(),
            serde_json::to_value(&job).unwrap()
        );
        assert_eq!(
            initialization_args(&first).unwrap(),
            serde_json::to_value(&first).unwrap()
        );

        // Reusing expanded args is safe for fallback.
        for reply in [
            json!({"reuse": "controller"}),
            json!({"laneResidentEncoding": true}),
            json!({"laneResidentEncoding": "run-shared-lane-resident-v1"}),
        ] {
            assert!(!supports_shared_lane_resident(&reply));
            for initialized in [None, Some(expanded.clone())] {
                assert_eq!(
                    encode_controller_run(
                        &batch,
                        false,
                        supports_shared_lane_resident(&reply),
                        initialized
                    )
                    .unwrap(),
                    ("run", expanded.clone()),
                );
            }
        }
        assert_eq!(
            encode_controller_run(&batch, true, capable, None).unwrap(),
            ("warm", expanded.clone()),
        );

        for initialized in [None, Some(expanded.clone())] {
            let (command, mut compact) =
                encode_controller_run(&batch, false, capable, initialized).unwrap();
            assert_eq!(command, SHARED_LANE_RESIDENT);
            assert!(
                compact["lanes"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .all(|lane| lane.get("resident").is_none())
            );
            assert_eq!(compact["resident"], expanded["resident"]);
            let resident = compact["resident"].clone();
            for lane in compact["lanes"].as_array_mut().unwrap() {
                lane["resident"] = resident.clone();
                // A lane's mutation is its file's resident module: sent as a reference.
                assert_eq!(lane["mutation"]["code"], "");
                assert!(lane["mutation"]["map"].is_null());
                let module = &resident[0];
                lane["mutation"]["code"] = module["code"].clone();
                lane["mutation"]["map"] = module["map"].clone();
            }
            let mut expected = expanded.clone();
            charge_lane_startup(&mut compact, Duration::from_millis(3));
            charge_lane_startup(&mut expected, Duration::from_millis(3));
            assert_eq!(compact, expected);
            assert_eq!(compact["deadlineMs"], 1010);
            assert_eq!(compact["lanes"][1]["deadlineMs"], 7);
        }

        let mut equal_copy = batch.clone();
        let lane = &mut equal_copy.lanes.as_mut().unwrap()[1];
        lane.resident = Some(Arc::new(lane.resident.as_deref().unwrap().clone()));
        let mut changed_map = equal_copy.clone();
        let changed_modules = Arc::make_mut(
            changed_map.lanes.as_mut().unwrap()[1]
                .resident
                .as_mut()
                .unwrap(),
        );
        Arc::make_mut(&mut changed_modules[0].map)["mappings"] = json!("AACA");
        let mut missing = batch.clone();
        missing.lanes.as_mut().unwrap()[1].resident = None;
        let mut empty_residents = batch.clone();
        let empty_set = Arc::new(Vec::new());
        empty_residents.resident = Some(empty_set.clone());
        for lane in empty_residents.lanes.as_mut().unwrap() {
            lane.resident = Some(empty_set.clone());
        }
        let mut empty = batch;
        empty.lanes = Some(Vec::new());
        for fallback in [
            first,
            equal_copy,
            changed_map,
            missing,
            empty_residents,
            empty,
        ] {
            assert_eq!(
                encode_controller_run(&fallback, false, capable, None).unwrap(),
                ("run", serde_json::to_value(fallback).unwrap()),
            );
        }
    }

    #[test]
    fn colord_controller_wire_sizes() {
        // The benchmark's instrumenter and declared source/family scopes.
        // Fixed IPC metadata makes this a reproducible byte count.
        let corpus =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../benchmarks/real-project/colord");
        let root = Path::new("/work/colord");
        for (manifest, count, widths) in [
            ("workload.json", 10, &[4][..]),
            ("workload-scale.json", 206, &[2, 4][..]),
        ] {
            let workload: Value =
                serde_json::from_slice(&fs::read(corpus.join(manifest)).unwrap()).unwrap();
            // The workload pins its families, so its modules carry only those.
            let families: oximut_instrument::Families = workload["families"]
                .as_array()
                .unwrap()
                .iter()
                .map(|family| family.as_str().unwrap().to_string())
                .collect();
            let mut modules = Vec::new();
            let mut mutants = Vec::new();
            for file in workload["mutate"].as_array().unwrap() {
                let file = file.as_str().unwrap();
                let (generated, _) = oximut_instrument::generate_switched_probed(
                    file,
                    &root.join(file),
                    &fs::read_to_string(corpus.join(file)).unwrap(),
                    &families,
                )
                .unwrap();
                assert!(
                    !generated
                        .diagnostics
                        .iter()
                        .any(|d| d.contains("switching fallback"))
                );
                // A file with no selected mutant contributes no resident module.
                if let Some(first) = generated.mutants.first() {
                    modules.push(Mutation {
                        id: "__oximut_resident__".into(),
                        file: first.file.clone(),
                        code: first.code.clone(),
                        map: first.map.clone(),
                    });
                }
                mutants.extend(generated.mutants);
            }
            assert_eq!(mutants.len(), count);
            let mut groups = plan_groups(modules, REQUEST_LIMIT - REQUEST_HEADROOM);
            assert_eq!(groups.len(), 1);
            let resident = Arc::new(groups.pop().unwrap());
            let jobs: Vec<_> = mutants
                .into_iter()
                .take(4)
                .enumerate()
                .map(|(index, m)| {
                    let mut job = request();
                    job.run_id = "12345-1780000000000000000".into();
                    job.job_id = m.id.clone();
                    job.generation = index as u64 + 1;
                    job.kind = "mutant".into();
                    job.root = "/work/colord".into();
                    job.config = "/work/colord/vitest.config.ts".into();
                    job.deadline_ms = 30_000;
                    job.mutation = Some(Mutation {
                        id: m.id,
                        file: m.file,
                        code: m.code,
                        map: m.map,
                    });
                    job.resident = Some(resident.clone());
                    job.selection = Some(
                        serde_json::from_value(json!({
                            "mode": "files", "files": ["/work/colord/tests/colord.test.ts"],
                            "selectedTests": 50, "totalTests": 102, "reasons": [],
                        }))
                        .unwrap(),
                    );
                    job
                })
                .collect();
            for &width in widths {
                let mut batch = jobs[0].clone();
                batch.workers = Some(width);
                batch.deadline_ms = 31_000;
                batch.lanes = Some(jobs[..width].to_vec());
                let bytes = |capable| {
                    let (command, mut args) =
                        encode_controller_run(&batch, false, capable, None).unwrap();
                    charge_lane_startup(&mut args, Duration::from_millis(20));
                    encode_message(3, command, &json!({ "request": args }))
                        .unwrap()
                        .len()
                };
                let (expanded, compact) = (bytes(false), bytes(true));
                let resident_bytes = encoded_len(&*resident);
                // Each lane also drops its mutation's module, leaving a reference.
                let referenced: usize = jobs[..width]
                    .iter()
                    .map(|job| {
                        let m = job.mutation.as_ref().unwrap();
                        encoded_len(m) - encoded_len(&resident_reference(m))
                    })
                    .sum();
                assert_eq!(
                    expanded - compact,
                    width * (resident_bytes + ",\"resident\":".len()) + referenced
                        - (SHARED_LANE_RESIDENT.len() - "run".len())
                );
                assert!(compact * 3 < expanded * 2);
                println!(
                    "{manifest} {width} lanes: {} modules, {resident_bytes} resident bytes, {expanded} -> {compact} IPC bytes",
                    resident.len()
                );
            }
        }
    }

    fn request() -> Request {
        serde_json::from_value(serde_json::json!({
            "protocol": 1, "runId": "r", "jobId": "j", "generation": 3,
            "kind": "baseline", "root": "/p", "config": "/p/c", "deadlineMs": 10,
            "mutation": null
        }))
        .unwrap()
    }

    #[test]
    fn envelope_adds_identity_and_truncates_errors() {
        let errors: Vec<_> = (0..10)
            .map(|i| format!("{i}{}", "x".repeat(3000)))
            .collect();
        let response = envelope(
            &request(),
            serde_json::json!({
                "outcome": "failed", "tests": {"passed": 0, "failed": 1, "skipped": 0},
                "errors": errors,
            }),
        )
        .unwrap();
        assert_eq!((response.job_id.as_str(), response.generation), ("j", 3));
        assert_eq!(response.errors.len(), 8);
        assert!(response.errors.iter().all(|e| e.chars().count() == 2048));
        assert!(envelope(&request(), serde_json::json!([])).is_err());
        // Semantic validation: a pass without passing tests is not evidence.
        let empty_pass = serde_json::json!({
            "outcome": "passed", "tests": {"passed": 0, "failed": 0, "skipped": 0}, "errors": [],
        });
        assert!(
            envelope(&request(), empty_pass)
                .unwrap_err()
                .contains("passing response")
        );
        assert!(
            envelope(
                &request(),
                serde_json::json!({"outcome": "passed", "unknown": 1})
            )
            .is_err()
        );
        let huge = serde_json::json!({
            "outcome": "passed", "tests": {"passed": 1, "failed": 0, "skipped": 0},
            "errors": [], "coverage": {"complete": false, "tests": [], "hits": [],
            "reasons": ["x".repeat(MAX_RESPONSE_BYTES)]},
        });
        assert!(envelope(&request(), huge).unwrap_err().contains("1 MiB"));
    }

    #[test]
    fn reference_adapter_runs_natively_and_others_keep_the_relay() {
        let directory = tempfile::tempdir().unwrap();
        let runner = directory.path().join("m2-runner.mjs");
        fs::write(&runner, "").unwrap();
        assert_eq!(native_worker(&runner), None, "the controller must exist");
        fs::write(directory.path().join("m2-worker.ts"), "").unwrap();
        assert_eq!(
            native_worker(&runner),
            Some(directory.path().join("m2-worker.ts"))
        );
        assert_eq!(native_worker(&directory.path().join("adapter.mjs")), None);
    }

    #[test]
    fn file_urls_percent_encode_and_reject_non_utf8() {
        assert_eq!(
            file_url(Path::new("/spaced dir/pre#strip%20.mjs")).as_deref(),
            Some("file:///spaced%20dir/pre%23strip%2520.mjs")
        );
        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStrExt;
            let path = std::ffi::OsStr::from_bytes(b"/adapter/prestrip-\xff.mjs");
            assert_eq!(file_url(Path::new(path)), None);
        }
    }

    fn far() -> Instant {
        Instant::now() + Duration::from_secs(60)
    }

    #[test]
    fn fingerprint_stops_at_the_job_deadline() {
        let root = tempfile::tempdir().unwrap();
        let config = root.path().join("vitest.config.ts");
        fs::write(&config, "export default {}").unwrap();
        assert!(matches!(
            Fingerprint::take(root.path(), &config, None, Instant::now()),
            Err(TakeError::Deadline)
        ));
        let big = root.path().join("big.bin");
        fs::write(&big, vec![7u8; 3 << 16]).unwrap();
        assert_eq!(
            hash_file(&big, far()).ok(),
            Some(Sha256::digest(fs::read(&big).unwrap()).into())
        );
        assert!(matches!(
            hash_file(&big, Instant::now()),
            Err(TakeError::Deadline)
        ));
    }

    #[test]
    fn fingerprint_detects_same_size_rewrites_with_restored_timestamps() {
        let root = tempfile::tempdir().unwrap();
        let config = root.path().join("vitest.config.ts");
        fs::write(&config, "export default {}").unwrap();
        let source = root.path().join("source.ts");
        fs::write(&source, "export const value = 1;").unwrap();
        fs::create_dir(root.path().join("node_modules")).unwrap();
        fs::write(root.path().join("node_modules/ignored.js"), "a").unwrap();
        let first = Fingerprint::take(root.path(), &config, None, far()).unwrap();
        // Freshly written files are racy and therefore hashed.
        assert!(first.entries.iter().all(|e| e.racy && e.digest.is_some()));
        assert!(
            first
                .entries
                .iter()
                .all(|e| !e.path.starts_with(root.path().join("node_modules")))
        );
        let unchanged = Fingerprint::take(root.path(), &config, Some(&first), far()).unwrap();
        assert!(first.same(&unchanged));
        // Equal size, restored mtime: only the content hash can tell. ctime
        // cannot be restored by user code, so compare against a snapshot whose
        // recorded ctime is copied over to model a coarse-timestamp filesystem.
        let modified = fs::metadata(&source).unwrap().modified().unwrap();
        fs::write(&source, "export const value = 2;").unwrap();
        fs::File::options()
            .write(true)
            .open(&source)
            .unwrap()
            .set_modified(modified)
            .unwrap();
        let mut rewritten =
            Fingerprint::take(root.path(), &config, Some(&unchanged), far()).unwrap();
        for (entry, before) in rewritten.entries.iter_mut().zip(&unchanged.entries) {
            entry.changed = before.changed;
        }
        assert!(
            !unchanged.same(&rewritten),
            "same-tick rewrite must change the fingerprint"
        );
        // Without a content hash on both sides the metadata alone decides.
        let mut stale = rewritten.clone();
        for entry in &mut stale.entries {
            entry.digest = None;
        }
        assert!(unchanged.same(&stale));
        std::os::unix::fs::symlink(&source, root.path().join("link.ts")).unwrap();
        assert!(
            Fingerprint::take(root.path(), &config, None, far())
                .unwrap()
                .symlink
        );
    }
}
