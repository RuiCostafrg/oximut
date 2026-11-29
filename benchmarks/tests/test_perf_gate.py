"""The performance gate's decisions: regression with intervals, tolerances, targets, outcomes, labels."""
from pathlib import Path
import contextlib
import io
import json
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import perf_gate
import perf_gate_rules as rules

CONFIG = {
    'tolerances': {'wall_seconds': .05, 'cpu_seconds': .05, 'memory': .05},
    'workloads': {
        'w': {'kind': 'colord', 'min_rounds': 5, 'absolute': {'wall_seconds': .50, 'cpu_seconds': .80}, 'memory_goal_vs_stryker': .80},
        'small': {'kind': 'multi-project', 'min_rounds': 5},
    },
}
WALL, CPU, PSS, RSS = 'wall_seconds', 'cpu_seconds', 'memory_pss_bytes', 'memory_rss_bytes'


def run(wall, cpu, pss, rss, sha='sha'):
    return {WALL: wall, CPU: cpu, PSS: pss, RSS: rss, 'outcome_sha256': sha, 'mutants': 3}


def measurement(head_factor=1., *, rounds=6, noise=(0, 0, 0, 0, 0, 0), head_sha='sha', base_sha='sha',
               warmup_head_factor=1.):
    """Base 10 s / 20 s CPU / 100 MiB; head scaled by head_factor (per metric) plus per-round noise."""
    factors = head_factor if isinstance(head_factor, dict) else {WALL: head_factor, CPU: head_factor, PSS: head_factor}
    entries = []
    for index in range(rounds + 1):
        warmup = index == 0
        jitter = 1 + noise[(index - 1) % len(noise)] if not warmup else 1
        scale = warmup_head_factor if warmup else 1
        runs = {
            'base': run(10., 20., 100 * 2**20, 120 * 2**20, base_sha),
            'head': run(10. * factors.get(WALL, 1) * jitter * scale, 20. * factors.get(CPU, 1) * jitter * scale,
                        100 * 2**20 * factors.get(PSS, 1) * jitter, 120 * 2**20 * factors.get(PSS, 1), head_sha),
        }
        entries.append({'round': index, 'warmup': warmup, 'order': ['base', 'head'], 'runs': runs})
    return {'status': 'ok', 'error': None, 'rounds': entries,
            'base_outcomes': {'a': 'killed', 'b': 'survived'}, 'head_outcomes': {'a': 'killed', 'b': 'killed'}}


def stryker_ratio(wall, cpu, rss, base=(10., 20., 120 * 2**20)):
    """A Stryker record such that head/stryker has the given wall/CPU/RSS ratios for a head equal to base."""
    return {WALL: base[0] / wall, CPU: base[1] / cpu, RSS: base[2] / rss, 'outcome_sha256': None}


def with_stryker(record, wall, cpu, rss):
    for entry in record['rounds']:
        entry['runs']['stryker'] = stryker_ratio(wall, cpu, rss)
    return record


def decide(record, labels=(), small=None, cfg=CONFIG):
    # Stryker rows only matter for the workload that declares absolute targets.
    measurements = {'w': record}
    expected = ['w']
    if small is not None:
        measurements['small'] = small
        expected.append('small')
    return rules.decide(cfg, measurements, labels, expected=expected)


def find(decision, metric, kind=None, denominator=None):
    rows = [c for c in decision['checks'] if c['metric'] == metric and (kind is None or c['kind'] == kind)
            and (denominator is None or c.get('denominator') == denominator)]
    assert len(rows) == 1, rows
    return rows[0]


def ok_record(**kwargs):
    return with_stryker(measurement(**kwargs), .30, .40, .90)


