#!/usr/bin/env python3
"""Decision logic of the performance gate (pure: no process, file or network access).

The gate measures the pull request's merge result (head) against its base commit on one
runner, in interleaved rounds, and compares Oximut with StrykerJS for the absolute
targets. This module turns those paired measurements into PASS / FAIL / WARN checks:

* regression versus base: fail when the paired median ratio head/base exceeds
  `1 + tolerance` AND the 95% bootstrap interval of that median lies entirely above 1.0
  (a material and a significant increase);
* absolute targets versus Stryker (colord-scale): fail when the median ratio exceeds the
  target (wall 0.50, CPU 0.80); memory versus Stryker is reported, never enforced;
* platforms: `perf-gate.json` has a `platforms` section (workers, tolerances and which memory
  metrics are gated per platform: Linux gates Pss and summed RSS, macOS gates summed RSS);
* outcome identity: head and base must produce the same `outcome_sha256` on every workload;
  a mutant the workload lists in `unstable_mutants` (its project's test is random) may vary
  among the outcomes listed for it, and only among those;
* labels: `perf-gate:accept-regression` turns performance failures into warnings and
  `perf-gate:outcomes-changed` turns an outcome difference into a warning.

A measurement problem (a failed or missing run, too few rounds) always fails and no label
downgrades it: the gate must never pass because it could not measure.
"""
from __future__ import annotations

import math
import statistics

import targets

PASS, FAIL, WARN, INFO = 'PASS', 'FAIL', 'WARN', 'INFO'
UNSTABLE = 'unstable'  # stands for any listed outcome of a listed unstable mutant
LABEL_ACCEPT_REGRESSION = 'perf-gate:accept-regression'
LABEL_OUTCOMES_CHANGED = 'perf-gate:outcomes-changed'
LABEL_FULL = 'perf-full'

# Kinds of checks. `regression` and `absolute` are performance checks that
# accept-regression downgrades; `outcome` is downgraded by outcomes-changed only;
# `harness` is never downgraded.
REGRESSION, ABSOLUTE, OUTCOME, HARNESS, REFERENCE = 'regression', 'absolute', 'outcome', 'harness', 'reference'

METRIC_NAMES = {
    'wall_seconds': 'wall time',
    'cpu_seconds': 'CPU time (process tree)',
    'memory_pss_bytes': 'peak memory (Pss)',
    'memory_rss_bytes': 'peak memory (summed RSS)',
    'memory_harness_pss_bytes': 'peak memory (Pss, harness)',
    'memory_oximut_rss_bytes': 'peak memory (RSS, Oximut-sampled)',
    'memory_footprint_bytes': 'peak memory (phys_footprint)',
}
# macOS has no Pss: Oximut's own report samples plain resident size there, stored separately.
PLATFORM_METRIC_NAMES = {
    'macos-arm64': {'memory_oximut_rss_bytes': 'peak memory (RSS, Oximut-sampled)'},
}
# Gated metrics in display order. Memory is a list per platform (`memory_gated` in the
# platform's settings); a platform that says nothing gates Oximut's own Pss only.
TIME_METRICS = ('wall_seconds', 'cpu_seconds')
DEFAULT_MEMORY_GATED = ('memory_pss_bytes',)
MEMORY_METRICS = ('memory_pss_bytes', 'memory_rss_bytes', 'memory_oximut_rss_bytes',
                  'memory_footprint_bytes')
# The tolerance key of each gated metric (the memory keys differ from the metric names).
TOLERANCE_KEYS = {'wall_seconds': 'wall_seconds', 'cpu_seconds': 'cpu_seconds',
                  'memory_pss_bytes': 'memory', 'memory_rss_bytes': 'memory_rss'}


def _finite(value):
    return type(value) in (int, float) and math.isfinite(value)


def ratio_stats(pairs):
    """Median and 95% bootstrap interval of the paired ratios numerator/denominator."""
    value = targets.paired_interval(pairs)
    low, high = value['bootstrap_95_percent']
    return {'median': value['median'], 'ci': [low, high], 'ratios': value['paired_ratios'],
            'n': len(pairs), 'min': value['min'], 'max': value['max']}


