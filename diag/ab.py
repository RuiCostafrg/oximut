"""Temporary diagnostic (never merged): Oximut variants (env switches), paired on one runner.

Rounds alternate the variant order. Ratios are per-round variant/base; the interval is the
paired percentile bootstrap of the median. Outcomes are compared by the harness's digest.
"""
import json
import math
import os
import random
import shutil
import statistics
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'benchmarks'))
import multi_project as m  # noqa: E402
import run as measurement  # noqa: E402

OUT = Path(os.environ['DIAG_OUT']).resolve()
OUT.mkdir(parents=True, exist_ok=True)
PLAN = json.loads((ROOT / 'diag' / 'ab.json').read_text())
METRICS = (('wall', 'wall_seconds'), ('cpu', 'cpu_seconds'), ('rss', 'peak_aggregate_rss_bytes'))


def interval(values):
    rng = random.Random(1)
    medians = sorted(statistics.median(rng.choices(values, k=len(values))) for _ in range(10000))
    return medians[249], medians[9749]


def main():
    variants = PLAN['variants']
    base = next(iter(variants))
    rows = []
    projects = m.select_projects(m.load_projects(), os.environ['DIAG_PROJECTS'].split())
    for project in projects:
        source = m.project_source(project, m.fetch_checkout(project))
        files = m.resolve_mutate(project, source)
        for index in range(-1, PLAN['rounds']):
            names = list(variants)
            if index % 2:
                names.reverse()
            if index < 0:
                names = [base]
            for name in names:
                directory = OUT.parent / 'ab-project' / f"{project['name']}-{index}-{name}"
                shutil.rmtree(directory, ignore_errors=True)
                directory.mkdir(parents=True)
                project_dir, report = directory / 'project', directory / 'report.json'
                m.prepare_run(project, source, project_dir)
                env = {**os.environ, 'CI': 'true', 'NO_COLOR': '1', 'OXIMUT_BENCH_REPORT': str(report),
                       **variants[name]}
                command = m.tool_command('oximut', Path(os.environ['DIAG_BINARY']), project_dir, files, 2, report)
                row = measurement.run_command(command, project_dir, directory / 'output.log', 900, .02,
                                              16_777_216, env)
                extra = m.analyze('oximut', row, report, project_dir, 2)
                stored, _ = m.record('oximut', row, extra, index, index < 0)
                stored.update(project=project['name'], variant=name, round=index)
                rows.append(stored)
                print(f"RUN {project['name']} {name} round={index} wall={stored['wall_seconds']:.2f} "
                      f"cpu={stored['cpu_seconds']:.2f} rss={stored['peak_aggregate_rss_bytes'] / 2**20:.0f}MiB "
                      f"outcomes={str(stored.get('outcome_sha256'))[:12]}", flush=True)
                (OUT / 'rows.json').write_text(json.dumps(rows, indent=1))
                shutil.rmtree(directory, ignore_errors=True)
    measured = [r for r in rows if r['round'] >= 0]
    pooled = {}
    for project in projects:
        shas = {r['outcome_sha256'] for r in rows if r['project'] == project['name']}
        print(f"OUTCOMES {project['name']}: {len(shas)} distinct digest(s)")
        by = {(r['variant'], r['round']): r for r in measured if r['project'] == project['name']}
        for name in variants:
            if name == base:
                continue
            cells = []
            for label, key in METRICS:
                ratios = [by[name, i][key] / by[base, i][key] for i in range(PLAN['rounds'])]
                low, high = interval(ratios)
                cells.append(f'{label} {statistics.median(ratios):.3f} [{low:.3f}, {high:.3f}]')
                pooled.setdefault((name, label), []).append(statistics.median(ratios))
            print(f"RATIO {project['name']} {name}/{base}: " + '; '.join(cells))
        for name in variants:
            values = [r for (v, _), r in by.items() if v == name]
            print(f"MEDIAN {project['name']} {name}: wall={statistics.median(r['wall_seconds'] for r in values):.2f}s "
                  f"cpu={statistics.median(r['cpu_seconds'] for r in values):.2f}s "
                  f"rss={statistics.median(r['peak_aggregate_rss_bytes'] for r in values) / 2**20:.0f}MiB")
    for (name, label), values in pooled.items():
        print(f'POOLED {name} {label}: {math.exp(statistics.fmean(map(math.log, values))):.3f}')


main()
