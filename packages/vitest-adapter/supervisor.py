"""Subreaper: own and reap descendants even when tests detach them.

Linux uses PR_SET_CHILD_SUBREAPER, /proc and pidfds. macOS has none of them: the
supervisor leads its own process group and the controller shares it (so one group
kill reaches both), libproc supplies identities, an orphan left in that group is
attributed to the supervisor, and a signal is preceded by an identity re-read
instead of a pidfd. A test that leaves the group (setsid) after
being orphaned escapes on macOS; Linux's subreaper still reaches it.

The inherited Node IPC descriptor connects the parent directly to worker.mjs;
test output uses stdout/stderr, and cleanup evidence uses a private JSON file.
"""
import ctypes
import errno
import json
import os
import signal
import subprocess
import sys
import time

DARWIN = sys.platform == 'darwin'
# macOS: the process group this supervisor leads, set before the controller starts.
owned_group = None


class _ProcBsdInfo(ctypes.Structure):
    """libproc `struct proc_bsdinfo` (136 bytes), PROC_PIDTBSDINFO."""
    _fields_ = [
        ('pbi_flags', ctypes.c_uint32), ('pbi_status', ctypes.c_uint32),
        ('pbi_xstatus', ctypes.c_uint32), ('pbi_pid', ctypes.c_uint32),
        ('pbi_ppid', ctypes.c_uint32), ('pbi_uid', ctypes.c_uint32),
        ('pbi_gid', ctypes.c_uint32), ('pbi_ruid', ctypes.c_uint32),
        ('pbi_rgid', ctypes.c_uint32), ('pbi_svuid', ctypes.c_uint32),
        ('pbi_svgid', ctypes.c_uint32), ('rfu_1', ctypes.c_uint32),
        ('pbi_comm', ctypes.c_char * 16), ('pbi_name', ctypes.c_char * 32),
        ('pbi_nfiles', ctypes.c_uint32), ('pbi_pgid', ctypes.c_uint32),
        ('pbi_pjobc', ctypes.c_uint32), ('e_tdev', ctypes.c_uint32),
        ('e_tpgid', ctypes.c_uint32), ('pbi_nice', ctypes.c_int32),
        ('pbi_start_tvsec', ctypes.c_uint64), ('pbi_start_tvusec', ctypes.c_uint64),
    ]


_PROC_PIDTBSDINFO = 3
_SZOMB = 5
_libproc = None


def _proc():
    """libproc, loaded lazily: reading it spawns no helper process (a `ps` child
    would itself show up as a descendant of this supervisor)."""
    global _libproc
    if _libproc is None:
        _libproc = ctypes.CDLL('/usr/lib/libproc.dylib', use_errno=True)
    return _libproc


def _darwin_row(pid):
    """(pid, ppid, pgid, state letter, start stamp) of one process, or None when gone."""
    info = _ProcBsdInfo()
    got = _proc().proc_pidinfo(ctypes.c_int(pid), ctypes.c_int(_PROC_PIDTBSDINFO),
                               ctypes.c_uint64(0), ctypes.byref(info),
                               ctypes.c_int(ctypes.sizeof(info)))
    if got != ctypes.sizeof(info):
        return None
    return (pid, info.pbi_ppid, info.pbi_pgid, 'Z' if info.pbi_status == _SZOMB else 'S',
            f'{info.pbi_start_tvsec}.{info.pbi_start_tvusec:06d}')


def darwin_rows():
    """Every process as `_darwin_row` tuples."""
    lib = _proc()
    capacity = 2048
    while True:
        pids = (ctypes.c_int * capacity)()
        count = lib.proc_listallpids(pids, ctypes.c_int(ctypes.sizeof(pids)))
        if count < 0:
            raise OSError(ctypes.get_errno(), 'proc_listallpids failed')
        if count < capacity:
            break
        capacity *= 2
    rows = (_darwin_row(pid) for pid in pids[:count] if pid > 0)
    return [row for row in rows if row is not None]


