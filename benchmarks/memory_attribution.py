#!/usr/bin/env python3
"""Attribute a run's peak memory (Pss) to Oximut's own processes.

Input: `memory-profile.json` files written by the benchmark harnesses when they run with
OXIMUT_PROFILE_MEMORY=1 (`benchmarks/run.py` samples every process of the tree: Pss, Rss and the
private/shared split from smaps_rollup, with its parent and command line). Output: markdown with, per
run, the peak, when it happens and which process role holds it.

Roles (Oximut): `cli` (the Rust process), `scheduler` (its `--internal-worker` child, which drives the controller), `supervisor` (the Python wrapper that reaps the tree),
`controller` (the Node process running the Vitest controller), `zygote` (the general warm fork server),
`template` (a warm Vitest worker kept per precollected test-file set, which lanes are forked from),
`lane` (a mutant worker forked from the zygote or a template) and `worker` (a stock Vitest worker:
baseline, coverage and fallback runs). Stryker: `stryker-main` and `stryker-worker`.

Pss divides every shared page among the processes that map it, so the roles sum to the machine's actual
use; `private dirty` is what a forked child wrote after the fork (the copy-on-write breakage).

    python3 benchmarks/memory_attribution.py DIR [DIR...] [--output FILE]
"""
from __future__ import annotations

import argparse
from collections import defaultdict
import json
from pathlib import Path
import sys

ROLES = ('cli', 'scheduler', 'supervisor', 'controller', 'zygote', 'template', 'lane', 'worker',
         'stryker-main', 'stryker-worker', 'other')
MIB = 1 << 20


def classify(sample: list[dict], ever_parents: set[int], tool: str) -> dict[int, str]:
    """{pid: role} for one sample; `ever_parents` holds every pid that had a child in any sample."""
    by_pid = {proc['pid']: proc for proc in sample}
    roles: dict[int, str] = {}

    def parent_role(proc):
        parent = by_pid.get(proc['ppid'])
        return roles.get(parent['pid']) if parent else None

    # Parents first, so a child can read its parent's role.
    def depth(proc):
        seen, count = set(), 0
        while proc['ppid'] in by_pid and proc['pid'] not in seen:
            seen.add(proc['pid'])
            proc = by_pid[proc['ppid']]
            count += 1
        return count

    for proc in sorted(sample, key=depth):
        cmdline = proc.get('cmdline', '')
        parent = parent_role(proc)
        is_root = proc['ppid'] not in by_pid
        if tool == 'stryker':
            roles[proc['pid']] = 'stryker-main' if is_root else 'stryker-worker'
        elif '--internal-worker' in cmdline:
            roles[proc['pid']] = 'scheduler'
        elif proc['comm'] == 'oximut' or cmdline.split(' ')[0].endswith('/oximut'):
            roles[proc['pid']] = 'cli'
        elif 'supervisor.py' in cmdline:
            roles[proc['pid']] = 'supervisor'
        elif parent in ('zygote', 'template', 'lane'):
            # A fork of a zygote or a template: a mutant lane.
            roles[proc['pid']] = 'lane'
        elif parent == 'controller':
            # A warm Vitest worker the controller started and keeps, which lanes are forked from. A template
            # carries OXIMUT_ZYGOTE_TEMPLATE in its environment; a profile without that flag (older) is
            # read from the tree: a direct child of the controller that forked anything is a warm worker.
            if 'zygote_template' in proc:
                roles[proc['pid']] = 'template' if proc['zygote_template'] else (
                    'zygote' if '--single-threaded' in cmdline else 'worker')
            else:
                roles[proc['pid']] = 'template' if proc['pid'] in ever_parents else 'worker'
        elif parent in ('scheduler', 'cli', 'supervisor') and proc['pid'] in ever_parents:
            roles[proc['pid']] = 'controller'
        elif parent in ('worker', 'scheduler', 'cli', 'supervisor'):
            roles[proc['pid']] = 'worker'
        else:
            roles[proc['pid']] = 'other'
    return roles


def breakdown(sample: list[dict], roles: dict[int, str]) -> dict[str, dict]:
    result: dict[str, dict] = defaultdict(lambda: {'count': 0, 'pss': 0, 'rss': 0, 'private_dirty': 0})
    for proc in sample:
        row = result[roles[proc['pid']]]
        row['count'] += 1
        row['pss'] += proc.get('pss_bytes') or 0
        row['rss'] += proc.get('rss_bytes') or 0
        row['private_dirty'] += proc.get('private_dirty_bytes') or 0
    return dict(result)