def regression_status(stats, tolerance):
    """(status, note): FAIL only when material (median > 1 + tolerance) and significant (CI low > 1)."""
    material = stats['median'] > 1 + tolerance
    significant = stats['ci'][0] > 1.0
    if material and significant:
        return FAIL, f"median +{(stats['median'] - 1) * 100:.1f}% exceeds the {tolerance * 100:.0f}% tolerance and the interval excludes 1.0"
    if material:
        return WARN, (f"median +{(stats['median'] - 1) * 100:.1f}% exceeds the {tolerance * 100:.0f}% tolerance "
                      'but the interval includes 1.0 (not significant); rerun to confirm')
    return PASS, ''


def absolute_status(stats, target):
    """FAIL when the median ratio against Stryker misses the target."""
    if stats['median'] > target:
        return FAIL, f"median ratio {stats['median']:.3f} misses the {target:.2f} target"
    return PASS, ''


def paired(rounds, numerator, denominator, metric):
    """[(numerator value, denominator value)] over the measured (non-warmup) rounds."""
    result = []
    for entry in rounds:
        if entry.get('warmup'):
            continue
        runs = entry.get('runs', {})
        a, b = runs.get(numerator, {}).get(metric), runs.get(denominator, {}).get(metric)
        result.append((a, b))
    return result


def valid_pairs(pairs):
    return all(_finite(a) and _finite(b) and a > 0 and b > 0 for a, b in pairs)


def mask_unstable(outcomes, unstable):
    """`outcomes` with every listed unstable mutant's outcome replaced by UNSTABLE.

    `unstable` is a workload's `unstable_mutants`. An outcome the entry does not list is kept,
    and a listed mutant that is absent stays absent, so both still change the digest.
    """
    allowed = {entry['identity']: entry['outcomes'] for entry in unstable}
    return {identity: UNSTABLE if outcome in allowed.get(identity, ()) else outcome
            for identity, outcome in outcomes.items()}


def outcome_diff(base, head, limit=10):
    """Summary of how two {identity: outcome} maps differ; None when a map is absent."""
    if not isinstance(base, dict) or not isinstance(head, dict):
        return None
    shared = base.keys() & head.keys()
    changed = sorted((identity, base[identity], head[identity]) for identity in shared
                     if base[identity] != head[identity])
    return {'base_mutants': len(base), 'head_mutants': len(head),
            'only_in_base': len(base.keys() - head.keys()),
            'only_in_head': len(head.keys() - base.keys()),
            'changed_outcome': len(changed),
            'examples': [{'identity': identity, 'base': a, 'head': b}
                         for identity, a, b in changed[:limit]]}


def outcome_check(workload, measurement):
    """Head and base must agree on one outcome digest across every round, warmups included."""
    digests = {'base': set(), 'head': set()}
    for entry in measurement.get('rounds', []):
        for label in digests:
            run = entry.get('runs', {}).get(label)
            if run is not None:
                digests[label].add(run.get('outcome_sha256'))
    if not digests['base'] or not digests['head'] or None in digests['base'] | digests['head']:
        return {'workload': workload, 'kind': HARNESS, 'metric': 'outcome_sha256', 'status': FAIL,
                'note': 'missing mutation outcome digests'}
    same = digests['base'] == digests['head'] and len(digests['base']) == 1
    check = {'workload': workload, 'kind': OUTCOME, 'metric': 'outcome_sha256',
             'status': PASS if same else FAIL, 'note': '',
             'base_digests': sorted(digests['base']), 'head_digests': sorted(digests['head'])}
    if not same:
        diff = outcome_diff(measurement.get('base_outcomes'), measurement.get('head_outcomes'))
        check['diff'] = diff
        unstable = [label for label in digests if len(digests[label]) > 1]
        check['note'] = ('outcomes differ between rounds of ' + ' and '.join(unstable) + ' (unstable run); '
                         if unstable else 'head and base produce different mutation outcomes; ')
        if diff:
            check['note'] += (f"{diff['changed_outcome']} changed outcome(s), {diff['only_in_head']} only in head, "
                              f"{diff['only_in_base']} only in base")
        # The diff compares first runs only, so name what moved between rounds of one candidate.
        check['round_changes'] = [
            {'round': entry.get('round'), 'label': label, **change}
            for entry in measurement.get('rounds', []) for label in digests
            for change in ((entry.get('runs', {}).get(label) or {}).get('outcome_changes') or [])]
    return check


