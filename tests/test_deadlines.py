"""Deadlines follow the time a mutant's tests take, and a fixed one that is too short says so.

The `deadlines` fixture's one test sleeps 8 s. With an explicit 6 s deadline, long
enough to start a cold controller, no mutant that runs it gets a verdict: the unchanged
code would run out of time too. With the derived deadline (the baseline time of the
selected file times 1.5, plus a constant) the same mutants are killed. This is what a fixed 30 s deadline got wrong for suites of a minute
and mutants that load the whole suite. Build `cargo build -p oximut-cli --locked` first.
"""
import json
import math
import pathlib
import subprocess
import tempfile
import unittest

REPO = pathlib.Path(__file__).resolve().parents[1]
BINARY = REPO / 'target/debug/oximut'
ROOT = REPO / 'fixtures/deadlines'


class ScaledDeadlines(unittest.TestCase):
    def run_cli(self, *flags, config='vitest.config.ts', sources=('src/subject.ts',),
                mutators='arithmetic,boolean-literal,comparison-boundary'):
        with tempfile.TemporaryDirectory(prefix='oximut-deadlines-') as directory:
            report = pathlib.Path(directory) / 'report.json'
            result = subprocess.run(
                [str(BINARY), '--root', str(ROOT), '--config', str(ROOT / config),
                 *(part for source in sources for part in ('--source', source)),
                 '--no-cache', '--workers', '1',
                 '--report', str(report), '--mutators', mutators, *flags],
                cwd=REPO, text=True, capture_output=True, timeout=240)
            self.assertTrue(report.exists(), result.stdout + result.stderr)
            return json.loads(report.read_text()), result

    def test_running_out_of_a_limit_shorter_than_the_tests_is_not_a_detection(self):
        report, result = self.run_cli('--timeout-ms', '6000', '--baseline-timeout-ms', '120000')
        self.assertEqual(report['baseline']['outcome'], 'passed', result.stdout + result.stderr)
        self.assertGreaterEqual(len(report['mutants']), 2)
        self.assertEqual({m['outcome'] for m in report['mutants']}, {'infrastructure-error'}, report['mutants'])
        self.assertEqual({m['deadlineMs'] for m in report['mutants']}, {6000})
        needed = math.ceil(report['baseline']['fileTimings'][0]['durationMs'])
        self.assertGreaterEqual(needed, 8000 - 10)
        for mutant in report['mutants']:
            self.assertRegex(mutant['errors'][0], rf'^--timeout-ms 6000 is too short: .* about {needed} ms,')
        self.assertFalse(report['summary']['complete'])
        self.assertEqual(report['summary']['detected'], 0)
        self.assertIsNone(report['summary']['score'])
        self.assertEqual(result.returncode, 2)

    def test_a_fixed_limit_keeps_the_verdicts_reached_under_it(self):
        # Both under 6 s: a kill by the first test of a file that takes 8 s, and an endless
        # loop whose tests take milliseconds.
        report, result = self.run_cli(
            '--timeout-ms', '6000', '--baseline-timeout-ms', '120000', config='short-limit.config.ts',
            sources=('src/quick.ts', 'src/loop.ts'), mutators='arithmetic,comparison-boundary')
        self.assertEqual(report['baseline']['outcome'], 'passed', result.stdout + result.stderr)
        timings = {pathlib.Path(t['file']).name: t['durationMs']
                   for t in report['baseline']['fileTimings']}
        self.assertGreater(timings['quick.test.ts'], 6000)
        self.assertLess(timings['loop.test.ts'], 6000)
        outcomes = {(pathlib.Path(m['file']).name, m['outcome']) for m in report['mutants']}
        self.assertEqual(outcomes, {('quick.ts', 'killed'), ('loop.ts', 'timeout')}, report['mutants'])
        self.assertTrue(report['summary']['complete'])
        self.assertEqual(report['summary']['score'], 100.0)
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)

    def test_the_derived_deadline_follows_the_time_the_mutants_tests_take(self):
        # A small constant keeps the check quick; 1.5 times the file's 8 s is the rest.
        report, result = self.run_cli('--timeout-constant-ms', '8000')
        self.assertEqual(report['baseline']['outcome'], 'passed', result.stdout + result.stderr)
        self.assertGreaterEqual(len(report['mutants']), 2)
        self.assertEqual({m['outcome'] for m in report['mutants']}, {'killed'}, report['mutants'])
        timings = {pathlib.Path(t['file']).name: t['durationMs']
                   for t in report['baseline']['fileTimings']}
        self.assertGreaterEqual(timings['slow.test.ts'], 8000 - 10)
        for mutant in report['mutants']:
            self.assertEqual(mutant['selection']['files'], [str(ROOT / 'test/slow.test.ts')])
            # Time measured in the baseline, scaled, plus the constant; far above 6 s.
            self.assertEqual(mutant['deadlineMs'], math.ceil(timings['slow.test.ts'] * 1.5) + 8000)
            self.assertGreater(mutant['deadlineMs'], 8000 + 1.5 * (8000 - 10) - 1)
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertTrue(report['summary']['complete'])


if __name__ == '__main__':
    unittest.main()