class RegressionTests(unittest.TestCase):
    def test_identical_candidates_pass_everything(self):
        decision = decide(ok_record())
        self.assertTrue(decision['passed'], decision['checks'])
        self.assertEqual(decision['failed'], 0)
        for metric in (WALL, CPU, PSS):
            self.assertEqual(find(decision, metric, rules.REGRESSION)['status'], rules.PASS)

    def test_a_consistent_slowdown_beyond_tolerance_fails_with_interval_above_one(self):
        decision = decide(ok_record(head_factor={WALL: 1.10}))
        wall = find(decision, WALL, rules.REGRESSION)
        self.assertEqual(wall['status'], rules.FAIL)
        self.assertGreater(wall['ci'][0], 1.0)
        self.assertAlmostEqual(wall['median'], 1.10)
        self.assertFalse(decision['passed'])
        # The other metrics did not regress.
        self.assertEqual(find(decision, CPU, rules.REGRESSION)['status'], rules.PASS)

    def test_each_gated_metric_can_fail_on_its_own(self):
        for metric in (WALL, CPU, PSS):
            with self.subTest(metric=metric):
                decision = decide(ok_record(head_factor={metric: 1.2}))
                failed = [c['metric'] for c in decision['checks'] if c['status'] == rules.FAIL]
                self.assertEqual(failed, [metric])

    def test_tolerance_edge_exactly_five_percent_passes_just_above_fails(self):
        at_edge = decide(ok_record(head_factor={WALL: 1.05}))
        self.assertEqual(find(at_edge, WALL, rules.REGRESSION)['status'], rules.PASS)
        above = decide(ok_record(head_factor={WALL: 1.0501}))
        self.assertEqual(find(above, WALL, rules.REGRESSION)['status'], rules.FAIL)
        below = decide(ok_record(head_factor={WALL: 1.0499}))
        self.assertEqual(find(below, WALL, rules.REGRESSION)['status'], rules.PASS)

    def test_a_slowdown_within_tolerance_passes_even_when_significant(self):
        decision = decide(ok_record(head_factor={WALL: 1.03}))
        wall = find(decision, WALL, rules.REGRESSION)
        self.assertGreater(wall['ci'][0], 1.0)
        self.assertEqual(wall['status'], rules.PASS)

    def test_large_median_with_interval_including_one_is_a_warning_not_a_failure(self):
        # Noisy: ratios straddle 1.0 although the median is 1.08.
        noise = (-.10, .08, .30, .08, .08, -.10)
        decision = decide(ok_record(noise=noise))
        wall = find(decision, WALL, rules.REGRESSION)
        self.assertGreater(wall['median'], 1.05)
        self.assertLessEqual(wall['ci'][0], 1.0)
        self.assertEqual(wall['status'], rules.WARN)
        self.assertTrue(decision['passed'])
        self.assertEqual(decision['warnings'], 3)  # wall, CPU and Pss move together here

    def test_a_faster_head_passes(self):
        decision = decide(ok_record(head_factor=.7))
        self.assertTrue(decision['passed'])
        self.assertLess(find(decision, WALL, rules.REGRESSION)['median'], .71)

    def test_warmup_rounds_do_not_count(self):
        decision = decide(ok_record(warmup_head_factor=5.))
        self.assertTrue(decision['passed'])

    def test_per_workload_tolerance_overrides_the_default(self):
        cfg = {**CONFIG, 'workloads': {**CONFIG['workloads'], 'w': {**CONFIG['workloads']['w'],
               'tolerances': {WALL: .15}}}}
        decision = decide(ok_record(head_factor={WALL: 1.10}), cfg=cfg)
        self.assertEqual(find(decision, WALL, rules.REGRESSION)['status'], rules.PASS)
        self.assertEqual(find(decision, WALL, rules.REGRESSION)['tolerance'], .15)

    def test_memory_regression_is_judged_on_pss_not_summed_rss(self):
        record = ok_record()
        for entry in record['rounds']:
            entry['runs']['head'][RSS] = 120 * 2**20 * 1.5  # RSS alone doubles-counts shared pages
        decision = decide(record)
        self.assertEqual(find(decision, PSS, rules.REGRESSION)['status'], rules.PASS)
        reference = find(decision, RSS, rules.REFERENCE, 'base')
        self.assertEqual(reference['status'], rules.INFO)
        self.assertAlmostEqual(reference['median'], 1.5)
        self.assertTrue(decision['passed'])

    def test_missing_pss_falls_back_to_summed_rss(self):
        record = ok_record(head_factor={PSS: 1.3})
        for entry in record['rounds']:
            for label in ('base', 'head'):
                entry['runs'][label][PSS] = None
            entry['runs']['head'][RSS] = 120 * 2**20 * 1.3
        decision = decide(record)
        memory = find(decision, RSS, rules.REGRESSION)
        self.assertEqual(memory['status'], rules.FAIL)
        self.assertIn('Pss unavailable', memory['note'])


