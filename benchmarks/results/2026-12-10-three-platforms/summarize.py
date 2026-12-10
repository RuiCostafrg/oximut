#!/usr/bin/env python3
"""Regenerate the tables of this evidence page from its committed raw files.

    python3 summarize.py                          # print the tables and verdicts
    python3 summarize.py collect CELLS PLATFORM   # rebuild PLATFORM/ from downloaded cell artifacts

A target is `met` when the whole 95% interval is at or below it, `missed` when the whole interval is
above it, and `inconclusive` otherwise (the rule of benchmarks/targets.py).
"""
import html
import json
from pathlib import Path
import re
import sys

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[1]))
import multi_project_report as report  # noqa: E402
import targets  # noqa: E402

PLATFORMS = {'linux-x64': 'Linux x64 (`ubuntu-24.04`, 4 vCPUs)',
             'linux-arm64': 'Linux arm64 (`ubuntu-24.04-arm`, 4 vCPUs)',
             'macos-arm64': 'macOS arm64 (`macos-15`, 3 CPUs)'}
TARGETS = {'wall': targets.THRESHOLDS['wall_seconds'], 'cpu': targets.THRESHOLDS['cpu_seconds'],
           'pss': None,  # Pss is reference only
           'rss': targets.THRESHOLDS['peak_aggregate_rss_bytes']}
NAMES = {'wall': 'Wall', 'cpu': 'CPU', 'pss': 'Memory (Pss)', 'rss': 'Memory (summed RSS)'}


def collect(cells, platform):
    cells = Path(cells)
    if not cells.is_dir():
        raise SystemExit(f'cells directory not found: {cells}')
    loaded = report.load_cells(cells)
    if not loaded:
        raise SystemExit(f'no cell.json under {cells}')
    destination = HERE / platform
    destination.mkdir(exist_ok=True)
    summaries = sorted((report.summarize_cell(cell) for cell in loaded), key=report.sort_key)
    (destination / 'summary.json').write_text(json.dumps(summaries, indent=1, sort_keys=True) + '\n')
    (destination / 'summary.md').write_text(report.render_markdown(summaries).rstrip('\n') + '\n')
    # Every run of every cell, without the bulky per-mutant outcome maps and log text.
    rounds = [{**{key: cell.get(key) for key in ('project', 'workers', 'status', 'machine', 'versions', 'oximut')},
               'runs': [{key: value for key, value in run.items() if key not in ('diagnostics', 'log_tail')}
                        for run in cell['runs']]}
              for cell in sorted(loaded, key=lambda c: (c['project']['name'], c['workers']))]
    (destination / 'rounds.json').write_text(json.dumps(rounds, separators=(',', ':'), sort_keys=True) + '\n')


def verdict(ratio, target):
    if ratio['high'] <= target:
        return 'met'
    return 'missed' if ratio['low'] > target else 'inconclusive'


def shown(summary, metric, interval=True):
    ratio = summary['ratios'].get(metric)
    if ratio is None:
        return 'n/a'
    text = f"{ratio['median']:.3f}"
    if interval:
        text += f" [{ratio['low']:.3f}, {ratio['high']:.3f}]"
    if TARGETS[metric] is None:
        return text
    state = verdict(ratio, TARGETS[metric])
    return f'**{text}**' if state == 'missed' else f'{text} ?' if state == 'inconclusive' else text


def plain(text):
    """Artifact text as one inert table line: no line breaks, Markdown or HTML markup."""
    text = ' '.join(str(text).split())
    return html.escape(re.sub(r'([\\`*_\[\]#!~])', r'\\\1', text), quote=False)


def load(platform):
    path = HERE / platform / 'summary.json'
    return json.loads(path.read_text()) if path.exists() else []


def memory_metrics(platform):
    return ['rss'] if platform.startswith('macos') else ['pss', 'rss']


