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
        per.setdefault(m, {}).setdefault((e['role'], e['event']), e)
    rows = []
    for m, ev in per.items():
        def g(role, name):
            return ev.get((role, name))
        begin, end = g('controller', 'lane_job_begin'), g('controller', 'lane_job_end')
        eb, ee = g('worker', 'execute_begin'), g('worker', 'execute_end')
        if not (begin and end and eb and ee):
            continue
        ff = g('worker', 'first_failure')
        stats = g('worker', 'execute_stats')
        cb, ce = g('worker', 'collect_begin'), g('worker', 'collect_end')
        res, ex = g('controller', 'lane_result'), g('controller', 'lane_exit')
        row = {
            'mutant': m,
            'killed': bool(ff),
            'job_ms': end['t'] - begin['t'],
            'to_exec_ms': eb['t'] - begin['t'],
            'collect_ms': (ce['t'] - cb['t']) if cb and ce else None,
            'exec_ms': ee['t'] - eb['t'],
            'exec_end_to_result_ms': (res['t'] - ee['t']) if res else None,
            'result_to_exit_ms': (ex['t'] - res['t']) if res and ex else None,
            'result_to_job_end_ms': (end['t'] - res['t']) if res else None,
            'file_count': eb.get('fileCount'),
            'tests_total': sum(eb.get('testsPerFile') or []),
            'passed': stats.get('passed') if stats else None,
            'files_started': stats.get('filesStarted') if stats else None,
        }
        if ff:
            row.update(pre_ms=ff['t'] - eb['t'], post_ms=ee['t'] - ff['t'],
                       fail_test_ms=ff.get('testMs'), passed_before=ff.get('passedBefore'),
                       files_started_at_fail=ff.get('filesStarted'))
            row['reorder_bound_ms'] = max(0.0, row['pre_ms'] - (ff.get('testMs') or 0.0))
        rows.append(row)
    killed = [r for r in rows if r['killed']]
    other = [r for r in rows if not r['killed']]
    out = {'lanes': len(rows), 'killed': len(killed), 'not_failed': len(other)}
    keys = ('job_ms', 'to_exec_ms', 'collect_ms', 'exec_ms', 'exec_end_to_result_ms', 'result_to_exit_ms',
            'result_to_job_end_ms', 'file_count', 'tests_total', 'passed', 'files_started')
    for label, group in (('killed', killed), ('not_failed', other)):
        out[label] = {k: stat([r.get(k) for r in group]) for k in keys}
    out['killed'].update({k: stat([r.get(k) for r in killed]) for k in (
        'pre_ms', 'post_ms', 'fail_test_ms', 'passed_before', 'files_started_at_fail', 'reorder_bound_ms')})
    if killed:
        out['killed_multifile'] = sum(1 for r in killed if (r['file_count'] or 0) > 1)
        out['killed_first_file_kills'] = sum(1 for r in killed if r['files_started_at_fail'] == 1)
        out['killed_with_passed_before'] = sum(1 for r in killed if (r['passed_before'] or 0) > 0)
        total = sum(r['job_ms'] for r in killed)
        out['killed_shares_of_job'] = {
            k: sum(r.get(k) or 0 for r in killed) / total
            for k in ('to_exec_ms', 'pre_ms', 'post_ms', 'exec_end_to_result_ms', 'result_to_job_end_ms',
                      'reorder_bound_ms')}
    return out, rows


if __name__ == '__main__':
    summary, rows = analyze(sys.argv[1])
    if len(sys.argv) > 2:
        Path(sys.argv[2]).write_text(json.dumps({'summary': summary, 'rows': rows}, indent=1))
    print(json.dumps(summary, indent=1))