class AbsoluteTargetTests(unittest.TestCase):
    def test_wall_and_cpu_targets_pass_at_the_boundary_and_fail_above(self):
        passing = decide(with_stryker(measurement(), .50, .80, .90))
        self.assertEqual(find(passing, WALL, rules.ABSOLUTE)['status'], rules.PASS)
        self.assertEqual(find(passing, CPU, rules.ABSOLUTE)['status'], rules.PASS)
        failing = decide(with_stryker(measurement(), .5001, .8001, .90))
        self.assertEqual(find(failing, WALL, rules.ABSOLUTE)['status'], rules.FAIL)
        self.assertEqual(find(failing, CPU, rules.ABSOLUTE)['status'], rules.FAIL)
        self.assertFalse(failing['passed'])

    def test_a_miss_of_only_one_target_fails(self):
        decision = decide(with_stryker(measurement(), .45, .85, .90))
        self.assertEqual(find(decision, WALL, rules.ABSOLUTE)['status'], rules.PASS)
        self.assertEqual(find(decision, CPU, rules.ABSOLUTE)['status'], rules.FAIL)
        self.assertFalse(decision['passed'])

    def test_memory_against_stryker_is_reported_and_never_enforced(self):
        decision = decide(with_stryker(measurement(), .40, .40, 1.50))
        memory = find(decision, RSS, rules.REFERENCE, 'stryker')
        self.assertEqual(memory['status'], rules.INFO)
        self.assertIn('not enforced', memory['note'])
        self.assertIn('gap', memory['note'])
        self.assertTrue(decision['passed'])

    def test_workloads_without_targets_have_no_stryker_rows(self):
        small = measurement()
        decision = decide(ok_record(), small=small)
        self.assertEqual([c for c in decision['checks'] if c['workload'] == 'small' and c.get('denominator') == 'stryker'], [])
        self.assertTrue(decision['passed'], decision['checks'])

    def test_a_missing_stryker_run_is_a_harness_failure(self):
        decision = decide(measurement())
        self.assertFalse(decision['passed'])
        self.assertTrue(any(c['kind'] == rules.HARNESS and 'Stryker' in c['note'] for c in decision['checks']))


class OutcomeTests(unittest.TestCase):
    def test_identical_digests_pass(self):
        outcome = [c for c in decide(ok_record())['checks'] if c['kind'] == rules.OUTCOME][0]
        self.assertEqual(outcome['status'], rules.PASS)

    def test_different_digests_fail_with_a_diff_summary(self):
        decision = decide(ok_record(head_sha='other'))
        outcome = [c for c in decision['checks'] if c['kind'] == rules.OUTCOME][0]
        self.assertEqual(outcome['status'], rules.FAIL)
        self.assertFalse(decision['passed'])
        self.assertEqual(outcome['diff']['changed_outcome'], 1)
        self.assertIn('1 changed outcome', outcome['note'])
        self.assertEqual(outcome['diff']['examples'], [{'identity': 'b', 'base': 'survived', 'head': 'killed'}])

    def test_an_unstable_candidate_is_reported_as_unstable(self):
        record = ok_record()
        record['rounds'][3]['runs']['head']['outcome_sha256'] = 'flaky'
        decision = decide(record)
        outcome = [c for c in decision['checks'] if c['kind'] == rules.OUTCOME][0]
        self.assertEqual(outcome['status'], rules.FAIL)
        self.assertIn('unstable', outcome['note'])

    def test_missing_digests_fail_as_a_harness_problem(self):
        record = ok_record()
        for entry in record['rounds']:
            entry['runs']['head'].pop('outcome_sha256')
        decision = decide(record)
        self.assertFalse(decision['passed'])
        self.assertTrue(any(c['kind'] == rules.HARNESS for c in decision['checks']))

    def test_warmup_outcomes_count_too(self):
        record = ok_record()
        record['rounds'][0]['runs']['base']['outcome_sha256'] = 'warmup-only'
        self.assertFalse(decide(record)['passed'])


