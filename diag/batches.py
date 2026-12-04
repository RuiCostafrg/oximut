"""Temporary diagnostic (never merged): idle time at rolling batch boundaries."""
import statistics
import sys
from lanes import load, row


def main(directory):
    events = load(directory)
    slots = 2
    batches, current = [], None
    for e in events:
        role, name = e['role'], e['event']
        if role == 'controller' and name == 'batch_enter':
            current = {'enter': e['t'], 'begins': [], 'ends': {}, 'forks': []}
            batches.append(current)
        elif current is None or role != 'controller':
            continue
        elif name in ('rolling_begin', 'rolling_end', 'context_ready'):
            current[name] = e['t']
        elif name == 'lane_taken':
            current['begins'].append(e['t'])
        elif name == 'lane_job_end':
            current['ends'].setdefault(e['lane'], []).append(e['t'])
        elif name == 'lane_fork_requested':
            current['forks'].append(e['t'])
    batches = [b for b in batches if 'rolling_end' in b and b['forks']]
    tail, setup, first_fork, drain, between = [], [], [], [], []
    for b in batches:
        last = sorted(max(v) for v in b['ends'].values())
        tail.append(sum(last[-1] - x for x in last))
        setup.append(b['rolling_begin'] - b['enter'])
        first_fork.append(min(b['forks']) - b['rolling_begin'])
        drain.append(b['rolling_end'] - last[-1])
    for a, b in zip(batches, batches[1:]):
        between.append(b['enter'] - a['rolling_end'])
    print(f'{len(batches)} rolling batches')
    print(row('tail: idle slot-ms at batch end', tail))
    print(row('batch_enter -> rolling_begin', setup))
    print(row('rolling_begin -> first fork', first_fork))
    print(row('last lane end -> rolling_end', drain))
    print(row('rolling_end -> next batch_enter', between))
    # Wall lost per boundary: both slots stop from the last lane to the next fork.
    lost = [min(b['forks']) - max(max(v) for v in a['ends'].values()) for a, b in zip(batches, batches[1:])]
    print(row('last lane end -> next first fork', lost))


if __name__ == '__main__':
    main(sys.argv[1])