def evidence_table(platform):
    memory = memory_metrics(platform)
    header = ['Project', 'Workers', 'Mutants O / S', 'Shared (same verdict)', 'Wall s O / S', 'Wall [95% CI]',
              'CPU [95% CI]', *[f'{NAMES[m]} [95% CI]' for m in memory], 'n', 'CPU model']
    rows = []
    for s in load(platform):
        if s['status'] != 'ok':
            note = plain(s['status'] + (f": {s['error']}" if s.get('error') else ''))
            rows.append([s['project'], str(s['workers']), note, *[''] * (len(header) - 4),
                         s.get('cpu_model') or ''])
            continue
        o, t, c = s['oximut'], s['stryker'], s['scope_comparison']
        rows.append([s['project'], str(s['workers']), f"{o['mutants']} / {t['mutants']}",
                     f"{c['shared']} ({c['shared_agree']})", f"{o['wall_seconds']:.1f} / {t['wall_seconds']:.1f}",
                     shown(s, 'wall'), shown(s, 'cpu'), *[shown(s, m) for m in memory],
                     str(s['ratios']['wall']['rounds']), s['cpu_model']])
    return report.markdown_table_with(header, rows)


def short_table(platform):
    memory = memory_metrics(platform)
    summaries = load(platform)
    workers = sorted({s['workers'] for s in summaries})
    cells = {(s['project'], s['workers']): s for s in summaries}
    metrics = ['wall', 'cpu', *memory]
    labels = {'wall': 'Wall', 'cpu': 'CPU', 'pss': 'Pss', 'rss': 'RSS'}
    header = ['Project', *[f'{labels[m]} {w}w' for m in metrics for w in workers]]

    def value(project, worker, metric):
        cell = cells.get((project, worker))
        if cell is None:
            return 'not run'
        if cell['status'] != 'ok':
            return plain(cell['status'])
        return shown(cell, metric, interval=False)

    rows = [[project, *[value(project, w, m) for m in metrics for w in workers]]
            for project in sorted({s['project'] for s in summaries})]
    return report.markdown_table_with(header, rows)


def verdicts(platform):
    summaries = load(platform)
    measured = [s for s in summaries if s['status'] == 'ok']
    missing = [s for s in summaries if s['status'] != 'ok']
    missing_text = ', '.join(f"{s['project']} {s['workers']}w" for s in missing)
    suffix = f'; not measured: {missing_text}' if missing else ''
    count = f'{len(measured)} measured cells' if missing else f'{len(measured)} cells'
    lines = []
    for metric in ['wall', 'cpu', *memory_metrics(platform)]:
        if TARGETS[metric] is None:
            continue
        groups = {'met': [], 'missed': [], 'inconclusive': [], 'no ratio': []}
        for s in measured:
            ratio = s['ratios'].get(metric)
            state = 'no ratio' if ratio is None else verdict(ratio, TARGETS[metric])
            groups[state].append(f"{s['project']} {s['workers']}w")
        text = f"{NAMES[metric]} <= {TARGETS[metric]:.2f}x: met in {len(groups['met'])} of {count}"
        text += ''.join(f"; {state}: {', '.join(groups[state])}" for state in ('missed', 'inconclusive', 'no ratio')
                        if groups[state])
        lines.append(f'- {text}{suffix}.')
    return '\n'.join(lines)


def sampler_share(platform):
    path = HERE / platform / 'rounds.json'
    shares = [run['harness_cpu_seconds'] / run['wall_seconds']
              for cell in json.loads(path.read_text()) if cell.get('status') == 'ok'
              for run in cell['runs']
              if (run['tool'] != 'vitest' and not run['warmup'] and run.get('valid')
                  and run.get('harness_cpu_seconds') is not None)]
    if not shares:
        return 'n/a'
    return f'{min(shares):.2f} to {max(shares):.2f} of one core'


def main():
    if sys.argv[1:2] == ['collect']:
        collect(Path(sys.argv[2]), sys.argv[3])
        return
    for platform, title in PLATFORMS.items():
        if load(platform):
            print(f'## {title}\n\n{evidence_table(platform)}\n\n{verdicts(platform)}\n')
            print(f'short:\n\n{short_table(platform)}\n\nsampler: {sampler_share(platform)}\n')


if __name__ == '__main__':
    main()
