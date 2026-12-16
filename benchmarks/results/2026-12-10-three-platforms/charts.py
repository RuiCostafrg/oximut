#!/usr/bin/env python3
"""Draw the README charts of this evidence page from its committed summaries.

    python3 charts.py        # writes charts/<metric>-<light|dark>.svg

One dot plot per metric: a row per project at 2 workers (the only worker count every platform
ran), one dot per platform at the median Oximut / Stryker ratio, a whisker for its 95% interval
and a dashed line at the target. Lower is better. Pure standard library; the targets come from
benchmarks/targets.py, which imports the POSIX benchmark harness, so regenerate on Linux or macOS.
"""
import json
from pathlib import Path
import sys

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[1]))
import targets  # noqa: E402

OUT = HERE / 'charts'
WORKERS = 2
PROJECTS = ['hookable', 'ufo', 'pathe', 'tslog', 'std-env', 'es-toolkit', 'es-toolkit-no-globalthis']
# Fixed categorical order (validated all-pairs for three series in both modes).
PLATFORMS = [('linux-x64', 'Linux x64'), ('linux-arm64', 'Linux arm64'), ('macos-arm64', 'macOS arm64')]
WALL_TARGET = targets.THRESHOLDS['wall_seconds']
CPU_TARGET = targets.THRESHOLDS['cpu_seconds']
RSS_TARGET = targets.THRESHOLDS['peak_aggregate_rss_bytes']
METRICS = {
    'wall': ('Wall time', 'Oximut / Stryker wall time at 2 workers (lower is better)', WALL_TARGET,
             f'target {WALL_TARGET:.2f} (2x faster)'),
    'cpu': ('CPU time', 'Oximut / Stryker CPU time of the process tree at 2 workers (lower is better)', CPU_TARGET,
            f'target {CPU_TARGET:.2f}'),
    'pss': ('Memory (Pss)', 'Oximut / Stryker peak memory, Pss, at 2 workers; Linux only; reference, not a goal', None, None),
    'rss': ('Memory (summed RSS)', 'Oximut / Stryker peak memory, summed RSS, at 2 workers (counts shared pages once per process)',
            RSS_TARGET, f'target {RSS_TARGET:.2f}'),
}
THEMES = {
    'light': {'surface': '#ffffff', 'ink': '#191919', 'ink2': '#666666', 'grid': '#e7e7e7', 'axis': '#c2c2c2',
              'band': '#f3f3f3', 'series': ['#257de0', '#f47230', '#00b894']},
    'dark': {'surface': '#191919', 'ink': '#efefef', 'ink2': '#9c9c9c', 'grid': '#303030', 'axis': '#474747',
             'band': '#222222', 'series': ['#338ced', '#e76624', '#00a888']},
}
# Layout (px).
WIDTH, LEFT, RIGHT, TOP, ROW, BOTTOM = 760, 196, 24, 112, 34, 46
X_MAX = 1.3


def load():
    data, skipped = {}, []
    for key, _ in PLATFORMS:
        path = HERE / key / 'summary.json'
        for cell in json.loads(path.read_text()):
            if cell.get('workers') != WORKERS:
                continue
            if (key, cell['project']) in data:
                raise SystemExit(f'duplicate {WORKERS}-worker cell in {path}: {cell["project"]!a}')
            if cell.get('status') != 'ok':
                skipped.append((key, cell['project'], cell.get('status')))
                data[(key, cell['project'])] = None  # a cell exists, but it has no ratios
            else:
                data[(key, cell['project'])] = cell['ratios']
    return data, skipped


def esc(text):
    return text.replace('&', '&amp;').replace('<', '&lt;').replace('>', '&gt;')