def _adopted(row):
    """Identity of a row; an orphan in the owned group is adopted as a subreaper would."""
    _, ppid, pgid, state, stamp = row
    if ppid <= 1 and owned_group is not None and pgid == owned_group:
        ppid = os.getpid()
    return ppid, stamp, state


def process_identity(pid):
    if DARWIN:
        row = _darwin_row(pid)
        if row is None:
            raise ProcessLookupError(pid)
        return _adopted(row)
    with open(f'/proc/{pid}/stat', encoding='utf8') as stream:
        text = stream.read()
    fields = text[text.rfind(')') + 2:].split()
    return int(fields[1]), fields[19], fields[0]


class CleanupDeadline(RuntimeError):
    pass


def check_deadline(deadline):
    # A callable deadline lets a scan observe a budget started mid-enumeration.
    deadline = deadline() if callable(deadline) else deadline
    if deadline is not None and time.monotonic() >= deadline:
        raise CleanupDeadline('Owned descendants did not exit within cleanup bound')


def _syscall(number, *args):
    libc = ctypes.CDLL(None, use_errno=True)
    result = libc.syscall(ctypes.c_long(number), *args)
    if result < 0:
        error = ctypes.get_errno()
        raise OSError(error, os.strerror(error))
    return result


def pidfd_open(pid):
    if DARWIN:
        raise OSError(errno.ENOSYS, 'pidfd is not available on macOS')
    """Pin one process generation; some Python builds lack os.pidfd_open."""
    if hasattr(os, 'pidfd_open'):
        return os.pidfd_open(pid)
    return _syscall(434, ctypes.c_long(pid), ctypes.c_long(0))  # SYS_pidfd_open


def pidfd_signal(fd, signum):
    if hasattr(signal, 'pidfd_send_signal'):
        signal.pidfd_send_signal(fd, signum)
    else:
        _syscall(424, ctypes.c_long(fd), ctypes.c_long(signum), None,
                 ctypes.c_long(0))  # SYS_pidfd_send_signal


def pidfd_kill(fd):
    pidfd_signal(fd, signal.SIGKILL)


def probe_pidfd():
    """Both syscalls can be denied independently (e.g. by seccomp); test each."""
    if DARWIN:
        return  # Identity-bound signalling degrades to a re-read before kill(2).
    fd = pidfd_open(os.getpid())
    try:
        pidfd_signal(fd, 0)  # Null signal: checks permission, delivers nothing.
    finally:
        os.close(fd)


def signal_verified(pid, stamp, deadline):
    """Signal only the generation pinned before its identity was re-read.

    A numeric kill after an identity check can hit a reused PID. The pidfd is
    opened first, so a matching re-read proves it pins that generation; if the
    generation exits afterwards, the signal fails with ESRCH and cannot reach a
    replacement. Missing pidfd support raises OSError: never fall back to kill.
    """
    check_deadline(deadline)
    if DARWIN:
        current = process_identity(pid)[1]
        check_deadline(deadline)
        if current != stamp:
            return False
        try:
            os.kill(pid, signal.SIGKILL)
        except ProcessLookupError:
            return False
        return True
    fd = pidfd_open(pid)
    try:
        current = process_identity(pid)[1]
        check_deadline(deadline)
        if current != stamp:
            return False
        try:
            pidfd_kill(fd)
        except ProcessLookupError:
            return False
        return True
    finally:
        os.close(fd)


def snapshot(deadline=None):
    check_deadline(deadline)
    result = {}
    if DARWIN:
        for row in darwin_rows():
            check_deadline(deadline)
            result[row[0]] = _adopted(row)
        check_deadline(deadline)
        return result
    for item in os.listdir('/proc'):
        check_deadline(deadline)
        if not item.isdigit():
            continue
        try:
            result[int(item)] = process_identity(int(item))
        except (FileNotFoundError, ProcessLookupError):
            pass
        check_deadline(deadline)
    check_deadline(deadline)
    return result