def platform_settings(config, platform):
    """The checked-in settings of a platform ({} for none: Pss only, the config's tolerances).

    A non-empty platform name that has no section is an error: silently using the defaults
    would gate the wrong metrics for a platform whose settings were forgotten.
    """
    if not platform:
        return {}
    platforms = config.get('platforms') or {}
    if platform not in platforms:
        raise ValueError(f'unknown platform {platform!r}: the config has {sorted(platforms)}')
    return platforms[platform]


def effective_settings(config, platform, name):
    """One workload's settings on a platform: the workload's own, with the platform's overrides.

    The platform's `workers` and `rounds` replace the workload's; its `workloads.<name>` section
    overrides anything of that one workload. Tolerances layer, later wins: the config's, the
    platform's, the workload's, the platform's for that workload.
    """
    settings = dict(config['workloads'][name])
    platform_ = platform_settings(config, platform)
    for key in ('workers', 'rounds'):
        if key in platform_:
            settings[key] = platform_[key]
    override = (platform_.get('workloads') or {}).get(name, {})
    tolerances = {**config['tolerances'], **platform_.get('tolerances', {}),
                  **config['workloads'][name].get('tolerances', {}), **override.get('tolerances', {})}
    settings.update({key: value for key, value in override.items() if key != 'tolerances'})
    settings['tolerances'] = tolerances
    return settings


def _paired_check(rounds, name, metric, denominator, **extra):
    """The numbers every head/<denominator> check carries, or None when the pairs are unusable."""
    pairs = paired(rounds, 'head', denominator, metric)
    if not valid_pairs(pairs):
        return None
    stats = ratio_stats(pairs)
    return {'workload': name, 'metric': metric, 'numerator': 'head', 'denominator': denominator,
            'numerator_median': statistics.median(a for a, _ in pairs),
            'denominator_median': statistics.median(b for _, b in pairs), **stats, **extra}


def gated_memory(rounds, platform_):
    """(metrics to gate, note by metric): the platform's list, with a missing Pss falling back to RSS."""
    wanted = list(platform_.get('memory_gated', DEFAULT_MEMORY_GATED))
    notes = {}
    if 'memory_pss_bytes' in wanted and not valid_pairs(paired(rounds, 'head', 'base', 'memory_pss_bytes')):
        # A report without Pss (an old base) falls back to summed RSS on both sides.
        wanted = [metric if metric != 'memory_pss_bytes' else 'memory_rss_bytes' for metric in wanted]
        wanted = [metric for index, metric in enumerate(wanted) if metric not in wanted[:index]]
        notes['memory_rss_bytes'] = 'Pss unavailable, summed RSS used'
    return wanted, notes


def evaluate_workload(name, settings, tolerances, measurement, platform_=None):
    """All checks of one workload from its measurement record.

    `settings` is the workload's (see effective_settings), `tolerances` the default ones
    (`settings['tolerances']` layers over them) and `platform_` the platform's section.
    """
    platform_ = platform_ or {}

    def harness(note):
        return [{'workload': name, 'kind': HARNESS, 'metric': 'measurement', 'status': FAIL, 'note': note}]

    if not isinstance(measurement, dict):
        return harness('no measurement record: the workload did not run')
    if measurement.get('status') != 'ok':
        return harness(f"workload failed: {measurement.get('error') or 'no error recorded'}")
    rounds = measurement.get('rounds', [])
    measured = [entry for entry in rounds if not entry.get('warmup')]
    minimum = settings.get('min_rounds', 5)
    if len(measured) < minimum:
        return harness(f'{len(measured)} measured rounds, at least {minimum} are required')
    tolerance = {**tolerances, **settings.get('tolerances', {})}
    checks = []
    memory, memory_notes = gated_memory(rounds, platform_)
    gated = [*TIME_METRICS, *memory]
    for metric in gated:
        check = _paired_check(rounds, name, metric, 'base')
        if check is None:
            checks.extend(harness(f'missing or non-positive {metric} measurements'))
            continue
        limit = tolerance[TOLERANCE_KEYS[metric]]
        status, note = regression_status(check, limit)
        if metric in memory_notes:
            note = (note + '; ' if note else '') + memory_notes[metric]
        checks.append({**check, 'kind': REGRESSION, 'status': status, 'note': note, 'tolerance': limit})
    # Every recorded memory measure that is not gated is shown for reference.
    for metric in MEMORY_METRICS:
        if metric in gated:
            continue
        check = _paired_check(rounds, name, metric, 'base')
        if check is not None:
            checks.append({**check, 'kind': REFERENCE, 'status': INFO, 'note': 'not gated'})
    targets_ = settings.get('absolute')
    if targets_ is not None:
        for metric in ('wall_seconds', 'cpu_seconds', 'memory_rss_bytes', 'memory_harness_pss_bytes',
                       'memory_footprint_bytes'):
            check = _paired_check(rounds, name, metric, 'stryker')
            if check is None:
                if metric in ('memory_harness_pss_bytes', 'memory_footprint_bytes'):
                    continue  # a platform or kernel without that measurement, or one from before it was recorded
                checks.extend(harness(f'missing or non-positive Stryker {metric} measurements'))
                continue
            check['kind'] = ABSOLUTE if metric in targets_ else REFERENCE
            if metric in targets_:
                check['target'] = targets_[metric]
                check['status'], check['note'] = absolute_status(check, targets_[metric])
            else:
                goal = settings.get('memory_goal_vs_stryker')
                check['status'] = INFO
                if metric == 'memory_rss_bytes' and goal:
                    # The goal is judged on summed RSS only; the other figures are context.
                    check['note'] = ('not enforced absolutely; only the no-regression rule applies'
                                     f"; goal {goal:.2f}, gap {check['median'] - goal:+.3f}")
                elif metric == 'memory_rss_bytes':
                    check['note'] = 'not enforced absolutely; only the no-regression rule applies'
                else:
                    check['note'] = 'reference, no goal'
            checks.append(check)
    checks.append(outcome_check(name, measurement))
    return checks