def chart(metric, theme, data):
    title, subtitle, target, target_label = METRICS[metric]
    t = THEMES[theme]
    plot_w = WIDTH - LEFT - RIGHT
    height = TOP + ROW * len(PROJECTS) + BOTTOM
    x = lambda v: LEFT + plot_w * min(v, X_MAX) / X_MAX  # noqa: E731
    out = [f'<svg xmlns="http://www.w3.org/2000/svg" width="{WIDTH}" height="{height}" viewBox="0 0 {WIDTH} {height}" '
           f'role="img" aria-labelledby="t d" font-family="system-ui, -apple-system, Segoe UI, sans-serif">',
           f'<title id="t">{esc(title)}: Oximut / Stryker</title>',
           f'<desc id="d">{esc(subtitle)}.' + (f' Dashed line: {esc(target_label)}.' if target_label else '') + '</desc>',
           f'<rect width="{WIDTH}" height="{height}" rx="8" fill="{t["surface"]}"/>',
           f'<text x="20" y="30" font-size="17" font-weight="600" fill="{t["ink"]}">{esc(title)}</text>',
           f'<text x="20" y="50" font-size="12" fill="{t["ink2"]}">{esc(subtitle)}</text>']
    # Legend: swatch + name in text ink (identity never by colour alone; rows are labelled too).
    lx = 20
    shown = [(i, k, n) for i, (k, n) in enumerate(PLATFORMS)
             if any((k, p) in data and (data[(k, p)] is None or metric in data[(k, p)]) for p in PROJECTS)]
    for i, _, name in shown:
        out.append(f'<circle cx="{lx + 5}" cy="70" r="5" fill="{t["series"][i]}"/>')
        out.append(f'<text x="{lx + 15}" y="74" font-size="12" fill="{t["ink2"]}">{esc(name)}</text>')
        lx += 30 + 8 * len(name)
    # Target-met region, recessive (none for a reference metric).
    if target is not None:
        out.append(f'<rect x="{LEFT}" y="{TOP - 8}" width="{x(target) - LEFT:.1f}" height="{ROW * len(PROJECTS) + 8}" fill="{t["band"]}"/>')
    # Grid and ticks.
    bottom = TOP + ROW * len(PROJECTS)
    for tick in [0, .25, .5, .75, 1.0, 1.25]:
        gx = x(tick)
        out.append(f'<line x1="{gx:.1f}" y1="{TOP - 8}" x2="{gx:.1f}" y2="{bottom}" stroke="{t["grid"]}" stroke-width="1"/>')
        out.append(f'<text x="{gx:.1f}" y="{bottom + 18}" font-size="11" fill="{t["ink2"]}" text-anchor="middle" '
                   f'style="font-variant-numeric: tabular-nums">{tick:.2f}</text>')
    out.append(f'<line x1="{x(1):.1f}" y1="{TOP - 8}" x2="{x(1):.1f}" y2="{bottom}" stroke="{t["axis"]}" stroke-width="1"/>')
    out.append(f'<text x="{x(1) + 4:.1f}" y="{TOP - 12}" font-size="11" fill="{t["ink2"]}">parity with Stryker</text>')
    if target is not None:
        tx = x(target)
        out.append(f'<line x1="{tx:.1f}" y1="{TOP - 8}" x2="{tx:.1f}" y2="{bottom}" stroke="{t["ink"]}" stroke-width="1.5" stroke-dasharray="5 4"/>')
        out.append(f'<text x="{tx - 4:.1f}" y="{TOP - 12}" font-size="11" fill="{t["ink"]}" text-anchor="end">{esc(target_label)}</text>')
    caption = 'Oximut / Stryker ratio' + (' (shaded: target met)' if target is not None else ' (reference metric, no target)')
    out.append(f'<text x="{LEFT + plot_w / 2:.1f}" y="{bottom + 38}" font-size="11" fill="{t["ink2"]}" text-anchor="middle">'
               f'{caption}</text>')
    # Rows.
    offsets = {0: -8, 1: 0, 2: 8}
    for r, project in enumerate(PROJECTS):
        cy = TOP + ROW * r + ROW / 2 - 4
        out.append(f'<text x="{LEFT - 12}" y="{cy + 4:.1f}" font-size="12" fill="{t["ink"]}" text-anchor="end">{esc(project)}</text>')
        for i, key, name in shown:
            present = (key, project) in data
            ratios = data.get((key, project)) or {}
            y = cy + offsets[i]
            if metric not in ratios:
                failed = present and data[(key, project)] is None  # run, but did not finish ok
                colour = t['series'][i] if failed else t['ink2']
                out.append(f'<text x="{LEFT + 6}" y="{y + 4:.1f}" font-size="10" fill="{colour}">{esc(name)}: not measured</text>')
                continue
            v = ratios[metric]
            lo, hi, med = v['low'], v['high'], v['median']
            out.append(f'<g><title>{esc(name)}, {esc(project)}: {med:.3f} [{lo:.3f}, {hi:.3f}]</title>'
                       f'<line x1="{x(lo):.1f}" y1="{y:.1f}" x2="{x(hi):.1f}" y2="{y:.1f}" stroke="{t["series"][i]}" stroke-width="2" stroke-linecap="round"/>'
                       f'<circle cx="{x(med):.1f}" cy="{y:.1f}" r="4.5" fill="{t["series"][i]}" stroke="{t["surface"]}" stroke-width="2"/></g>')
    out.append('</svg>')
    return '\n'.join(out) + '\n'


def main():
    data, skipped = load()
    if skipped:
        print('warning: not plotting non-ok 2-worker cells: '
              + ', '.join(f'{key} {project!a} ({status!a})' for key, project, status in skipped), file=sys.stderr)
    OUT.mkdir(exist_ok=True)
    for metric in METRICS:
        for theme in THEMES:
            (OUT / f'{metric}-{theme}.svg').write_text(chart(metric, theme, data))


if __name__ == '__main__':
    main()