def descendants(table, parent, deadline=None):
    check_deadline(deadline)
    children = {}
    for pid, value in table.items():
        check_deadline(deadline)
        # Each PID has one parent, so any reachable cycle must include the root.
        if pid != parent:
            children.setdefault(value[0], []).append(pid)

    # Resume each sibling iterator after its child's subtree, in snapshot order.
    result = []
    stack = [(parent, iter(children.get(parent, ())))]
    while stack:
        check_deadline(deadline)
        pid, siblings = stack[-1]
        child = next(siblings, None)
        if child is None:
            stack.pop()
            if pid != parent:
                result.append(pid)
        elif child in children:
            stack.append((child, iter(children[child])))
        else:
            result.append(child)
    check_deadline(deadline)
    return result


def cleanup_known(owned, deadline):
    """Bounded error-path cleanup; never use a cached identity to authorize a kill."""
    owned = dict(owned)
    while True:
        if time.monotonic() >= deadline:
            return
        for pid, stamp in owned.items():
            if time.monotonic() >= deadline:
                return
            try:
                signal_verified(pid, stamp, deadline)
            except CleanupDeadline:
                return
            except (OSError, ValueError, IndexError):
                # Gone, reused or independently unverifiable: do not signal it.
                pass
        while True:
            try:
                pid, _ = os.waitpid(-1, os.WNOHANG)
            except ChildProcessError:
                return
            except OSError:
                break
            if not pid:
                break
            if time.monotonic() >= deadline:
                return
        if time.monotonic() >= deadline:
            return
        time.sleep(0.01)