class LabelTests(unittest.TestCase):
    def test_accept_regression_turns_performance_failures_into_warnings(self):
        record = ok_record(head_factor={WALL: 1.3})
        failing = decide(record)
        accepted = decide(ok_record(head_factor={WALL: 1.3}), [rules.LABEL_ACCEPT_REGRESSION])
        self.assertFalse(failing['passed'])
        self.assertTrue(accepted['passed'])
        wall = find(accepted, WALL, rules.REGRESSION)
        self.assertEqual((wall['status'], wall['raw_status']), (rules.WARN, rules.FAIL))
        self.assertIn(rules.LABEL_ACCEPT_REGRESSION, wall['note'])
        self.assertEqual(accepted['warnings'], 1)

    def test_accept_regression_also_covers_the_absolute_targets(self):
        decision = decide(with_stryker(measurement(), .6, .9, .9), [rules.LABEL_ACCEPT_REGRESSION])
        self.assertTrue(decision['passed'])
        self.assertEqual(find(decision, WALL, rules.ABSOLUTE)['status'], rules.WARN)

    def test_accept_regression_does_not_excuse_outcome_changes(self):
        decision = decide(ok_record(head_sha='other'), [rules.LABEL_ACCEPT_REGRESSION])
        self.assertFalse(decision['passed'])

    def test_outcomes_changed_accepts_the_diff_but_still_enforces_performance(self):
        outcomes_only = decide(ok_record(head_sha='other'), [rules.LABEL_OUTCOMES_CHANGED])
        self.assertTrue(outcomes_only['passed'])
        outcome = [c for c in outcomes_only['checks'] if c['kind'] == rules.OUTCOME][0]
        self.assertEqual(outcome['status'], rules.WARN)
        self.assertEqual(outcome['diff']['changed_outcome'], 1)
        slow = decide(ok_record(head_sha='other', head_factor={WALL: 1.3}), [rules.LABEL_OUTCOMES_CHANGED])
        self.assertFalse(slow['passed'])

    def test_both_labels_together_accept_both(self):
        decision = decide(ok_record(head_sha='other', head_factor={WALL: 1.3}),
                          [rules.LABEL_OUTCOMES_CHANGED, rules.LABEL_ACCEPT_REGRESSION])
        self.assertTrue(decision['passed'])
        self.assertEqual(decision['warnings'], 2)

    def test_unrelated_labels_change_nothing(self):
        decision = decide(ok_record(head_factor={WALL: 1.3}), ['bug', 'perf-gate:accept'])
        self.assertFalse(decision['passed'])

    def test_no_label_excuses_a_failed_measurement(self):
        failed = {'status': 'failed', 'error': 'round 2 head: timed out', 'rounds': []}
        decision = decide(failed, [rules.LABEL_ACCEPT_REGRESSION, rules.LABEL_OUTCOMES_CHANGED])
        self.assertFalse(decision['passed'])
        self.assertIn('timed out', decision['checks'][0]['note'])


class MeasurementProblemTests(unittest.TestCase):
    def test_too_few_measured_rounds_fail(self):
        decision = decide(ok_record(rounds=4))
        self.assertFalse(decision['passed'])
        self.assertIn('4 measured rounds', decision['checks'][0]['note'])

    def test_a_workload_with_no_record_fails(self):
        decision = rules.decide(CONFIG, {}, [], expected=['w'])
        self.assertFalse(decision['passed'])
        self.assertIn('did not run', decision['checks'][0]['note'])

    def test_nothing_measured_fails(self):
        self.assertFalse(rules.decide(CONFIG, {}, [], expected=[])['passed'])

    def test_non_positive_values_are_rejected_not_divided(self):
        record = ok_record()
        record['rounds'][2]['runs']['base'][WALL] = 0
        decision = decide(record)
        self.assertFalse(decision['passed'])
        self.assertTrue(any(c['kind'] == rules.HARNESS for c in decision['checks']))

    def test_min_rounds_can_be_lowered_per_workload(self):
        cfg = {**CONFIG, 'workloads': {**CONFIG['workloads'], 'w': {**CONFIG['workloads']['w'], 'min_rounds': 3}}}
        self.assertTrue(decide(ok_record(rounds=3), cfg=cfg)['passed'])


