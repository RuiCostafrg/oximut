"""The performance gate's decisions: regression with intervals, tolerances, targets, outcomes, labels."""
from pathlib import Path
import contextlib
import io
import json
import os
import sys
import tempfile
from types import SimpleNamespace
import unittest
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import perf_gate
import perf_gate_rules as rules

LINUX, MACOS = 'linux-x64', 'macos-arm64'
CONFIG = {
    'tolerances': {'wall_seconds': .05, 'cpu_seconds': .05, 'memory': .05, 'memory_rss': .05},
    'workloads': {
        'w': {'kind': 'colord', 'workers': 4, 'rounds': 8, 'min_rounds': 5,
              'absolute': {'wall_seconds': .50, 'cpu_seconds': .80}, 'memory_goal_vs_stryker': .80},
        'small': {'kind': 'multi-project', 'workers': 4, 'rounds': 8, 'min_rounds': 5},
    },
    'platforms': {
        LINUX: {'memory_gated': ['memory_pss_bytes', 'memory_rss_bytes']},
        MACOS: {'workers': 2, 'memory_gated': ['memory_rss_bytes']},
    },
}
WALL, CPU, PSS, RSS = 'wall_seconds', 'cpu_seconds', 'memory_pss_bytes', 'memory_rss_bytes'
OXIMUT_RSS = 'memory_oximut_rss_bytes'
FOOTPRINT = 'memory_footprint_bytes'


def run(wall, cpu, pss, rss, sha='sha'):
    return {WALL: wall, CPU: cpu, PSS: pss, RSS: rss, 'outcome_sha256': sha, 'mutants': 3}


