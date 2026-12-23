"""Performance claims require complete, equivalent, repeated evidence."""
from pathlib import Path
import contextlib
import io
import json
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import targets


def evidence(wall=.45, memory=.4, cpu=.6, repetitions=5):
    rows = []
    for fixture in targets.FIXTURES:
        for index in range(repetitions + 1):
            for scenario in ('ordinary', 'clean-selection', 'clean-stryker', 'clean-fresh'):
                is_oximut = scenario == 'clean-selection'
                rows.append(dict(fixture=fixture, round_index=index, scenario=scenario,
                    success=True, warmup=index == 0, memory_method='sum-live-smaps_rollup-rss',
                    memory_errors=[], matched_test_identity_sha256='identical-tests',
                    matched_manifest_sha256='identical-manifest',
                    mutations={'edit': {'outcome': 'killed'}}, wall_seconds=wall if is_oximut else 1.,
                    peak_aggregate_rss_bytes=memory * 1000 if is_oximut else 1000,
                    cpu_seconds=cpu if is_oximut else 1.))
                if scenario == 'clean-fresh':
                    # Fresh execution has baseline counts, not coverage attribution.
                    rows[-1].pop('matched_test_identity_sha256')
    return rows


class TargetTests(unittest.TestCase):
    def test_global_gate_invalidates_otherwise_passing_targets_in_written_result(self):
        for passed in (False, True):
            with self.subTest(passed=passed), tempfile.TemporaryDirectory() as directory:
                campaign = Path(directory)
                rows = evidence()
                # An additional failed run is rejected by M6's global gate,
                # independently of the locally eligible primary pairs.
                if not passed:
                    rows.append(dict(rows[0], fixture='other', success=False))
                (campaign / 'measurements.jsonl').write_text(
                    '\n'.join(json.dumps(row) for row in rows))
                gate = {'passed': passed, 'errors': [] if passed else ['additional run failed']}
                (campaign / 'summary.json').write_text(json.dumps({'correctness_gate': gate}))
                with contextlib.redirect_stdout(io.StringIO()):
                    status = targets.main([str(campaign), '--require-targets'])
                result = json.loads((campaign / 'performance-targets.json').read_text())
                self.assertEqual(status, 0 if passed else 1)
                self.assertEqual(result['correctness_gate'], gate)
                self.assertEqual(result['targets_met'], passed)
                for fixture in result['fixtures']:
                    self.assertEqual(fixture['status'], 'target met' if passed else 'invalid workload')
                    for name, metric in fixture['metrics'].items():
                        self.assertAlmostEqual(metric['median'],
                                               {'wall_seconds': .45, 'peak_aggregate_rss_bytes': .4,
                                                'cpu_seconds': .6}[name])
                        if not passed:
                            self.assertEqual(metric['status'], 'invalid workload')
                        if name in targets.THRESHOLDS:
                            self.assertEqual(metric['median_target_met'], passed)

    def test_impossible_nonfinite_and_nonnumeric_measurements_cannot_certify(self):
        for value in (0, -1, float('inf'), float('nan'), None, '1', True):
            for metric in ('wall_seconds', 'peak_aggregate_rss_bytes'):
                for index in (5, 6):
                    rows = evidence()
                    rows[index][metric] = value
                    with self.subTest(value=value, metric=metric, index=index):
                        self.assertFalse(targets.evaluate(rows)['targets_met'])

    def test_a_cpu_reading_of_zero_cannot_certify(self):
        for item in targets.evaluate(evidence(cpu=0))['fixtures']:
            self.assertEqual(item['status'], 'invalid workload')
            self.assertTrue(any('unavailable cpu_seconds' in error for error in item['errors']))

    def test_fresh_reference_is_required_and_must_agree_in_every_round(self):
        self.assertFalse(targets.evaluate([r for r in evidence()
                                          if r['scenario'] != 'clean-fresh'])['targets_met'])
        for index in (3, 7):  # warmup and measured references
            for field, value in (
                ('success', False), ('warmup', None),
                ('mutations', {'other-edit': {'outcome': 'killed'}}),
                ('mutations', {'edit': {'outcome': 'survived'}}),
                ('matched_manifest_sha256', 'different'),
            ):
                rows = evidence()
                rows[index][field] = value
                with self.subTest(index=index, field=field, value=value):
                    result = targets.evaluate(rows)
                    self.assertFalse(result['targets_met'])
                    self.assertIn('fresh correctness reference', ' '.join(result['fixtures'][0]['errors']))

    def test_both_targets_at_every_scale_and_cpu_are_reported(self):
        rows = evidence()
        self.assertTrue(all('matched_test_identity_sha256' not in row
                            for row in rows if row['scenario'] == 'clean-fresh'))
        result = targets.evaluate(rows)
        self.assertTrue(result['targets_met'])
        self.assertAlmostEqual(result['fixtures'][0]['metrics']['cpu_seconds']['median_cpu_reduction_percent'], 40)
        result = targets.evaluate(evidence(memory=.9))
        self.assertFalse(result['targets_met'])
        self.assertEqual(result['fixtures'][0]['status'], 'target missed')
        self.assertEqual(result['fixtures'][0]['metrics']['wall_seconds']['status'], 'target met')

    def test_thresholds_are_the_project_goal_and_cpu_is_a_target(self):
        self.assertEqual(targets.THRESHOLDS,
                         {'wall_seconds': .50, 'cpu_seconds': .80, 'peak_aggregate_rss_bytes': .80})
        for metric, missed in (('wall_seconds', dict(wall=.6)), ('cpu_seconds', dict(cpu=.9)),
                               ('peak_aggregate_rss_bytes', dict(memory=.9))):
            with self.subTest(metric=metric):
                result = targets.evaluate(evidence(**missed))
                self.assertFalse(result['targets_met'])
                self.assertEqual(result['fixtures'][0]['metrics'][metric]['status'], 'target missed')
        # Missing the goal is published evidence, never a failing exit status.
        with tempfile.TemporaryDirectory() as directory:
            campaign = Path(directory)
            (campaign / 'measurements.jsonl').write_text(
                '\n'.join(json.dumps(row) for row in evidence(wall=.9)))
            (campaign / 'summary.json').write_text(json.dumps({'correctness_gate': {'passed': True}}))
            with contextlib.redirect_stdout(io.StringIO()):
                self.assertEqual(targets.main([str(campaign)]), 0)
                self.assertEqual(targets.main([str(campaign), '--require-targets']), 1)

    def test_smoke_missing_baseline_or_inaccurate_memory_cannot_certify(self):
        self.assertFalse(targets.evaluate(evidence(repetitions=1))['targets_met'])
        for field, value in [('memory_method', 'stat-rss'), ('memory_errors', ['restricted']),
                             ('matched_test_identity_sha256', 'different')]:
            rows = evidence()
            rows[1][field] = value
            self.assertEqual(targets.evaluate(rows)['fixtures'][0]['status'], 'invalid workload')
        rows = [r for r in evidence() if r['scenario'] != 'ordinary']
        self.assertFalse(targets.evaluate(rows)['targets_met'])

    def test_equal_counts_with_different_mutations_or_outcomes_are_invalid(self):
        for mutations in ({'another-edit': {'outcome': 'killed'}}, {'edit': {'outcome': 'survived'}}):
            rows = evidence()
            rows[1]['mutations'] = mutations
            self.assertEqual(targets.evaluate(rows)['fixtures'][0]['status'], 'invalid workload')

    def test_duplicate_rows_missing_scale_or_pair_are_invalid(self):
        rows = evidence()
        rows.append(rows[1])
        self.assertFalse(targets.evaluate(rows)['targets_met'])
        self.assertFalse(targets.evaluate([r for r in evidence() if r['fixture'] == 'matched-small'])['targets_met'])
        rows = evidence()
        del rows[1]
        self.assertFalse(targets.evaluate(rows)['targets_met'])

    def test_interval_is_deterministic_and_uncertainty_is_not_a_win(self):
        pairs = [(x, 1.) for x in (.3, .45, .5, .6, .9)]
        self.assertEqual(targets.paired_interval(pairs), targets.paired_interval(pairs))
        rows = evidence()
        for r in rows:
            if r['scenario'] == 'clean-selection' and not r['warmup']:
                r['wall_seconds'] = pairs[r['round_index'] - 1][0]
        self.assertEqual(targets.evaluate(rows)['fixtures'][0]['metrics']['wall_seconds']['status'], 'inconclusive')
        self.assertFalse(targets.evaluate(rows)['targets_met'])


if __name__ == '__main__':
    unittest.main()