def main():
    global owned_group
    if not DARWIN:
        libc = ctypes.CDLL(None, use_errno=True)
        if libc.prctl(36, 1, 0, 0, 0) != 0:  # PR_SET_CHILD_SUBREAPER
            raise OSError(ctypes.get_errno(), 'PR_SET_CHILD_SUBREAPER failed')

    node, worker, report_path = sys.argv[1:]
    # Fail before spawning anything if identity-bound signalling is unavailable.
    probe_pidfd()
    ipc_fd = int(os.environ['NODE_CHANNEL_FD'])
    stop = False
    cleanup_started = None

    def request_stop(_signum, _frame):
        nonlocal stop, cleanup_started
        if cleanup_started is None:
            cleanup_started = time.monotonic()
        stop = True

    def active_deadline():
        return cleanup_started + 2 if cleanup_started is not None else None

    signal.signal(signal.SIGTERM, request_stop)
    signal.signal(signal.SIGINT, request_stop)
    if DARWIN:
        # Lead our own group (a detached fork already does) and keep the controller
        # in it: the parent's SIGKILL fallback targets this group, so it must
        # reach the controller and everything it orphans too.
        if os.getpgrp() != os.getpid():
            os.setpgid(0, 0)
        owned_group = os.getpgrp()
    controller = subprocess.Popen([node, worker], pass_fds=(ipc_fd,))
    owned = {}
    unexpected_identity_failure = False
    try:
        # Pin the direct child before broad discovery, including startup failures.
        try:
            owned[controller.pid] = process_identity(controller.pid)[1]
        except (FileNotFoundError, ProcessLookupError):
            pass
        except Exception:
            unexpected_identity_failure = True
            raise
        os.close(ipc_fd)
        with open(report_path + '.ready', 'w', encoding='utf8') as stream:
            stream.write('ready')
        reaped = []
        controller_status = None

        def record(pid, status):
            nonlocal controller_status, stop, cleanup_started
            reaped.append(pid)
            if pid == controller.pid:
                controller_status = os.waitstatus_to_exitcode(status)
                stop = True
                if cleanup_started is None:
                    cleanup_started = time.monotonic()

        next_snapshot = 0.0
        while True:
            if stop and cleanup_started is None:
                cleanup_started = time.monotonic()
            deadline = cleanup_started + 2 if cleanup_started is not None else None
            check_deadline(deadline)
            # Historical identity discovery is sampled; reaping remains responsive.
            if stop or time.monotonic() >= next_snapshot:
                # A stop signal during this scan starts a budget it must observe.
                table = snapshot(active_deadline)
                for pid in descendants(table, os.getpid(), active_deadline):
                    owned[pid] = table[pid][1]
                next_snapshot = time.monotonic() + 0.05
            no_children = False
            while True:
                check_deadline(active_deadline)
                try:
                    pid, status = os.waitpid(-1, os.WNOHANG)
                except ChildProcessError:
                    no_children = True
                    pid = 0
                if not pid:
                    break
                record(pid, status)
            if stop:
                # A signal can arrive after this iteration cached its deadline.
                if cleanup_started is None:
                    cleanup_started = time.monotonic()
                deadline = cleanup_started + 2
                check_deadline(deadline)
                # Never signal from a cached active snapshot: adoption may have changed.
                table = snapshot(deadline)
                check_deadline(deadline)
                for pid in descendants(table, os.getpid(), deadline):
                    owned[pid] = table[pid][1]
                # Even a fresh discovery snapshot cannot rule out PID reuse.
                for pid in descendants(table, os.getpid(), deadline):
                    try:
                        signal_verified(pid, table[pid][1], deadline)
                    except (OSError, ValueError, IndexError):
                        check_deadline(deadline)
                if no_children:
                    final = snapshot(deadline)
                    if not descendants(final, os.getpid(), deadline):
                        check_deadline(deadline)
                        # ECHILD predates the scan: a child adopted during it is
                        # missed by the scan but visible to a fresh waitpid.
                        try:
                            pid, status = os.waitpid(-1, os.WNOHANG)
                        except ChildProcessError:
                            break
                        if pid:
                            record(pid, status)
                check_deadline(deadline)
            time.sleep(0.01)

    except Exception as error:
        # Discovery failure must not strand independently verifiable descendants.
        # Preserve the original error and never publish successful cleanup evidence.
        deadline = (cleanup_started if cleanup_started is not None else time.monotonic()) + 2
        if unexpected_identity_failure:
            # Popen owns this unreaped direct child, independently of /proc.
            # Do not use this exception path for cached descendant identities.
            try:
                os.close(ipc_fd)
            except OSError:
                pass
            if time.monotonic() < deadline:
                try:
                    controller.kill()
                except Exception:
                    pass
                remaining = deadline - time.monotonic()
                if remaining > 0:
                    try:
                        controller.wait(timeout=remaining)
                    except Exception:
                        pass
        try:
            cleanup_known(owned, deadline)
        except Exception:
            pass
        # The Node parent cannot see this exception; leave a bounded diagnostic.
        try:
            with open(report_path + '.error', 'w', encoding='utf8') as stream:
                json.dump({'error': f'{type(error).__name__}: {error}'[:2048]}, stream)
        except OSError:
            pass
        raise
    states = [{'pid': pid, 'startTime': stamp,
               'state': final[pid][2] if pid in final and final[pid][1] == stamp else 'absent'}
              for pid, stamp in owned.items()]
    report = {'supervisorPid': os.getpid(), 'controllerPid': controller.pid,
              'tracked': list(owned), 'states': states, 'reaped': reaped,
              'allExited': all(item['state'] in ('absent', 'Z') for item in states),
              'allReaped': all(item['state'] == 'absent' for item in states),
              'controllerStatus': controller_status,
              'method': ('macOS process group + libproc identities + kill after identity re-read'
                         if DARWIN else
                         'Linux PR_SET_CHILD_SUBREAPER + waitpid ECHILD; observed PID/start-time identities')}
    with open(report_path, 'w', encoding='utf8') as stream:
        json.dump(report, stream)
    return 0


if __name__ == '__main__':
    sys.exit(main())
