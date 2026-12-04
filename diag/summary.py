"""Temporary: per-workload paired ratios, outcomes and selection modes. Never merged."""
import collections, json, random, statistics, sys
from pathlib import Path

root = Path(sys.argv[1])
random.seed(1)
for record in sorted(root.glob('workload-*.json')):
    data = json.loads(record.read_text())
    name = data['workload']
    print(f"\n## {name}: {data['status']} {data.get('error') or ''}")
    rounds = [r for r in data['rounds'] if not r['warmup'] and {'base', 'head'} <= r['runs'].keys()]
    if not rounds:
        continue
    for key in ('wall_seconds', 'cpu_seconds', 'memory_rss_bytes'):
        ratios = [r['runs']['head'][key] / r['runs']['base'][key] for r in rounds]
        boot = sorted(statistics.median(random.choices(ratios, k=len(ratios))) for _ in range(10000))
        base = statistics.median(r['runs']['base'][key] for r in rounds)
        head = statistics.median(r['runs']['head'][key] for r in rounds)
        unit = 2**20 if 'bytes' in key else 1
        print(f"{key}: base {base / unit:.1f} head {head / unit:.1f} ratio "
              f"{statistics.median(ratios):.3f} [{boot[250]:.3f}, {boot[9749]:.3f}] n={len(ratios)}")
    for label in ('base', 'head'):
        print(label, 'outcome shas', collections.Counter(r['runs'][label]['outcome_sha256'][:12] for r in rounds))
    base, head = data.get('base_outcomes'), data.get('head_outcomes')
    if base is not None and head is not None:
        diff = {k: (base.get(k), head.get(k)) for k in base.keys() | head.keys() if base.get(k) != head.get(k)}
        print('first-round outcome differences', len(diff), list(diff.items())[:10])
    for label in ('base', 'head'):
        reports = sorted((root / name).glob(f'*-{label}/report.json'))
        report = json.loads(reports[-1].read_text())
        selections = [m['selection'] for m in report['mutants'] if m.get('selection')]
        print(label, 'modes', dict(collections.Counter(s['mode'] for s in selections)),
              'test runs', sum(s['selectedTests'] for s in selections),
              'load-time restricted', sum('outside-test-execution-files' in s['reasons'] for s in selections))
