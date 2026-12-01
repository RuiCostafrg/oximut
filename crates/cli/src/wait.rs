//! Event waits that replace fixed sleeps on the job path: readiness of channel
//! descriptors (`poll(2)`) and process exits (pidfd). Every wait is bounded by
//! the caller's deadline, and callers re-check their own state after waking,
//! so an early or spurious wake-up is always safe.
use std::os::fd::{AsRawFd, OwnedFd, RawFd};
use std::process::{Child, ExitStatus};
use std::thread;
use std::time::{Duration, Instant};

#[cfg(any(target_os = "linux", target_os = "android"))]
pub fn pidfd_open(pid: u32) -> std::io::Result<OwnedFd> {
    use std::os::fd::FromRawFd;
    let fd = unsafe { libc::syscall(libc::SYS_pidfd_open, pid as libc::c_int, 0) };
    if fd < 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(unsafe { OwnedFd::from_raw_fd(fd as i32) })
}
#[cfg(not(any(target_os = "linux", target_os = "android")))]
pub fn pidfd_open(_: u32) -> std::io::Result<OwnedFd> {
    Err(std::io::ErrorKind::Unsupported.into())
}

fn remaining(until: Instant) -> Duration {
    until.saturating_duration_since(Instant::now())
}

/// `poll(2)` for input on `fds` (hang-ups and errors always count) until one
/// is ready or `until`. Returns each descriptor's `revents`. An interrupted
/// wait returns early with nothing ready, so signal flags are seen promptly.
/// With no descriptors this is an interruptible sleep until `until`.
pub fn readable(fds: &[RawFd], until: Instant) -> std::io::Result<Vec<libc::c_short>> {
    events(fds, libc::POLLIN, until)
}

/// Waits until `fd` accepts output (or hangs up), at most until `until`.
pub fn writable(fd: RawFd, until: Instant) -> std::io::Result<()> {
    events(&[fd], libc::POLLOUT, until).map(drop)
}

fn events(
    fds: &[RawFd],
    events: libc::c_short,
    until: Instant,
) -> std::io::Result<Vec<libc::c_short>> {
    let mut items: Vec<_> = fds
        .iter()
        .map(|&fd| libc::pollfd {
            fd,
            events,
            revents: 0,
        })
        .collect();
    poll(&mut items, until)?;
    Ok(items.iter().map(|item| item.revents).collect())
}

/// Waits on per-descriptor interests, returning early on interruption.
pub fn poll(items: &mut [libc::pollfd], until: Instant) -> std::io::Result<()> {
    // Round up so a sub-millisecond remainder does not become a busy loop.
    let wait = remaining(until);
    let millis = wait
        .as_millis()
        .saturating_add(u128::from(!wait.subsec_nanos().is_multiple_of(1_000_000)))
        .min(i32::MAX as u128) as i32;
    let ready = unsafe { libc::poll(items.as_mut_ptr(), items.len() as libc::nfds_t, millis) };
    if ready < 0 {
        let error = std::io::Error::last_os_error();
        if error.kind() != std::io::ErrorKind::Interrupted {
            return Err(error);
        }
        return Ok(());
    }
    Ok(())
}