def measurement(head_factor=1., *, rounds=6, noise=(0, 0, 0, 0, 0, 0), head_sha='sha', base_sha='sha',
               warmup_head_factor=1.):
    """Base 10 s / 20 s CPU / 100 MiB; head scaled by head_factor (per metric) plus per-round noise."""
    # A single factor scales wall, CPU and Pss together; summed RSS moves only when asked to.
    factors = head_factor if isinstance(head_factor, dict) else {WALL: head_factor, CPU: head_factor, PSS: head_factor}
    entries = []
    for index in range(rounds + 1):
        warmup = index == 0
        jitter = 1 + noise[(index - 1) % len(noise)] if not warmup else 1
        scale = warmup_head_factor if warmup else 1
        runs = {
            'base': run(10., 20., 100 * 2**20, 120 * 2**20, base_sha),
            'head': run(10. * factors.get(WALL, 1) * jitter * scale, 20. * factors.get(CPU, 1) * jitter * scale,
                        100 * 2**20 * factors.get(PSS, 1) * jitter, 120 * 2**20 * factors.get(RSS, 1) * jitter, head_sha),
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


def decide(record, labels=(), small=None, cfg=CONFIG, platform=LINUX):
    # Stryker rows only matter for the workload that declares absolute targets.
    measurements = {'w': record}
    expected = ['w']
    if small is not None:
        measurements['small'] = small
        expected.append('small')
    if platform == MACOS:
        for text in measurements.values():
            macos_record(text)
    return rules.decide(cfg, measurements, labels, expected=expected, platform=platform)


def macos_record(record):
    """Store the sampled figure where a macOS run_record puts it: real Pss does not exist there."""
    for entry in record['rounds']:
        for run in entry['runs'].values():
            if PSS in run:
                run[OXIMUT_RSS] = run[PSS]
                run[PSS] = None
    return record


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
        for metric in (WALL, CPU, PSS, RSS):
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
        for metric in (WALL, CPU, PSS, RSS):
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
        self.assertEqual(decision['warnings'], 4)  # wall, CPU, Pss and summed RSS move together here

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

    def test_linux_gates_summed_rss_beside_pss_and_each_fails_alone(self):
        rss = decide(ok_record(head_factor={RSS: 1.5}))
        self.assertEqual(find(rss, RSS, rules.REGRESSION)['status'], rules.FAIL)
        self.assertEqual(find(rss, PSS, rules.REGRESSION)['status'], rules.PASS)
        self.assertFalse(rss['passed'])
        pss = decide(ok_record(head_factor={PSS: 1.5}))
        self.assertEqual(find(pss, PSS, rules.REGRESSION)['status'], rules.FAIL)
        self.assertEqual(find(pss, RSS, rules.REGRESSION)['status'], rules.PASS)
        self.assertFalse(pss['passed'])

    def test_a_memory_improvement_in_rss_with_flat_pss_passes(self):
        decision = decide(ok_record(head_factor={RSS: .8}))
        self.assertTrue(decision['passed'])
        self.assertLess(find(decision, RSS, rules.REGRESSION)['median'], .81)

    def test_the_rss_tolerance_is_its_own_setting(self):
        cfg = {**CONFIG, 'tolerances': {**CONFIG['tolerances'], 'memory_rss': .20}}
        decision = decide(ok_record(head_factor={RSS: 1.10}), cfg=cfg)
        self.assertEqual(find(decision, RSS, rules.REGRESSION)['status'], rules.PASS)
        self.assertEqual(find(decision, RSS, rules.REGRESSION)['tolerance'], .20)
        # Pss keeps the 5% of 'memory'.
        self.assertEqual(find(decision, PSS, rules.REGRESSION)['tolerance'], .05)
        failing = decide(ok_record(head_factor={PSS: 1.10}), cfg=cfg)
        self.assertEqual(find(failing, PSS, rules.REGRESSION)['status'], rules.FAIL)

    def test_a_platform_without_a_memory_list_gates_pss_only(self):
        cfg = {**CONFIG, 'platforms': {LINUX: {}}}
        decision = decide(ok_record(head_factor={RSS: 1.5}), cfg=cfg)
        self.assertTrue(decision['passed'])
        reference = find(decision, RSS, rules.REFERENCE, 'base')
        self.assertEqual((reference['status'], reference['note']), (rules.INFO, 'not gated'))
        self.assertAlmostEqual(reference['median'], 1.5)
        # The default list still gates Oximut's own Pss, so a Pss-only regression fails.
        regressed = decide(ok_record(head_factor={PSS: 1.5}), cfg=cfg)
        self.assertEqual(find(regressed, PSS, rules.REGRESSION)['status'], rules.FAIL)
        self.assertFalse(regressed['passed'])

    def test_missing_pss_falls_back_to_summed_rss(self):
        record = ok_record(head_factor={RSS: 1.3})
        for entry in record['rounds']:
            for label in ('base', 'head'):
                entry['runs'][label][PSS] = None
        decision = decide(record)
        memory = find(decision, RSS, rules.REGRESSION)  # exactly one RSS check: no duplicate
        self.assertEqual(memory['status'], rules.FAIL)
        self.assertIn('Pss unavailable', memory['note'])
        self.assertEqual([c for c in decision['checks'] if c['metric'] == PSS], [])


class PlatformTests(unittest.TestCase):
    def mac(self, record, **kwargs):
        return decide(record, platform=MACOS, **kwargs)

    def test_macos_gates_wall_cpu_and_summed_rss_and_fails_on_an_rss_regression(self):
        decision = self.mac(ok_record(head_factor={RSS: 1.2}))
        self.assertEqual([c['metric'] for c in decision['checks'] if c['status'] == rules.FAIL], [RSS])
        self.assertFalse(decision['passed'])
        for metric in (WALL, CPU, RSS):
            self.assertEqual(find(decision, metric, rules.REGRESSION)['status'], rules.PASS if metric != RSS else rules.FAIL)

    def test_macos_does_not_gate_the_oximut_sampled_figure_but_still_shows_it(self):
        decision = self.mac(ok_record(head_factor={PSS: 1.5}))
        self.assertTrue(decision['passed'], decision['checks'])
        reference = find(decision, OXIMUT_RSS, rules.REFERENCE, 'base')
        self.assertEqual(reference['status'], rules.INFO)
        self.assertAlmostEqual(reference['median'], 1.5)

    def test_run_record_names_the_sampled_figure_by_platform(self):
        row = {'wall_seconds': 1., 'cpu_seconds': 2., 'peak_aggregate_rss_bytes': 120 * 2**20}
        report = {'resources': {'peakAggregateRssBytes': 99 * 2**20}}
        mac = perf_gate.run_record(row, None, 'sha', report, platform=MACOS)
        self.assertIsNone(mac[PSS])
        self.assertEqual(mac[OXIMUT_RSS], 99 * 2**20)
        linux = perf_gate.run_record(row, None, 'sha', report, platform=LINUX)
        self.assertEqual(linux[PSS], 99 * 2**20)
        self.assertIsNone(linux[OXIMUT_RSS])

    def test_an_old_macos_artifact_still_decides_with_its_sampled_figure(self):
        decision = rules.decide(CONFIG, {'w': ok_record(head_factor={PSS: 1.5})}, [],
                                expected=['w'], platform=MACOS)
        self.assertTrue(decision['passed'], decision['checks'])
        self.assertAlmostEqual(find(decision, OXIMUT_RSS, rules.REFERENCE, 'base')['median'], 1.5)
        self.assertEqual([c for c in decision['checks'] if c['metric'] == PSS], [])

    def test_an_unknown_platform_is_an_error_not_a_silent_default(self):
        with self.assertRaises(ValueError) as caught:
            rules.decide(CONFIG, {}, [], expected=['w'], platform='windows-x64')
        message = str(caught.exception)
        for part in ('windows-x64', 'linux-x64', 'macos-arm64'):
            self.assertIn(part, message)
        # No platform keeps the legacy default: Pss only, with the config's tolerances.
        for platform in (None, ''):
            with self.subTest(platform=platform):
                legacy = rules.decide(CONFIG, {'w': ok_record()}, [], expected=['w'], platform=platform)
                self.assertTrue(legacy['passed'], legacy['checks'])

    def test_macos_records_phys_footprint_without_gating_it(self):
        def row(footprint):
            return perf_gate.run_record(
                {'wall_seconds': 10., 'cpu_seconds': 20., 'peak_aggregate_rss_bytes': 120 * 2**20,
                 'peak_aggregate_footprint_bytes': footprint}, None, 'sha', None, platform=MACOS)

        rounds = []
        for index in range(6):
            rounds.append({'round': index, 'warmup': False, 'order': ['base', 'stryker', 'head'], 'runs': {
                'base': row(90 * 2**20), 'head': row(180 * 2**20),
                'stryker': {'wall_seconds': 20., 'cpu_seconds': 40., 'memory_rss_bytes': 120 * 2**20,
                            'memory_footprint_bytes': 360 * 2**20, 'outcome_sha256': None}}})
        self.assertEqual(rounds[0]['runs']['head'][FOOTPRINT], 180 * 2**20)
        self.assertIsNone(rounds[0]['runs']['head'][PSS])
        decision = self.mac({'status': 'ok', 'error': None, 'rounds': rounds})
        self.assertTrue(decision['passed'], decision['checks'])
        self.assertAlmostEqual(find(decision, FOOTPRINT, rules.REFERENCE, 'base')['median'], 2.0)
        stryker = find(decision, FOOTPRINT, rules.REFERENCE, 'stryker')
        self.assertEqual((stryker['status'], stryker['note']), (rules.INFO, 'reference, no goal'))
        self.assertAlmostEqual(stryker['median'], .5)

    def test_footprint_absent_is_not_a_failure(self):
        self.assertTrue(self.mac(ok_record())['passed'])

    def test_macos_still_fails_on_wall_and_cpu(self):
        for metric in (WALL, CPU):
            with self.subTest(metric=metric):
                decision = self.mac(ok_record(head_factor={metric: 1.2}))
                self.assertEqual([c['metric'] for c in decision['checks'] if c['status'] == rules.FAIL], [metric])

    def test_macos_summed_rss_against_stryker_is_printed_with_the_gap_and_never_enforced(self):
        decision = self.mac(with_stryker(measurement(), .40, .40, 1.10))
        memory = find(decision, RSS, rules.REFERENCE, 'stryker')
        self.assertEqual(memory['status'], rules.INFO)
        self.assertAlmostEqual(memory['median'], 1.10)
        self.assertIn('gap +0.300', memory['note'])
        self.assertTrue(decision['passed'])
        self.assertEqual(decision['platform'], MACOS)

    def test_the_absolute_wall_and_cpu_targets_apply_on_macos_too(self):
        decision = self.mac(with_stryker(measurement(), .55, .90, .90))
        self.assertEqual(find(decision, WALL, rules.ABSOLUTE)['status'], rules.FAIL)
        self.assertEqual(find(decision, CPU, rules.ABSOLUTE)['status'], rules.FAIL)

    def test_a_platform_overrides_tolerances_by_layer(self):
        cfg = {**CONFIG, 'platforms': {
            **CONFIG['platforms'],
            MACOS: {**CONFIG['platforms'][MACOS], 'tolerances': {'memory_rss': .10},
                    'workloads': {'w': {'tolerances': {WALL: .20}}}}}}
        record = ok_record(head_factor={WALL: 1.15, RSS: 1.07})
        mac = decide(record, cfg=cfg, platform=MACOS)
        self.assertTrue(mac['passed'], mac['checks'])
        self.assertEqual(find(mac, RSS, rules.REGRESSION)['tolerance'], .10)
        self.assertEqual(find(mac, WALL, rules.REGRESSION)['tolerance'], .20)
        # The same measurements on Linux keep the config's 5%.
        linux = decide(ok_record(head_factor={WALL: 1.15, RSS: 1.07}), cfg=cfg, platform=LINUX)
        self.assertEqual({c['metric'] for c in linux['checks'] if c['status'] == rules.FAIL}, {WALL, RSS})

    def test_a_workload_tolerance_beats_the_platform_default_and_a_platform_workload_override_beats_both(self):
        cfg = {**CONFIG, 'workloads': {**CONFIG['workloads'], 'w': {**CONFIG['workloads']['w'],
               'tolerances': {'memory_rss': .08}}},
               'platforms': {LINUX: {'tolerances': {'memory_rss': .10}, 'memory_gated': [RSS],
                                     'workloads': {'small': {'tolerances': {'memory_rss': .30}}}}}}
        self.assertEqual(find(decide(ok_record(), cfg=cfg), RSS, rules.REGRESSION)['tolerance'], .08)
        small = decide(ok_record(), small=measurement(), cfg=cfg)
        small_rss = [c for c in small['checks'] if c['workload'] == 'small' and c['metric'] == RSS and c['kind'] == rules.REGRESSION]
        self.assertEqual(small_rss[0]['tolerance'], .30)

    def test_a_missing_summed_rss_fails_instead_of_passing_unmeasured(self):
        record = ok_record()
        for entry in record['rounds']:
            entry['runs']['head'][RSS] = None
        for platform in (LINUX, MACOS):
            with self.subTest(platform=platform):
                decision = decide(record, platform=platform)
                self.assertFalse(decision['passed'])
                self.assertTrue(any(c['kind'] == rules.HARNESS and RSS in c['note'] for c in decision['checks']))

    def test_the_summary_names_the_platform_and_its_memory_figures(self):
        decision = self.mac(ok_record())
        markdown = rules.render_markdown(decision, {'head_commit': 'b' * 40, 'base_commit': 'a' * 40,
                                                    'machine': {'cpu_model': 'Apple M1 (Virtual)', 'usable_cpus': 3}})
        self.assertIn('Performance gate (macos-arm64): PASS', markdown)
        self.assertIn('peak memory (summed RSS)', markdown)
        self.assertIn('peak memory (RSS, Oximut-sampled)', markdown)
        self.assertNotIn('(Pss)', markdown)
        linux = rules.render_markdown(decide(ok_record()), {})
        self.assertIn('Performance gate (linux-x64): PASS', linux)
        self.assertIn('| w | peak memory (summed RSS) |', linux)
        self.assertIn('peak memory (Pss)', linux)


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


class UnstableMutantTests(unittest.TestCase):
    """One candidate's rounds go through the real multi-project measurer with a faked tool run."""
    RANDOM = 'src/a.ts:' + 'a' * 64
    OTHER = 'src/b.ts:' + 'b' * 64
    LISTED = [{'identity': RANDOM, 'outcomes': ['killed', 'survived'], 'reason': 'random test'}]

    def decide_runs(self, runs, unstable=LISTED):
        """Decide over [(base outcomes, head outcomes)] per round, the first a warmup."""
        settings = {'kind': 'multi-project', 'project': 'p', 'workers': 4, 'rounds': len(runs) - 1,
                    'min_rounds': 1, 'timeout': 1, 'unstable_mutants': unstable}
        config = {**CONFIG, 'workloads': {'p': settings}}
        row = {'wall_seconds': 10., 'cpu_seconds': 20., 'peak_aggregate_rss_bytes': 120 * 2**20}
        queue = [runs[index][0 if label == 'base' else 1]
                 for index in range(len(runs)) for label in perf_gate.round_order(index, False)]
        report = {'resources': {'peakAggregateRssBytes': 100 * 2**20}}
        with tempfile.TemporaryDirectory() as directory, contextlib.ExitStack() as stack:
            for target, name, value in (
                    (perf_gate.multi_project, 'load_projects', lambda: []),
                    (perf_gate.multi_project, 'select_projects', lambda *_: [{}]),
                    (perf_gate.multi_project, 'fetch_checkout', lambda *_: None),
                    (perf_gate.multi_project, 'project_source', lambda *_: None),
                    (perf_gate.multi_project, 'resolve_mutate', lambda *_: []),
                    (perf_gate.multi_project, 'prepare_run', lambda *_: None),
                    (perf_gate.multi_project, 'tool_command', lambda *_: []),
                    (perf_gate.multi_project, 'save_memory_profile', lambda *_: None),
                    (perf_gate.multi_project, 'analyze', lambda *_: {'outcomes': queue.pop(0)}),
                    (perf_gate.measurement, 'run_command', lambda *_: dict(row)),
                    (perf_gate.measurement, 'read_json', lambda *_: report)):
                stack.enter_context(mock.patch.object(target, name, value))
            stack.enter_context(contextlib.redirect_stdout(io.StringIO()))
            args = SimpleNamespace(workers=4, warmups=1, rounds=len(runs) - 1, platform=LINUX, work_dir=None,
                                   base_binary='b', head_binary='h', base_adapter_dir=Path('b'), head_adapter_dir=Path('h'),
                                   base_node_bin=None, head_node_bin=None)
            record = perf_gate.measure_multi_project(args, 'p', settings, Path(directory))
        self.assertEqual(record['status'], 'ok', record['error'])
        decision = rules.decide(config, {'p': record}, [], expected=['p'], platform=LINUX)
        return decision, record

    def outcomes(self, random, other='killed'):
        return {self.RANDOM: random, self.OTHER: other}

    def test_a_listed_mutant_may_vary_among_its_outcomes_and_the_raw_ones_are_kept(self):
        killed, survived = self.outcomes('killed'), self.outcomes('survived')
        decision, record = self.decide_runs([(killed, survived), (survived, killed), (killed, killed)])
        self.assertTrue(decision['passed'], decision['checks'])
        self.assertEqual([entry['runs']['base']['unstable_outcomes'][self.RANDOM] for entry in record['rounds']],
                         ['killed', 'survived', 'killed'])

    def test_the_same_variation_fails_when_the_mutant_is_not_listed_and_is_named(self):
        killed, survived = self.outcomes('killed'), self.outcomes('survived')
        decision, _ = self.decide_runs([(killed, killed), (killed, killed), (killed, survived)], unstable=[])
        self.assertFalse(decision['passed'])
        self.assertIn(f'- `{self.RANDOM}`: killed -> survived (head, round 2)', rules.render_markdown(decision))

    def test_an_unlisted_outcome_of_a_listed_mutant_fails(self):
        killed, timeout = self.outcomes('killed'), self.outcomes('timeout')
        self.assertFalse(self.decide_runs([(killed, timeout)] * 3)[0]['passed'])
        self.assertFalse(self.decide_runs([(killed, killed), (killed, killed), (killed, timeout)])[0]['passed'])

    def test_a_listed_mutant_missing_from_one_side_fails(self):
        self.assertFalse(self.decide_runs([(self.outcomes('killed'), {self.OTHER: 'killed'})] * 3)[0]['passed'])

    def test_another_mutant_still_has_to_match(self):
        pair = (self.outcomes('killed'), self.outcomes('survived', other='survived'))
        decision, _ = self.decide_runs([pair] * 3)
        self.assertFalse(decision['passed'])
        self.assertIn('1 changed outcome', [c for c in decision['checks'] if c['kind'] == rules.OUTCOME][0]['note'])

    def test_malformed_lists_are_rejected(self):
        good = self.LISTED[0]
        bad = {'identity': [{**good, 'identity': 'src/a.ts'}], 'one outcome': [{**good, 'outcomes': ['killed']}],
               'timeout': [{**good, 'outcomes': ['killed', 'timeout']}], 'no reason': [{**good, 'reason': ''}],
               'twice': [good, good]}
        for name, entries in bad.items():
            with self.subTest(name), self.assertRaises(ValueError):
                perf_gate.check_unstable_mutants('p', {'kind': 'multi-project', 'unstable_mutants': entries})
        with self.assertRaises(ValueError):
            perf_gate.check_unstable_mutants('c', {'kind': 'colord', 'unstable_mutants': [good]})
        perf_gate.check_unstable_mutants('p', {'kind': 'multi-project', 'unstable_mutants': [good]})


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

    def test_each_candidate_runs_on_its_own_node(self):
        with tempfile.TemporaryDirectory() as directory:
            for label, version in (('base', 'v1.0.0'), ('head', 'v2.0.0')):
                node = Path(directory, label, 'node')
                node.parent.mkdir()
                node.write_text(f'#!/bin/sh\necho {version}\n')
                node.chmod(0o755)
            self.assertEqual(perf_gate.node_version(Path(directory, 'base')), 'v1.0.0')
            self.assertEqual(perf_gate.node_version(Path(directory, 'head')), 'v2.0.0')
        self.assertEqual(perf_gate.env_for('report')['PATH'], os.environ['PATH'])

    def test_stryker_runs_on_the_heads_node(self):
        args = SimpleNamespace(base_node_bin='base-bin', head_node_bin='head-bin')
        self.assertEqual([perf_gate.node_bin_for(args, label) for label in ('base', 'stryker', 'head')],
                         ['base-bin', 'head-bin', 'head-bin'])

    def test_the_summary_says_when_the_candidates_ran_on_different_nodes(self):
        decision = decide(ok_record())
        render = lambda base, head: rules.render_markdown(decision, {'node': {'base': base, 'head': head}})
        self.assertIn('Node differs: base on v1.0.0, head on v2.0.0.', render('v1.0.0', 'v2.0.0'))
        self.assertNotIn('Node differs', render('v2.0.0', 'v2.0.0'))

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
        self.assertEqual(set(config['tolerances']), {'wall_seconds', 'cpu_seconds', 'memory', 'memory_rss'})
        self.assertEqual(config['workloads']['colord-scale']['absolute'], {'wall_seconds': .5, 'cpu_seconds': .8})
        self.assertNotIn('memory_rss_bytes', config['workloads']['colord-scale']['absolute'])
        for settings in config['workloads'].values():
            self.assertGreaterEqual(settings['rounds'], settings['min_rounds'])
            self.assertLessEqual(settings['workers'], 4)

    def test_the_checked_in_platforms_gate_the_memory_figure_the_goal_is_judged_on(self):
        config = perf_gate.load_config()
        linux, macos = config['platforms']['linux-x64'], config['platforms']['macos-arm64']
        self.assertEqual(linux['memory_gated'], ['memory_pss_bytes', 'memory_rss_bytes'])
        self.assertEqual(macos['memory_gated'], ['memory_rss_bytes'])  # summed RSS: the goal metric
        for name in config['workloads']:
            self.assertEqual(rules.effective_settings(config, 'linux-x64', name)['workers'], config['workloads'][name]['workers'])
            # macos-15 has 3 CPUs: two workers leave one for the harness.
            self.assertEqual(rules.effective_settings(config, 'macos-arm64', name)['workers'], 2)
        self.assertEqual(sorted(perf_gate.select_workloads(config, 'pr')), ['colord-scale', 'tslog', 'ufo'])

    def test_the_host_selects_its_platform_and_an_unsupported_one_is_refused(self):
        self.assertEqual(perf_gate.detect_platform('Linux', 'x86_64'), 'linux-x64')
        self.assertEqual(perf_gate.detect_platform('Darwin', 'arm64'), 'macos-arm64')
        for system, machine in (('Linux', 'aarch64'), ('Darwin', 'x86_64'), ('Windows', 'AMD64')):
            with self.subTest(system=system, machine=machine), self.assertRaises(ValueError):
                perf_gate.detect_platform(system, machine)

    def test_a_config_naming_an_unknown_workload_or_ungateable_metric_is_rejected(self):
        for section in ({'workloads': {'nope': {}}}, {'memory_gated': ['memory_footprint_bytes']}):
            with self.subTest(section=section), tempfile.TemporaryDirectory() as directory:
                config = json.loads(perf_gate.CONFIG.read_text())
                config['platforms']['linux-x64'] = section
                path = Path(directory) / 'cfg.json'
                path.write_text(json.dumps(config))
                with self.assertRaises(ValueError):
                    perf_gate.load_config(path)

    def load_variant(self, mutate):
        """load_config of the checked-in config after mutate(config), as its ValueError message."""
        with tempfile.TemporaryDirectory() as directory:
            config = json.loads(perf_gate.CONFIG.read_text())
            mutate(config)
            path = Path(directory) / 'cfg.json'
            path.write_text(json.dumps(config))
            with self.assertRaises(ValueError) as caught:
                perf_gate.load_config(path)
            return str(caught.exception)

    def test_a_config_gating_a_time_metric_or_a_typo_is_rejected(self):
        for gated in (['cpu_seconds'], ['memory_footprint_bytes'], ['memory_pss']):
            with self.subTest(gated=gated):
                def mutate(config, gated=gated):
                    config['platforms']['linux-x64']['memory_gated'] = gated
                message = self.load_variant(mutate)
                self.assertIn(gated[0], message)
                self.assertIn('memory_pss_bytes', message)

    def test_a_config_whose_gated_metric_has_no_numeric_tolerance_is_rejected(self):
        def drop_the_pss_tolerance(config):
            # colord-scale overrides 'memory'; ufo and tslog rely on the top-level one.
            config['tolerances'].pop('memory')
        message = self.load_variant(drop_the_pss_tolerance)
        for part in ('linux-x64', 'ufo', "'memory'"):
            self.assertIn(part, message)

        def non_numeric_pss_tolerance(config):
            config['workloads']['colord-scale']['tolerances']['memory'] = 'x'
        message = self.load_variant(non_numeric_pss_tolerance)
        for part in ('linux-x64', 'colord-scale', "'memory'"):
            self.assertIn(part, message)

    def test_labels_parse_from_json_or_words(self):
        self.assertEqual(perf_gate.parse_labels('["a","perf-gate:accept-regression"]'), ['a', 'perf-gate:accept-regression'])
        self.assertEqual(perf_gate.parse_labels('a b'), ['a', 'b'])
        self.assertEqual(perf_gate.parse_labels(''), [])
        self.assertEqual(perf_gate.parse_labels('[]'), [])
        with self.assertRaises(ValueError):
            perf_gate.parse_labels('[1]')


class CommandTests(unittest.TestCase):
    def run_decide(self, record, labels='', platform=None, argv=()):
        config = {'tolerances': CONFIG['tolerances'], 'workloads': {'colord-scale': CONFIG['workloads']['w']},
                  'platforms': CONFIG['platforms']}
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / 'cfg.json').write_text(json.dumps(config))
            (root / 'plan.json').write_text(json.dumps({'workloads': ['colord-scale'], 'base_commit': 'a' * 40,
                                                        'head_commit': 'b' * 40, 'noise': False, 'platform': platform,
                                                        'machine': {'cpu_model': 'Test CPU', 'usable_cpus': 4}}))
            (root / 'workload-colord-scale.json').write_text(json.dumps(record))
            summary = root / 'step-summary.md'
            with contextlib.redirect_stdout(io.StringIO()) as out:
                code = perf_gate.main(['decide', '--config', str(root / 'cfg.json'), '--measurements', str(root),
                                       '--labels', labels, '--summary', str(summary), *argv])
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

    def test_the_platform_recorded_by_measure_selects_the_memory_gate(self):
        record = ok_record(head_factor={PSS: 1.5})  # only the Oximut-sampled figure moves
        code, _, summary, decision = self.run_decide(record, platform='macos-arm64')
        self.assertEqual((code, decision['platform']), (0, 'macos-arm64'))
        self.assertIn('Performance gate (macos-arm64): PASS', summary)
        code, _, summary, decision = self.run_decide(record, platform='linux-x64')
        self.assertEqual((code, decision['platform']), (1, 'linux-x64'))
        self.assertIn('Performance gate (linux-x64): FAIL', summary)
        rss = ok_record(head_factor={RSS: 1.5})
        self.assertEqual(self.run_decide(rss, platform='macos-arm64')[0], 1)

    def test_the_platform_option_overrides_the_plan(self):
        record = ok_record(head_factor={PSS: 1.5})
        code, _, _, decision = self.run_decide(record, platform='linux-x64', argv=['--platform', 'macos-arm64'])
        self.assertEqual((code, decision['platform']), (0, 'macos-arm64'))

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

    def test_an_unknown_platform_is_reported_and_exits_non_zero(self):
        with self.assertRaises(SystemExit) as caught:
            self.run_decide(ok_record(), platform='windows-x64')
        self.assertNotEqual(caught.exception.code, 0)
        self.assertIn('windows-x64', str(caught.exception.code))


if __name__ == '__main__':
    unittest.main()
