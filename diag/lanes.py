"""Temporary diagnostic (never merged): the per-lane critical path of a rolling-lane run.

Reads an OXIMUT_TRACE_TIMELINE directory. For each mutant it takes the milestones below
(in causal order) and reports the median and mean of every consecutive step, plus the
slot's gap between lanes, the child's exit and the mutation window.
"""
import json
import statistics
import sys
from pathlib import Path

CHAIN = [
    ('job_begin', 'controller', 'lane_taken'),
    ('planned', 'controller', 'lane_job_begin'),
    ('fork_requested', 'controller', 'lane_fork_requested'),
    ('spawn_sent', 'pool', 'spawn_sent'),
    ('spawn_received', 'zygote', 'spawn_received'),
    ('fork_begin', 'zygote', 'fork_begin'),
    ('forked', 'zygote', 'forked'),
    ('fork_entered', 'worker', 'fork_entered'),
    ('channel_ready', 'worker', 'channel_ready'),
    ('first_message', 'worker', 'first_message'),
    ('started', 'controller', 'lane_started'),
    ('run_sent', 'controller', 'lane_run_sent'),
    ('collect_begin', 'worker', 'collect_begin'),
    ('collect_end', 'worker', 'collect_end'),
    ('execute_end', 'worker', 'execute_end'),
    ('result', 'controller', 'lane_result'),
    ('pool_resolved', 'controller', 'pool_resolved'),
    ('job_end', 'controller', 'lane_job_end'),
]
EXTRA = [('spawned', 'pool', 'spawned'), ('start_sent', 'controller', 'lane_start_sent'),
         ('killed', 'controller', 'lane_killed'), ('child_exit', 'pool', 'child_exit'),
         ('exit', 'controller', 'lane_exit')]


def load(directory):
    events = []
    for path in Path(directory).glob('*.jsonl'):
        for line in path.read_text().splitlines():
            try:
                events.append(json.loads(line))
            except ValueError:
                pass
    for e in events:
        e['t'] = e.get('h', e['t'])
    events.sort(key=lambda e: e['t'])
    return events


def row(name, values):
    if not values:
        return f'{name:34} n=0'
    values = sorted(values)
    return (f'{name:34} n={len(values):5} med={statistics.median(values):8.2f} '
            f'mean={statistics.fmean(values):8.2f} p90={values[int(.9 * (len(values) - 1))]:8.2f} '
            f'sum={sum(values) / 1000:8.2f}s')


def main(directory):
    events = load(directory)
    pid_mutant = {e.get('workerPid'): e.get('mutant') for e in events
                  if e['role'] == 'zygote' and e['event'] == 'forked'}
    marks, cpu, info, order = {}, {}, {}, {}
    wanted = {(role, event): name for name, role, event in CHAIN + EXTRA}
    for e in events:
        mutant = e.get('mutant')
        if not mutant and e['role'] == 'worker':
            mutant = pid_mutant.get(e['pid'])
        name = wanted.get((e['role'], e['event']))
        if not mutant or not name:
            continue
        # A template's own collect is warm and has no mutant; keep the first of each.
        if e.get('warm'):
            continue
        marks.setdefault(mutant, {}).setdefault(name, e['t'])
        if 'cpu' in e:
            cpu.setdefault(mutant, {}).setdefault(name, (e['cpu']['user'] + e['cpu']['system']) / 1000)
        if e['event'] == 'lane_job_begin':
            info.setdefault(mutant, {'templated': e.get('templated'), 'files': e.get('files')})
            order.setdefault(e['lane'], []).append(mutant)
    lanes = [m for m in marks if 'job_end' in marks[m] and 'job_begin' in marks[m]]
    print(f'lanes with a full job: {len(lanes)}; templated: '
          f'{sum(bool(info.get(m, {}).get("templated")) for m in lanes)}')
    for label, group in (('ALL', lanes),
                         ('templated', [m for m in lanes if info.get(m, {}).get('templated')]),
                         ('plain', [m for m in lanes if not info.get(m, {}).get('templated')])):
        print(f'--- {label}: consecutive steps, ms')
        for (a, _, _), (b, _, _) in zip(CHAIN, CHAIN[1:]):
            values = [marks[m][b] - marks[m][a] for m in group if a in marks[m] and b in marks[m]]
            print(row(f'{a} -> {b}', values))
        for a, b in (('fork_requested', 'run_sent'), ('job_begin', 'job_end'), ('run_sent', 'result'),
                     ('fork_requested', 'spawned'), ('forked', 'spawned'), ('start_sent', 'first_message'),
                     ('result', 'killed'), ('killed', 'child_exit'), ('result', 'job_end')):
            values = [marks[m][b] - marks[m][a] for m in group if a in marks[m] and b in marks[m]]
            print(row(f'[{a} -> {b}]', values))
        print('--- child CPU used by milestone, ms')
        for name in ('fork_entered', 'channel_ready', 'first_message', 'collect_begin', 'collect_end', 'execute_end'):
            print(row(name, [cpu[m][name] for m in group if m in cpu and name in cpu[m]]))
    gaps = []
    for sequence in order.values():
        for previous, following in zip(sequence, sequence[1:]):
            if 'job_end' in marks.get(previous, {}) and 'job_begin' in marks.get(following, {}):
                gaps.append(marks[following]['job_begin'] - marks[previous]['job_end'])
    print(row('slot gap job_end -> next job_begin', gaps))
    # Mutation window per rolling batch, and what the slots spent inside lanes.
    begins = [e['t'] for e in events if e['event'] == 'rolling_begin']
    ends = [e['t'] for e in events if e['event'] == 'rolling_end']
    window = sum(b - a for a, b in zip(begins, ends))
    busy = sum(marks[m]['job_end'] - marks[m]['job_begin'] for m in lanes)
    slots = len(order)
    print(f'rolling batches: {len(begins)}; window {window / 1000:.2f}s; slots {slots}; '
          f'lane busy {busy / 1000:.2f}s = {busy / (window * slots) if window else 0:.1%} of window x slots')
    if events:
        print(f'trace span {(events[-1]["t"] - events[0]["t"]) / 1000:.2f}s')
    templates = [e.get('ms') for e in events if e['event'] == 'template_build_end']
    print(row('template build', [t for t in templates if t is not None]))


if __name__ == "__main__":
    main(sys.argv[1])
