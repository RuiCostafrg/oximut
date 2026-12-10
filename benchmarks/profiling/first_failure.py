#!/usr/bin/env python3
"""Diagnostic: where a mutant's lane time goes relative to its first failing test.

Reads an OXIMUT_TRACE_TIMELINE directory (see zygote_timeline.py) of a run whose lane runner
emitted `first_failure`, `execute_begin` (with the files' test counts) and `execute_stats`.
Prints and writes JSON: per mutant, slot occupancy (lane_job_begin..lane_job_end) split into
fork+import+collect, execution before the first failure, execution after it, and the tail
(worker result to exit). Mutants with a `first_failure` event were killed by a failing test.
"""
import json
import sys
from pathlib import Path


def load(directory):
    events = []
    for path in sorted(Path(directory).glob('*.jsonl')):
        for line in path.read_text().splitlines():
            try:
                events.append(json.loads(line))
            except ValueError:
                pass
    events.sort(key=lambda e: e['t'])
    return events


def stat(values):
    values = sorted(v for v in values if v is not None)
    if not values:
        return None
    n = len(values)
    return {'n': n, 'sum': sum(values), 'mean': sum(values) / n, 'p50': values[n // 2],
            'p90': values[min(n - 1, int(n * .9))]}


def analyze(directory):
    per = {}
    for e in load(directory):
        m = e.get('mutant')
        if not m or e['role'] == 'scheduler' or e.get('warm'):
            continue
        per.setdefault(m, {}).setdefault((e['role'], e['event']), []).append(e)
    rows = []
    for m, ev in per.items():
        def first(role, name):
            return (ev.get((role, name)) or [None])[0]
        begin, end = first('controller', 'lane_job_begin'), first('controller', 'lane_job_end')
        ebs, ees = ev.get(('worker', 'execute_begin'), []), ev.get(('worker', 'execute_end'), [])
        cbs, ces = ev.get(('worker', 'collect_begin'), []), ev.get(('worker', 'collect_end'), [])
        if not (begin and end and ebs and ees):
            continue
        ff = first('worker', 'first_failure')
        res, ex = first('controller', 'lane_result'), first('controller', 'lane_exit')
        row = {
            'mutant': m,
            'order': [eb.get('file') for eb in ebs],
            'exec_each': [round(ee['t'] - eb['t'], 2) for eb, ee in zip(ebs, ees)],
            'collect_each': [round(ce['t'] - cb['t'], 2) for cb, ce in zip(cbs, ces)],
            'kill_file': ff.get('file') if ff else None,
            'killed': bool(ff),
            'job_ms': end['t'] - begin['t'],
            'to_exec_ms': ebs[0]['t'] - begin['t'],
            'collect_ms': sum(ce['t'] - cb['t'] for cb, ce in zip(cbs, ces)),
            'files': len(ebs),
            'tests_total': sum(sum(eb.get('testsPerFile') or []) for eb in ebs),
            'last_exec_end_to_result_ms': (res['t'] - ees[-1]['t']) if res else None,
            'result_to_exit_ms': (ex['t'] - res['t']) if res and ex else None,
            'result_to_job_end_ms': (end['t'] - res['t']) if res else None,
            'exec_span_ms': ees[-1]['t'] - ebs[0]['t'],
        }
        if ff:
            kill_index = sum(1 for eb in ebs if eb['t'] <= ff['t'])
            row.update(
                kill_file_index=kill_index,
                pre_ms=ff['t'] - ebs[0]['t'],
                post_ms=ees[-1]['t'] - ff['t'],
                # collect + execute of the files that start after the killing file's end
                later_files_ms=(ees[-1]['t'] - ees[kill_index - 1]['t']) if kill_index < len(ebs) else 0.0,
                later_collect_ms=sum(ce['t'] - cb['t'] for cb, ce in zip(cbs, ces) if cb['t'] > ff['t']),
                fail_test_ms=ff.get('testMs'), passed_before=ff.get('passedBefore'))
            row['reorder_bound_ms'] = max(0.0, row['pre_ms'] - (ff.get('testMs') or 0.0))
        rows.append(row)
    killed = [r for r in rows if r['killed']]
    other = [r for r in rows if not r['killed']]
    out = {'lanes': len(rows), 'killed': len(killed), 'not_failed': len(other)}
    keys = ('job_ms', 'to_exec_ms', 'collect_ms', 'exec_span_ms', 'last_exec_end_to_result_ms',
            'result_to_exit_ms', 'result_to_job_end_ms', 'files', 'tests_total')
    for label, group in (('killed', killed), ('not_failed', other)):
        out[label] = {k: stat([r.get(k) for r in group]) for k in keys}
    out['killed'].update({k: stat([r.get(k) for r in killed]) for k in (
        'pre_ms', 'post_ms', 'later_files_ms', 'later_collect_ms', 'fail_test_ms', 'passed_before',
        'kill_file_index', 'reorder_bound_ms')})
    if killed:
        out['killed_multifile'] = sum(1 for r in killed if r['files'] > 1)
        out['killed_in_first_file'] = sum(1 for r in killed if r['kill_file_index'] == 1)
        out['killed_with_later_files'] = sum(1 for r in killed if r['kill_file_index'] < r['files'])
        out['killed_with_passed_before'] = sum(1 for r in killed if (r['passed_before'] or 0) > 0)
        total = sum(r['job_ms'] for r in killed)
        out['killed_shares_of_job'] = {
            k: sum(r.get(k) or 0 for r in killed) / total
            for k in ('to_exec_ms', 'pre_ms', 'post_ms', 'later_files_ms', 'later_collect_ms',
                      'last_exec_end_to_result_ms', 'result_to_job_end_ms', 'reorder_bound_ms')}
    return out, rows


if __name__ == '__main__':
    summary, rows = analyze(sys.argv[1])
    if len(sys.argv) > 2:
        Path(sys.argv[2]).write_text(json.dumps({'summary': summary, 'rows': rows}, indent=1))
    print(json.dumps(summary, indent=1))
