#!/usr/bin/env python3
"""Regenerate the tables of this evidence page from its committed raw files.

    python3 summarize.py                          # print the tables and verdicts
    python3 summarize.py collect CELLS PLATFORM   # rebuild PLATFORM/ from downloaded cell artifacts

A target is `met` when the whole 95% interval is at or below it, `missed` when the whole interval is
above it, and `inconclusive` otherwise (the rule of benchmarks/targets.py).
"""
import json
from pathlib import Path
import sys

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[1]))
import multi_project_report as report  # noqa: E402

PLATFORMS = {'linux-x64': 'Linux x64 (`ubuntu-24.04`, 4 vCPUs)',
             'linux-arm64': 'Linux arm64 (`ubuntu-24.04-arm`, 4 vCPUs)',
             'macos-arm64': 'macOS arm64 (`macos-15`, 3 CPUs)'}
TARGETS = {'wall': .50, 'cpu': .80, 'pss': None, 'rss': .80}  # Pss is reference only
NAMES = {'wall': 'Wall', 'cpu': 'CPU', 'pss': 'Memory (Pss)', 'rss': 'Memory (summed RSS)'}


def collect(cells, platform):
    destination = HERE / platform
    destination.mkdir(exist_ok=True)
    loaded = report.load_cells(cells)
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


def load(platform):
    path = HERE / platform / 'summary.json'
    summaries = json.loads(path.read_text()) if path.exists() else []
    return [s for s in summaries if s['status'] == 'ok']


def memory_metrics(platform):
    return ['rss'] if platform.startswith('macos') else ['pss', 'rss']


def evidence_table(platform):
    memory = memory_metrics(platform)
    header = ['Project', 'Workers', 'Mutants O / S', 'Shared (same verdict)', 'Wall s O / S', 'Wall [95% CI]',
              'CPU [95% CI]', *[f'{NAMES[m]} [95% CI]' for m in memory], 'n', 'CPU model']
    rows = []
    for s in load(platform):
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
    rows = [[project, *[shown(cells[project, w], m, interval=False) if (project, w) in cells else 'not run'
                        for m in metrics for w in workers]]
            for project in sorted({s['project'] for s in summaries})]
    return report.markdown_table_with(header, rows)


def verdicts(platform):
    summaries = load(platform)
    lines = []
    for metric in ['wall', 'cpu', *memory_metrics(platform)]:
        if TARGETS[metric] is None:
            continue
        groups = {'met': [], 'missed': [], 'inconclusive': []}
        for s in summaries:
            groups[verdict(s['ratios'][metric], TARGETS[metric])].append(f"{s['project']} {s['workers']}w")
        text = f"{NAMES[metric]} <= {TARGETS[metric]:.2f}x: met in {len(groups['met'])} of {len(summaries)} cells"
        text += ''.join(f"; {state}: {', '.join(groups[state])}" for state in ('missed', 'inconclusive')
                        if groups[state])
        lines.append(f'- {text}.')
    return '\n'.join(lines)


def sampler_share(platform):
    path = HERE / platform / 'rounds.json'
    shares = [run['harness_cpu_seconds'] / run['wall_seconds']
              for cell in json.loads(path.read_text()) for run in cell['runs']
              if run['tool'] != 'vitest' and not run['warmup'] and run.get('harness_cpu_seconds') is not None]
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