def analyze(profile: dict) -> dict:
    """The peak, when it happens, and the per-role split of one profiled run."""
    tool = 'stryker' if profile.get('label') == 'stryker' else 'oximut'
    timeline = [entry for entry in profile.get('timeline', []) if entry.get('processes')]
    if not timeline:
        return {'error': 'no samples'}
    ever_parents = {proc['ppid'] for entry in timeline for proc in entry['processes']}
    series, role_peaks = [], {}
    for entry in timeline:
        sample = entry['processes']
        roles = classify(sample, ever_parents, tool)
        split = breakdown(sample, roles)
        total = sum(row['pss'] for row in split.values())
        series.append({'t': entry['wall_seconds'], 'pss': total, 'split': split})
        for role, row in split.items():
            peak = role_peaks.setdefault(role, {'pss': 0, 'count': 0, 'private_dirty': 0, 't': 0.})
            if row['pss'] > peak['pss']:
                role_peaks[role] = {'pss': row['pss'], 'count': row['count'],
                                    'private_dirty': row['private_dirty'], 't': entry['wall_seconds']}
    peak = max(series, key=lambda item: item['pss'])
    wall = max(item['t'] for item in series)
    lanes = [item['split'].get('lane') for item in series if item['split'].get('lane')]
    busy = [row for row in lanes if row['count']]
    return {'tool': tool, 'peak_pss': peak['pss'], 'peak_t': peak['t'], 'wall': wall, 'peak_split': peak['split'],
            'role_peaks': role_peaks, 'series': series,
            'lane_mean_pss': (sum(row['pss'] for row in busy) / sum(row['count'] for row in busy)) if busy else None,
            'lane_mean_private_dirty': (sum(row['private_dirty'] for row in busy) / sum(row['count'] for row in busy))
            if busy else None}


def mib(value):
    return f'{value / MIB:.0f}' if value is not None else 'n/a'


def render(name: str, result: dict) -> list[str]:
    if 'error' in result:
        return [f'### {name}', '', result['error'], '']
    lines = [f"### {name}", '',
             f"Peak Pss **{mib(result['peak_pss'])} MiB** at {result['peak_t']:.1f} s of {result['wall']:.1f} s "
             f"({100 * result['peak_t'] / result['wall']:.0f}% into the run).", '',
             '| role | processes at peak | Pss MiB at peak | share | private dirty MiB | role maximum Pss MiB (at s) |',
             '|---|---|---|---|---|---|']
    for role in ROLES:
        row = result['peak_split'].get(role)
        top = result['role_peaks'].get(role)
        if row is None and top is None:
            continue
        row = row or {'count': 0, 'pss': 0, 'private_dirty': 0}
        share = 100 * row['pss'] / result['peak_pss'] if result['peak_pss'] else 0
        lines.append(f"| {role} | {row['count']} | {mib(row['pss'])} | {share:.0f}% | {mib(row['private_dirty'])} | "
                     f"{mib(top['pss']) if top else '-'} ({top['t']:.0f}) |")
    if result.get('lane_mean_pss') is not None:
        lines += ['', f"A mutant lane holds {mib(result['lane_mean_pss'])} MiB Pss on average, of which "
                      f"{mib(result['lane_mean_private_dirty'])} MiB are private dirty pages."]
    # Ten time slices, so the shape of the run (when the peak happens) is visible.
    series, wall = result['series'], result['wall']
    slices = []
    for index in range(10):
        part = [item for item in series if index * wall / 10 <= item['t'] <= (index + 1) * wall / 10]
        if part:
            slices.append(max(part, key=lambda item: item['pss']))
    lines += ['', '| t (s) | Pss MiB | ' + ' | '.join(role for role in ROLES if role in result['role_peaks']) + ' |',
              '|---|---|' + '---|' * len([role for role in ROLES if role in result['role_peaks']])]
    for item in slices:
        cells = [mib(item['split'].get(role, {}).get('pss', 0)) for role in ROLES if role in result['role_peaks']]
        lines.append(f"| {item['t']:.0f} | {mib(item['pss'])} | " + ' | '.join(cells) + ' |')
    return lines + ['']


def find_profiles(roots):
    for root in roots:
        root = Path(root)
        yield from sorted(root.rglob('memory-profile.json')) if root.is_dir() else [root]


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument('paths', nargs='+')
    parser.add_argument('--output', type=Path)
    args = parser.parse_args(argv)
    lines = ['# Peak memory attribution', '']
    found = False
    for path in find_profiles(args.paths):
        found = True
        lines += render(str(path.parent), analyze(json.loads(path.read_text())))
    if not found:
        sys.exit('no memory-profile.json found')
    text = '\n'.join(lines)
    if args.output:
        args.output.write_text(text)
    print(text)
    return 0


if __name__ == '__main__':
    raise SystemExit(main())
