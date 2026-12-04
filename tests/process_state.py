"""Process liveness for tests: /proc on Linux, ps on macOS, which has no /proc.

A check against a missing /proc reports every process as gone, so tests must ask
through these helpers instead of reading /proc themselves.
"""
from pathlib import Path
import subprocess
import sys

USE_PS = sys.platform == 'darwin'


def state(pid, use_ps=USE_PS):
    """The process's state letters (`Z...` is a zombie), or None if the PID is gone."""
    if not use_ps:
        try:
            return Path(f'/proc/{pid}/stat').read_text().rsplit(')', 1)[1].split()[0]
        except (FileNotFoundError, ProcessLookupError):  # ESRCH while it exits
            return None
    result = subprocess.run(['ps', '-o', 'stat=', '-p', str(pid)], text=True, capture_output=True)
    found = result.stdout.strip()
    if found:
        return found
    # ps exits 1 without output for an unknown PID. Anything else is a failed
    # check, which must not read as "the process is gone".
    if result.returncode != 1 or result.stderr.strip():
        raise RuntimeError(f'ps could not check PID {pid}: exit {result.returncode}: {result.stderr}')
    return None


def alive(pid, use_ps=USE_PS):
    """Whether `pid` is a live process; a zombie awaiting its reaper is not."""
    current = state(pid, use_ps)
    return current is not None and current[0] not in ('Z', 'X')


def unreaped(pid, use_ps=USE_PS):
    """Whether `pid` still counts as leaked after a run.

    With /proc, any entry counts, zombies included: Oximut is the subreaper and
    must have waited for it. macOS has no subreaper, so launchd reaps orphans on
    its own schedule and a zombie there is already gone.
    """
    return alive(pid, use_ps) if use_ps else Path(f'/proc/{pid}').exists()