class PlanTests(unittest.TestCase):
    def test_rounds_alternate_and_stryker_sits_between_the_candidates(self):
        self.assertEqual(perf_gate.round_order(0, True), ['base', 'stryker', 'head'])
        self.assertEqual(perf_gate.round_order(1, True), ['head', 'stryker', 'base'])
        self.assertEqual(perf_gate.round_order(0, False), ['base', 'head'])
        self.assertEqual(perf_gate.round_order(1, False), ['head', 'base'])
        firsts = [perf_gate.round_order(i, False)[0] for i in range(6)]
        self.assertEqual(firsts, ['base', 'head'] * 3)

    def test_the_checked_in_config_selects_workloads_by_profile(self):
        config = perf_gate.load_config()
        self.assertEqual(perf_gate.select_workloads(config, 'pr'), ['colord-scale', 'ufo', 'tslog'])
        self.assertEqual(perf_gate.select_workloads(config, 'full'), ['es-toolkit-no-globalthis'])
        self.assertEqual(perf_gate.select_workloads(config, 'all'), list(config['workloads']))
        self.assertEqual(perf_gate.select_workloads(config, 'pr', ['tslog']), ['tslog'])
        with self.assertRaises(ValueError):
            perf_gate.select_workloads(config, 'pr', ['nope'])

    def test_the_checked_in_tolerances_and_targets_match_the_project_goals(self):
        config = perf_gate.load_config()
        self.assertEqual(set(config['tolerances']), {'wall_seconds', 'cpu_seconds', 'memory'})
        self.assertEqual(config['workloads']['colord-scale']['absolute'], {'wall_seconds': .5, 'cpu_seconds': .8})
        self.assertNotIn('memory_rss_bytes', config['workloads']['colord-scale']['absolute'])
        for settings in config['workloads'].values():
            self.assertGreaterEqual(settings['rounds'], settings['min_rounds'])
            self.assertLessEqual(settings['workers'], 4)

    def test_labels_parse_from_json_or_words(self):
        self.assertEqual(perf_gate.parse_labels('["a","perf-gate:accept-regression"]'), ['a', 'perf-gate:accept-regression'])
        self.assertEqual(perf_gate.parse_labels('a b'), ['a', 'b'])
        self.assertEqual(perf_gate.parse_labels(''), [])
        self.assertEqual(perf_gate.parse_labels('[]'), [])
        with self.assertRaises(ValueError):
            perf_gate.parse_labels('[1]')


class CommandTests(unittest.TestCase):
    def run_decide(self, record, labels=''):
        config = {'tolerances': CONFIG['tolerances'], 'workloads': {'colord-scale': CONFIG['workloads']['w']}}
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / 'cfg.json').write_text(json.dumps(config))
            (root / 'plan.json').write_text(json.dumps({'workloads': ['colord-scale'], 'base_commit': 'a' * 40,
                                                        'head_commit': 'b' * 40, 'noise': False,
                                                        'machine': {'cpu_model': 'Test CPU', 'usable_cpus': 4}}))
            (root / 'workload-colord-scale.json').write_text(json.dumps(record))
            summary = root / 'step-summary.md'
            with contextlib.redirect_stdout(io.StringIO()) as out:
                code = perf_gate.main(['decide', '--config', str(root / 'cfg.json'), '--measurements', str(root),
                                       '--labels', labels, '--summary', str(summary)])
            return code, out.getvalue(), summary.read_text(), json.loads((root / 'decision.json').read_text())

    def test_exit_code_summary_and_decision_file(self):
        code, out, summary, decision = self.run_decide(ok_record())
        self.assertEqual(code, 0)
        self.assertIn('Performance gate: PASS', summary)
        self.assertIn('Test CPU', summary)
        self.assertTrue(decision['passed'])
        code, _, summary, decision = self.run_decide(ok_record(head_factor={WALL: 1.2}))
        self.assertEqual(code, 1)
        self.assertIn('Performance gate: FAIL', summary)
        self.assertIn('| colord-scale | wall time |', summary)
        self.assertIn('FAIL', summary)
        self.assertIn('Oximut/Stryker', summary)
        self.assertFalse(decision['passed'])

    def test_the_label_env_format_reaches_the_rules(self):
        code, _, summary, _ = self.run_decide(ok_record(head_factor={WALL: 1.2}), '["perf-gate:accept-regression"]')
        self.assertEqual(code, 0)
        self.assertIn('accepted by label', summary)

    def test_a_missing_measurement_file_fails(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / 'plan.json').write_text(json.dumps({'workloads': ['colord-scale']}))
            with contextlib.redirect_stdout(io.StringIO()):
                self.assertEqual(perf_gate.main(['decide', '--measurements', str(root)]), 1)


if __name__ == '__main__':
    unittest.main()