/// macOS: the same contract through kqueue `EVFILT_PROC`/`NOTE_EXIT`, because it
/// has no pidfd. Registering a process that already exited fails with ESRCH (or
/// fires at once for a zombie); both are classified like the Linux pidfd cases:
/// gone returns, a zombie wakes the wait only when it is ours to reap.
///
/// A kqueue watches a PID, not a process, so a PID reused between the caller's
/// snapshot and `EV_ADD` would be watched in place of the original. Callers that
/// hold a start time pass it through [`any_exit_owned`]; the generation is then
/// checked on both sides of the registration.
#[cfg(target_os = "macos")]
fn watch_exit(
    pids: impl IntoIterator<Item = (u32, Option<u64>)>,
    until: Instant,
    idle: Duration,
    reaping_ours: bool,
) {
    use crate::processes::mac::bsd_info;
    use std::os::fd::FromRawFd;
    /// A watched PID, judged against the generation the caller saw.
    enum State {
        /// Gone, or reused by a different process.
        Gone,
        /// Present (possibly a zombie), with its real parent.
        Present(u32),
        Unknown,
    }
    fn state(pid: u32, expected: Option<u64>) -> State {
        match bsd_info(pid) {
            Ok(Some(info)) if expected.is_none_or(|start| start == info.start) => {
                State::Present(info.ppid)
            }
            Ok(_) => State::Gone,
            Err(_) => State::Unknown,
        }
    }
    let idle_until = (Instant::now() + idle).min(until);
    let queue = unsafe { libc::kqueue() };
    if queue < 0 {
        thread::sleep(remaining(idle_until));
        return;
    }
    let queue = unsafe { OwnedFd::from_raw_fd(queue) };
    let me = std::process::id();
    // Zombies that another process must reap cannot signal anything new. The
    // real parent decides: `identity` attributes an orphan to this process, which
    // does not make it ours to reap.
    let ours_to_reap = |pid: u32, expected: Option<u64>| {
        reaping_ours
            && match state(pid, expected) {
                State::Present(parent) => parent == me,
                State::Gone | State::Unknown => true,
            }
    };
    let mut watched = std::collections::HashMap::new();
    for (pid, expected) in pids {
        match state(pid, expected) {
            State::Gone => return,
            State::Unknown => {
                thread::sleep(remaining(idle_until));
                return;
            }
            State::Present(_) => {}
        }
        let mut change: libc::kevent = unsafe { std::mem::zeroed() };
        change.ident = pid as libc::uintptr_t;
        change.filter = libc::EVFILT_PROC;
        change.flags = libc::EV_ADD | libc::EV_ONESHOT;
        change.fflags = libc::NOTE_EXIT;
        let rc = unsafe {
            libc::kevent(
                queue.as_raw_fd(),
                &change,
                1,
                std::ptr::null_mut(),
                0,
                std::ptr::null(),
            )
        };
        if rc < 0 {
            match std::io::Error::last_os_error().raw_os_error() {
                // Exited (or never existed): a zombie only counts when ours.
                Some(libc::ESRCH) => {
                    if matches!(state(pid, expected), State::Gone) || ours_to_reap(pid, expected) {
                        return;
                    }
                }
                _ => {
                    thread::sleep(remaining(idle_until));
                    return;
                }
            }
        } else {
            // The PID may have been reused before `EV_ADD`: the registration
            // then watches the wrong process, so let the caller look again.
            if expected.is_some() && !matches!(state(pid, expected), State::Present(_)) {
                return;
            }
            watched.insert(pid, expected);
        }
    }
    // Events already queued belong to processes that had exited by registration
    // (zombies): drain and classify every one before blocking.
    let mut events: [libc::kevent; 32] = unsafe { std::mem::zeroed() };
    let zero = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    loop {
        if watched.is_empty() {
            thread::sleep(remaining(idle_until));
            return;
        }
        let fired = unsafe {
            libc::kevent(
                queue.as_raw_fd(),
                std::ptr::null(),
                0,
                events.as_mut_ptr(),
                events.len() as libc::c_int,
                &zero,
            )
        };
        if fired <= 0 {
            break;
        }
        for event in &events[..fired as usize] {
            let pid = event.ident as u32;
            let Some(expected) = watched.remove(&pid) else {
                continue;
            };
            if ours_to_reap(pid, expected) {
                return;
            }
        }
    }
    let wait = remaining(until);
    let timeout = libc::timespec {
        tv_sec: wait.as_secs() as libc::time_t,
        tv_nsec: wait.subsec_nanos() as libc::c_long,
    };
    // Whatever fires now is an exit of a process that was alive after the drain.
    let rc = unsafe {
        libc::kevent(
            queue.as_raw_fd(),
            std::ptr::null(),
            0,
            events.as_mut_ptr(),
            1,
            &timeout,
        )
    };
    if rc < 0 && std::io::Error::last_os_error().kind() != std::io::ErrorKind::Interrupted {
        thread::sleep(remaining(idle_until));
    }
}

/// [`any_exit`] for processes known by `(pid, start)`: on macOS the wait is bound
/// to that generation, so a PID reused by an unrelated process is not watched in
/// its place. Linux behaves exactly as [`any_exit`].
#[cfg(target_os = "macos")]
pub fn any_exit_owned(
    pids: impl IntoIterator<Item = (u32, u64)>,
    until: Instant,
    idle: Duration,
    reaping_ours: bool,
) {
    watch_exit(
        pids.into_iter().map(|(pid, start)| (pid, Some(start))),
        until,
        idle,
        reaping_ours,
    );
}

#[cfg(not(target_os = "macos"))]
pub fn any_exit_owned(
    pids: impl IntoIterator<Item = (u32, u64)>,
    until: Instant,
    idle: Duration,
    reaping_ours: bool,
) {
    any_exit(
        pids.into_iter().map(|(pid, _)| pid),
        until,
        idle,
        reaping_ours,
    );
}

/// Waits until one of `pids` exits, at most until `until`; see [`any_exit_owned`]
/// for callers that know each process's start time.
#[cfg(target_os = "macos")]
pub fn any_exit(
    pids: impl IntoIterator<Item = u32>,
    until: Instant,
    idle: Duration,
    reaping_ours: bool,
) {
    watch_exit(
        pids.into_iter().map(|pid| (pid, None)),
        until,
        idle,
        reaping_ours,
    );
}

