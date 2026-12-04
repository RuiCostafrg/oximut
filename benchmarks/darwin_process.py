"""macOS process discovery and resident-memory sampling through libproc, for benchmarks/run.py.

macOS has no /proc and no proportional set size. Memory is the summed resident size
(`pti_resident_size`, what `ps -o rss=` prints) of every live process of the tree, so a page
that forked processes share is counted once per process. It is an RSS figure and is never
comparable with a Linux Pss figure. libproc is called directly, as crates/cli/src/processes.rs
does, because spawning `ps` every sample would load the few cores of a hosted macOS runner.
"""
from __future__ import annotations

import ctypes
import errno
import os

PROC_PIDTBSDINFO = 3
PROC_PIDTASKINFO = 4
SZOMB = 5
# libproc answers this for a process that is gone: there is nothing of ours to charge.
# EPERM is different: a tracked process we may not read is an accounting error, not a
# process that vanished, and discovery skips it through the OSError below.
GONE = (0, errno.ESRCH)


class BsdInfo(ctypes.Structure):
    """struct proc_bsdinfo (sys/proc_info.h), 136 bytes."""
    _fields_ = [
        *[(name, ctypes.c_uint32) for name in (
            'pbi_flags', 'pbi_status', 'pbi_xstatus', 'pbi_pid', 'pbi_ppid', 'pbi_uid', 'pbi_gid',
            'pbi_ruid', 'pbi_rgid', 'pbi_svuid', 'pbi_svgid', 'rfu_1')],
        ('pbi_comm', ctypes.c_char * 16),
        ('pbi_name', ctypes.c_char * 32),
        *[(name, ctypes.c_uint32) for name in ('pbi_nfiles', 'pbi_pgid', 'pbi_pjobc', 'e_tdev', 'e_tpgid')],
        ('pbi_nice', ctypes.c_int32),
        ('pbi_start_tvsec', ctypes.c_uint64),
        ('pbi_start_tvusec', ctypes.c_uint64),
    ]


class TaskInfo(ctypes.Structure):
    """struct proc_taskinfo (sys/proc_info.h), 96 bytes."""
    _fields_ = [
        *[(name, ctypes.c_uint64) for name in (
            'pti_virtual_size', 'pti_resident_size', 'pti_total_user', 'pti_total_system',
            'pti_threads_user', 'pti_threads_system')],
        *[(name, ctypes.c_int32) for name in (
            'pti_policy', 'pti_faults', 'pti_pageins', 'pti_cow_faults', 'pti_messages_sent',
            'pti_messages_received', 'pti_syscalls_mach', 'pti_syscalls_unix', 'pti_csw', 'pti_threadnum',
            'pti_numrunning', 'pti_priority')],
    ]


_libproc = None


def libproc():
    global _libproc
    if _libproc is None:
        library = ctypes.CDLL('/usr/lib/libproc.dylib', use_errno=True)
        library.proc_listallpids.argtypes = [ctypes.c_void_p, ctypes.c_int]
        library.proc_listallpids.restype = ctypes.c_int
        library.proc_pidinfo.argtypes = [ctypes.c_int, ctypes.c_int, ctypes.c_uint64,
                                         ctypes.c_void_p, ctypes.c_int]
        library.proc_pidinfo.restype = ctypes.c_int
        _libproc = library
    return _libproc


def pid_info(pid: int, flavor: int, structure):
    """The filled structure, or None for a process that is gone."""
    info = structure()
    size = ctypes.sizeof(info)
    ctypes.set_errno(0)
    got = libproc().proc_pidinfo(pid, flavor, 0, ctypes.byref(info), size)
    if got == size:
        return info
    code = ctypes.get_errno()
    if got <= 0 and code in GONE:
        return None
    raise OSError(code, f'proc_pidinfo({pid}, {flavor}) returned {got} of {size} bytes')


def stat_of(info: BsdInfo) -> dict:
    """The fields benchmarks/run.py takes from /proc/PID/stat, from one proc_bsdinfo."""
    return {
        'pid': info.pbi_pid, 'comm': info.pbi_comm.decode(errors='replace'),
        'state': 'Z' if info.pbi_status == SZOMB else 'R', 'ppid': info.pbi_ppid, 'pgrp': info.pbi_pgid,
        'starttime': info.pbi_start_tvsec * 1_000_000 + info.pbi_start_tvusec,
    }


def process_stat(pid: int) -> dict | None:
    info = pid_info(pid, PROC_PIDTBSDINFO, BsdInfo)
    return None if info is None else stat_of(info)


def list_pids() -> list[int]:
    capacity = 4096
    while True:
        pids = (ctypes.c_int32 * capacity)()
        count = libproc().proc_listallpids(pids, ctypes.sizeof(pids))
        if count < 0:
            raise OSError(ctypes.get_errno(), 'proc_listallpids failed')
        if count < capacity:  # a full buffer may have truncated the list
            return [pid for pid in pids[:count] if pid > 0]
        capacity *= 2


def process_snapshot() -> dict[int, dict]:
    result = {}
    for pid in list_pids():
        try:
            stat = process_stat(pid)
        except OSError:
            continue  # discovery is best effort; sampling of a tracked process reports errors
        if stat is not None:
            result[pid] = stat
    return result


def aggregate_resident(tree: dict[int, dict], details: list | None = None) -> tuple[int, list[str]]:
    """Summed resident bytes of the tree's live processes, with the identity checked after each read."""
    total, errors = 0, []
    for pid, expected in tree.items():
        try:
            info = pid_info(pid, PROC_PIDTASKINFO, TaskInfo)
            current = process_stat(pid)
        except OSError as error:
            errors.append(f'{pid}: RSS unavailable: {error}')
            continue
        if (info is None or current is None or current['starttime'] != expected['starttime']
                or current['state'] == 'Z'):
            continue
        total += info.pti_resident_size
        if details is not None:
            details.append({'pid': pid, 'ppid': current['ppid'], 'starttime': current['starttime'],
                            'rss_bytes': info.pti_resident_size, 'comm': current['comm']})
    return total, errors


def kill_if_same(pid: int, starttime: int, sig: int) -> None:
    """Signal a process only while its PID still names the one that was sampled."""
    try:
        current = process_stat(pid)
        if current is not None and current['starttime'] == starttime:
            os.kill(pid, sig)
    except (ProcessLookupError, PermissionError, OSError):
        pass
