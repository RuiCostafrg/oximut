"""A mutant that loops forever is stopped at its hit limit, as StrykerJS stops it.

The `hit-limit` fixture's loop never ends once its increment is flipped. As a lane of the
shared controller it is stopped as a `timeout` for its hits, long before its deadline.
A mutant that fires once and leaves an unmutated loop without an end is stopped for the
evaluations of its module's switches.
Build `cargo build -p oximut-cli --locked` first.
"""
import json
import pathlib
import subprocess
import tempfile
import unittest

REPO = pathlib.Path(__file__).resolve().parents[1]
BINARY = REPO / 'target/debug/oximut'
ROOT = REPO / 'fixtures/hit-limit'


class HitLimit(unittest.TestCase):
    def test_a_looping_mutant_times_out_for_its_hits(self):
        with tempfile.TemporaryDirectory(prefix='oximut-hit-limit-') as directory:
            report = pathlib.Path(directory) / 'report.json'
            result = subprocess.run(
                [str(BINARY), '--root', str(ROOT), '--config', str(ROOT / 'vitest.config.ts'),
                 '--source', 'src/subject.ts', '--no-cache', '--workers', '2',
                 '--mutators', 'update-operator', '--report', str(report)],
                cwd=REPO, text=True, capture_output=True, timeout=240)
            self.assertTrue(report.exists(), result.stdout + result.stderr)
            data = json.loads(report.read_text())
        loops = [m for m in data['mutants'] if m['original'] == '++' and m['location']['start']['line'] == 3
                 and m['location']['start']['column'] < 45]
        self.assertEqual([m['outcome'] for m in loops], ['timeout'], data['mutants'])
        self.assertEqual(loops[0]['errors'], ['Hit limit reached'], result.stderr)
        once = [m for m in data['mutants'] if m['location']['start']['line'] == 11]
        self.assertEqual([(m['outcome'], m['errors']) for m in once],
                         [('timeout', ['Hit limit reached'])], result.stderr)
        # The counts are internal: they never reach the report.
        self.assertNotIn('hitCounts', data['baseline']['coverage'])
        self.assertNotIn('moduleEvaluations', data['baseline']['coverage'])


if __name__ == '__main__':
    unittest.main()
