"""Temporary diagnostic (never merged): the critical path of unshared (non-lane) mutant jobs."""
import json
import sys
from collections import defaultdict
from lanes import load, row

CHAIN = [('dispatch', 'scheduler', 'dispatch_begin'), ('sent', 'scheduler', 'dispatch_sent'),
         ('received', 'controller', 'request_received'), ('run_begin', 'controller', 'job_run_begin'),
         ('spawn_requested', 'pool', 'spawn_requested'), ('spawn_received', 'zygote', 'spawn_received'),
         ('forked', 'zygote', 'forked'), ('channel_ready', 'worker', 'channel_ready'),
         ('first_message', 'worker', 'first_message'), ('recv_started', 'pool', 'recv_started'),
         ('send_run', 'pool', 'send_run'), ('collect_begin', 'worker', 'collect_begin'),
         ('collect_end', 'worker', 'collect_end'), ('execute_end', 'worker', 'execute_end'),
         ('result', 'pool', 'recv_testfileFinished'), ('run_end', 'controller', 'job_run_end'),
         ('send_stop', 'pool', 'send_stop'),
         ('recv_stopped', 'pool', 'recv_stopped'),
         ('child_exit', 'pool', 'child_exit'), ('drained', 'controller', 'job_drained'),
         ('reply_sent', 'controller', 'reply_sent'), ('reply', 'scheduler', 'reply')]


def main(directory):
    events = load(directory)
    jobs = defaultdict(dict)
    current = {}  # controller pid -> mutant of the job it is serving
    pid_mutant = {e.get('workerPid'): e.get('mutant') for e in events
                  if e['role'] == 'zygote' and e['event'] == 'forked'}
    wanted = {(role, event): name for name, role, event in CHAIN}
    for e in events:
        name = wanted.get((e['role'], e['event']))
        mutant = e.get('mutant') or (pid_mutant.get(e['pid']) if e['role'] == 'worker' else None)
        if e['role'] == 'controller' and e['event'] == 'request_received':
            current[e['pid']] = mutant
        if e['role'] == 'controller' and e['event'] == 'reply_sent':
            mutant = current.get(e['pid'])
        if not name or not mutant or e.get('warm') or e.get('lanes'):
            continue
        jobs[mutant].setdefault(name, e['t'])
    full = [m for m in jobs if 'dispatch' in jobs[m] and 'reply' in jobs[m]]
    print(f'unshared jobs: {len(full)}')
    for (a, _, _), (b, _, _) in zip(CHAIN, CHAIN[1:]):
        print(row(f'{a} -> {b}', [jobs[m][b] - jobs[m][a] for m in full if a in jobs[m] and b in jobs[m]]))
    for a, b in (('dispatch', 'reply'), ('result', 'reply'), ('result', 'child_exit'), ('send_stop', 'recv_stopped')):
        print(row(f'[{a} -> {b}]', [jobs[m][b] - jobs[m][a] for m in full if a in jobs[m] and b in jobs[m]]))


if __name__ == '__main__':
    main(sys.argv[1])