def apply_labels(checks, labels):
    """Downgrade failures per the labels; each downgraded check keeps its raw status."""
    labels = set(labels)
    for check in checks:
        check['raw_status'] = check['status']
        if check['status'] != FAIL:
            continue
        if check['kind'] in (REGRESSION, ABSOLUTE) and LABEL_ACCEPT_REGRESSION in labels:
            check['status'] = WARN
            check['note'] = (check['note'] + '; ' if check['note'] else '') + f'accepted by label {LABEL_ACCEPT_REGRESSION}'
        elif check['kind'] == OUTCOME and LABEL_OUTCOMES_CHANGED in labels:
            check['status'] = WARN
            check['note'] = (check['note'] + '; ' if check['note'] else '') + f'accepted by label {LABEL_OUTCOMES_CHANGED}'
    return checks


def adopt_old_macos_sampled(measurement):
    """Before the field split, a macOS run stored Oximut's sampled RSS as `memory_pss_bytes`.

    Old artifacts keep being decidable: the sampled figure moves to its own field and the
    (never real on macOS) Pss becomes null.
    """
    if not isinstance(measurement, dict):
        return measurement
    for entry in measurement.get('rounds', []):
        for run in (entry.get('runs') or {}).values():
            if isinstance(run, dict) and 'memory_oximut_rss_bytes' not in run:
                run['memory_oximut_rss_bytes'] = run.get('memory_pss_bytes')
                run['memory_pss_bytes'] = None
    return measurement


def decide(config, measurements, labels, expected=None, platform=None):
    """The gate's verdict. `measurements` maps workload name to its record (or None).

    `platform` names a section of config['platforms'] (workers, tolerances, gated memory).
    An unknown platform name raises ValueError.
    """
    names = list(expected) if expected is not None else list(measurements)
    platform_ = platform_settings(config, platform)
    checks = []
    for name in names:
        settings = effective_settings(config, platform, name)
        measurement = measurements.get(name)
        if platform == 'macos-arm64':
            measurement = adopt_old_macos_sampled(measurement)
        checks.extend(evaluate_workload(name, settings, config['tolerances'], measurement, platform_))
    if not names:
        checks.append({'workload': '-', 'kind': HARNESS, 'metric': 'measurement', 'status': FAIL,
                       'note': 'no workloads were measured'})
    apply_labels(checks, labels)
    failed = [check for check in checks if check['status'] == FAIL]
    warned = [check for check in checks if check['status'] == WARN]
    return {'passed': not failed, 'failed': len(failed), 'warnings': len(warned), 'platform': platform,
            'labels': sorted(set(labels) & {LABEL_ACCEPT_REGRESSION, LABEL_OUTCOMES_CHANGED, LABEL_FULL}),
            'tolerances': config['tolerances'], 'checks': checks}


# --- rendering --------------------------------------------------------------------------