/// Waits until one of `pids` exits, at most until `until`.
///
/// Returns at once when a process is already gone. A process that has exited
/// but is not yet reaped (a zombie) wakes the wait at once only when
/// `reaping_ours` is set and this process is its parent, because the caller
/// will reap it; a zombie that another process must reap cannot signal
/// anything new, so when only such processes remain the wait lasts at most
/// `idle`. Without pidfd support the wait also lasts at most `idle`, which is
/// the fixed sleep this replaces.
#[cfg(not(target_os = "macos"))]
pub fn any_exit(
    pids: impl IntoIterator<Item = u32>,
    until: Instant,
    idle: Duration,
    reaping_ours: bool,
) {
    let idle_until = (Instant::now() + idle).min(until);
    let mut fds = vec![];
    for pid in pids {
        match pidfd_open(pid) {
            Ok(fd) => fds.push((pid, fd)),
            // Already gone: the caller re-checks now.
            Err(error) if error.raw_os_error() == Some(libc::ESRCH) => return,
            Err(_) => {
                thread::sleep(remaining(idle_until));
                return;
            }
        }
    }
    if fds.is_empty() {
        thread::sleep(remaining(idle_until));
        return;
    }
    let raw: Vec<_> = fds.iter().map(|(_, fd)| fd.as_raw_fd()).collect();
    let Ok(now) = readable(&raw, Instant::now()) else {
        thread::sleep(remaining(idle_until));
        return;
    };
    let me = std::process::id();
    let mut live = vec![];
    for ((pid, fd), revents) in fds.iter().zip(now) {
        if revents == 0 {
            live.push(fd.as_raw_fd());
        } else if reaping_ours
            && crate::processes::identity(*pid)
                .ok()
                .flatten()
                .is_none_or(|(parent, _)| parent == me)
        {
            return;
        }
    }
    if live.is_empty() {
        thread::sleep(remaining(idle_until));
        return;
    }
    if readable(&live, until).is_err() {
        thread::sleep(remaining(idle_until));
    }
}

/// Waits for an unreaped child of this process to exit, at most until
/// `until`, and reaps it. The unreaped child pins its PID, so its pidfd is
/// the right process. `Ok(None)` means it is still running at `until`.
pub fn child_exit(child: &mut Child, until: Instant) -> std::io::Result<Option<ExitStatus>> {
    let pidfd = pidfd_open(child.id()).ok();
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(Some(status));
        }
        if Instant::now() >= until {
            return Ok(None);
        }
        match &pidfd {
            Some(fd) => {
                readable(&[fd.as_raw_fd()], until)?;
            }
            None => thread::sleep(remaining(until).min(Duration::from_millis(5))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::PROCESS_TEST;
    use std::process::Command;

    #[test]
    fn child_exit_wakes_on_exit_not_on_the_deadline() {
        let _guard = PROCESS_TEST.lock().unwrap_or_else(|e| e.into_inner());
        let mut child = Command::new("sh").args(["-c", "exit 3"]).spawn().unwrap();
        // A deadline an hour away: returning at all shows the exit woke it.
        let status = child_exit(&mut child, Instant::now() + Duration::from_secs(3600))
            .unwrap()
            .expect("exited");
        assert_eq!(status.code(), Some(3));
    }

    #[test]
    fn child_exit_reports_a_running_child_at_the_deadline() {
        let _guard = PROCESS_TEST.lock().unwrap_or_else(|e| e.into_inner());
        let mut child = Command::new("sleep").arg("60").spawn().unwrap();
        assert!(child_exit(&mut child, Instant::now()).unwrap().is_none());
        child.kill().unwrap();
        child.wait().unwrap();
    }

    #[test]
    fn any_exit_wakes_when_a_child_becomes_reapable() {
        let _guard = PROCESS_TEST.lock().unwrap_or_else(|e| e.into_inner());
        let mut child = Command::new("sh").args(["-c", "exit 0"]).spawn().unwrap();
        // Our own exited child returns at once, however long `idle` is.
        any_exit(
            [child.id()],
            Instant::now() + Duration::from_secs(3600),
            Duration::from_secs(3600),
            true,
        );
        // It has exited (a zombie until reaped), so a non-blocking wait reaps it.
        let watchdog = Instant::now() + Duration::from_secs(30);
        loop {
            if child.try_wait().unwrap().is_some() {
                break;
            }
            assert!(Instant::now() < watchdog, "child did not exit");
            any_exit(
                [child.id()],
                Instant::now() + Duration::from_secs(3600),
                Duration::from_secs(3600),
                true,
            );
        }
    }

    #[test]
    fn any_exit_returns_at_once_for_a_process_that_is_gone() {
        let _guard = PROCESS_TEST.lock().unwrap_or_else(|e| e.into_inner());
        let mut child = Command::new("sh").args(["-c", "exit 0"]).spawn().unwrap();
        let pid = child.id();
        child.wait().unwrap();
        any_exit(
            [pid],
            Instant::now() + Duration::from_secs(3600),
            Duration::from_secs(3600),
            false,
        );
    }

    #[test]
    fn readable_wakes_on_input_and_on_hang_up() {
        use std::io::Write;
        use std::os::unix::net::UnixStream;
        let (ours, mut theirs) = UnixStream::pair().unwrap();
        theirs.write_all(b"x").unwrap();
        let ready = readable(
            &[ours.as_raw_fd()],
            Instant::now() + Duration::from_secs(3600),
        )
        .unwrap();
        assert_ne!(ready[0] & libc::POLLIN, 0);
        let (ours, theirs) = UnixStream::pair().unwrap();
        drop(theirs);
        let ready = readable(
            &[ours.as_raw_fd()],
            Instant::now() + Duration::from_secs(3600),
        )
        .unwrap();
        assert_ne!(ready[0], 0);
    }
}