def metric_name(metric, platform=None):
    return PLATFORM_METRIC_NAMES.get(platform, {}).get(metric) or METRIC_NAMES.get(metric, metric)


def _value(metric, value):
    if not _finite(value):
        return '-'
    if metric.endswith('_bytes'):
        return f'{value / 2**20:.0f} MiB'
    return f'{value:.2f} s'


def _interval(check):
    return f"{check['ci'][0]:.3f}-{check['ci'][1]:.3f}" if 'ci' in check else '-'


def _row(check, platform=None):
    limit = (f"+{check['tolerance'] * 100:.0f}%" if 'tolerance' in check else
             f"≤ {check['target']:.2f}" if 'target' in check else '-')
    if 'numerator' not in check:
        return (f"| {check['workload']} | {check['metric']} | - | - | - | - | - | {check['status']} | {check['note']} |")
    metric = check['metric']
    return (f"| {check['workload']} | {metric_name(metric, platform)} | {_value(metric, check['denominator_median'])} | "
            f"{_value(metric, check['numerator_median'])} | {check['median']:.3f} | {_interval(check)} | {limit} | "
            f"{check['status']} | {check['note']} |")


def render_markdown(decision, plan=None):
    """Job summary: one table per comparison family, then the outcome and harness checks."""
    plan = plan or {}
    lines = ['## Performance gate' + (f" ({decision['platform']})" if decision.get('platform') else '')
             + ': ' + ('PASS' if decision['passed'] else 'FAIL')]
    if plan:
        lines.append(f"Head `{plan.get('head_commit', '?')[:12]}` against base `{plan.get('base_commit', '?')[:12]}`"
                     + (' (noise run: head and base are the same commit)' if plan.get('noise') else '')
                     + f" on {plan.get('machine', {}).get('cpu_model', 'unknown CPU')}, "
                       f"{plan.get('machine', {}).get('usable_cpus', '?')} usable CPUs.")
        node = plan.get('node') or {}
        if node.get('base') != node.get('head'):
            lines.append(f"Node differs: base on {node.get('base')}, head on {node.get('head')}.")
    if decision['labels']:
        lines.append('Labels: ' + ', '.join(f'`{label}`' for label in decision['labels']))
    lines.append(f"{decision['failed']} failure(s), {decision['warnings']} warning(s).")
    header = ('| workload | metric | {a} | {b} | ratio {r} | 95% CI | {limit} | status | note |\n'
              '|---|---|---:|---:|---:|---|---|---|---|')
    sections = (
        ('Head against base (paired median ratio head/base, must stay within tolerance)',
         lambda c: c.get('denominator') == 'base', ('base', 'head', 'head/base', 'tolerance')),
        ('Head against StrykerJS (paired median ratio Oximut/Stryker)',
         lambda c: c.get('denominator') == 'stryker', ('Stryker', 'head', 'Oximut/Stryker', 'target')))
    for title, selector, (a, b, r, limit) in sections:
        rows = [check for check in decision['checks'] if selector(check)]
        if rows:
            lines += ['', f'### {title}', header.format(a=a, b=b, r=r, limit=limit)]
            lines += [_row(check, decision.get('platform')) for check in rows]
    other = [check for check in decision['checks'] if 'numerator' not in check]
    if other:
        lines += ['', '### Outcome identity and measurement checks',
                  '| workload | check | status | note |', '|---|---|---|---|']
        for check in other:
            lines.append(f"| {check['workload']} | {check['metric']} | {check['status']} | {check['note']} |")
        for check in other:
            diff = check.get('diff')
            if diff and diff.get('examples'):
                lines += ['', f"Outcome differences on `{check['workload']}` (first {len(diff['examples'])}):"]
                lines += [f"- `{item['identity']}`: {item['base']} -> {item['head']}" for item in diff['examples']]
            if check.get('round_changes'):
                lines += ['', f"Outcomes that changed between rounds on `{check['workload']}` (first run -> this round):"]
                lines += [f"- `{item['identity']}`: {item['first']} -> {item['now']} ({item['label']}, round {item['round']})"
                          for item in check['round_changes']]
    lines += ['', 'Regression rule: fail when the paired median ratio exceeds 1 + tolerance and the 95% bootstrap '
                  'interval lower bound is above 1.0. See docs/perf-gate.md for labels and how to rerun.']
    return '\n'.join(lines) + '\n'
