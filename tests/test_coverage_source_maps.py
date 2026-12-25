"""A passing test that checks stack positions keeps passing when the coverage run is too large.

The probes' source maps can be too large for the coverage run's request. They then travel in
a file, and the reference adapter must serve the modules with them: without maps, positions
in mutated files are wrong, the healthy test fails, and every mutant is blocked.

Build first: `cargo build -p oximut-cli --locked`.
"""
import json
import os
import pathlib
import signal
import subprocess
import tempfile
import time
import unittest

from test_m1 import BINARY, REPO

# The interface is stripped, so without a map the position is wrong.
CHECK = """interface Limits {
  low: number;
  high: number;
}

export function check(value: number, limits: Limits): number {
  if (value > limits.high) {
    throw new RangeError(`out of range: ${value}`);
  }
  return value;
}
"""
TWICE = """export function twice(value: number): number {
  return value * 2;
}
"""
CHECK_TEST = """import { expect, it } from 'vitest';
import { check } from './check';
it('reports where a value was refused', () => {
  let stack = '';
  try {
    check(7, { low: 1, high: 5 });
  } catch (error) {
    stack = (error as Error).stack ?? '';
  }
  expect(stack).toMatch(/check\\.ts:%s/);
});
it('accepts the limit', () => expect(check(5, { low: 1, high: 5 })).toBe(5));
"""
TWICE_TEST = """import { expect, it } from 'vitest';
import { twice } from './twice';
it('doubles', () => expect(twice(4)).toBe(8));
"""
SLOW_TEST = """import { it } from 'vitest';
import './twice';
it('waits', () => new Promise((done) => setTimeout(done, 60000)), 90000);
"""
# Between the transforms' size without and with their maps. Both sizes grow with the length of
# the project's path: 1,840 and 3,824 bytes directly in /tmp, 2,368 and 4,616 with 130 more
# characters. Fresh execution serves smaller, unswitched transforms: 901 and 2,732 in /tmp.
# Only a seventh of the budget is left for the rest of the request, paths included.
BUDGET = 3000
FRESH_BUDGET = 2200
OVER = 'request budget; the coverage run carries'


class CoverageSourceMaps(unittest.TestCase):
    def invoke(self, budget, *extra, position='8:11'):
        with tempfile.TemporaryDirectory(prefix='oximut-coverage-maps-') as temporary:
            root = pathlib.Path(temporary).resolve()
            (root / 'node_modules').symlink_to(REPO / 'node_modules')
            (root / 'check.ts').write_text(CHECK)
            (root / 'twice.ts').write_text(TWICE)
            (root / 'check.test.ts').write_text(CHECK_TEST % position)
            (root / 'twice.test.ts').write_text(TWICE_TEST)
            (root / 'vitest.config.mjs').write_text(
                "export default { test: { include: ['*.test.ts'], testTimeout: 10000 } };")
            report = root / 'report.json'
            env = {**os.environ}
            env.pop('OXIMUT_DEBUG_REQUEST_BUDGET', None)
            if budget:
                env['OXIMUT_DEBUG_REQUEST_BUDGET'] = str(budget)
            result = subprocess.run([
                str(BINARY), '--root', str(root), '--source', 'check.ts', '--source', 'twice.ts',
                '--config', 'vitest.config.mjs', '--no-cache', '--test-selection',
                '--mutators', 'arithmetic,comparison-boundary',
                '--report', str(report), '--workers', '1', *extra,
            ], cwd=REPO, env=env, capture_output=True, text=True, timeout=180)
            self.assertTrue(report.is_file(), result.stderr)
            return json.loads(report.read_text())

    def outcomes(self, report):
        return [(pathlib.Path(m['file']).name, m['outcome'], m['selection']['mode'],
                 m['selection']['selectedTests']) for m in report['mutants']]

    def test_stack_positions_hold_and_selection_stays_on_over_the_budget(self):
        for budget, mode in ((BUDGET, ()), (FRESH_BUDGET, ('--execution', 'fresh', '--no-zygote'))):
            with self.subTest(mode=mode):
                over = self.invoke(budget, *mode)
                self.assertIn(OVER, ' '.join(over['diagnostics']))
                self.assertEqual(over['baseline']['outcome'], 'passed', over['baseline']['errors'])
                self.assertTrue(over['baseline']['coverage']['complete'])
                self.assertTrue(over['summary']['complete'], over['diagnostics'])
                outcomes = self.outcomes(over)
                self.assertEqual({o[1] for o in outcomes}, {'killed'})
                # Selection is narrowed to the covering file, as within the budget.
                self.assertEqual({o[2] for o in outcomes}, {'files'})
                within = self.invoke(None, *mode)
                self.assertNotIn(OVER, ' '.join(within['diagnostics']))
                self.assertEqual(outcomes, self.outcomes(within))

    def test_a_real_failure_over_the_budget_still_blocks_mutants(self):
        report = self.invoke(BUDGET, position='1:1')
        self.assertIn(OVER, ' '.join(report['diagnostics']))
        self.assertEqual(report['baseline']['outcome'], 'failed')
        self.assertEqual({m['outcome'] for m in report['mutants']}, {'skipped'})
        self.assertNotIn('--no-test-selection', ' '.join(report['diagnostics']))

    def test_an_interrupted_coverage_run_removes_its_source_maps(self):
        # A nested run, one that a test of another run started, stays in that run's slot.
        for nested in (False, True):
            with self.subTest(nested=nested):
                self.interrupt(nested)

    def interrupt(self, nested):
        with tempfile.TemporaryDirectory(prefix='oximut-coverage-maps-') as temporary:
            root = pathlib.Path(temporary).resolve() / 'project'
            files = pathlib.Path(temporary).resolve() / 'tmp'
            root.mkdir()
            files.mkdir()
            outer = pathlib.Path(temporary).resolve() / 'outer'
            outer.mkdir()
            env = {**os.environ, 'TMPDIR': str(files), 'OXIMUT_DEBUG_REQUEST_BUDGET': str(BUDGET)}
            if nested:
                env['OXIMUT_TEMP_DIR'] = str(outer)
                files = outer
            (root / 'node_modules').symlink_to(REPO / 'node_modules')
            (root / 'check.ts').write_text(CHECK)
            (root / 'twice.ts').write_text(TWICE)
            (root / 'slow.test.ts').write_text(SLOW_TEST)
            (root / 'vitest.config.mjs').write_text(
                "export default { test: { include: ['*.test.ts'] } };")
            process = subprocess.Popen([
                str(BINARY), '--root', str(root), '--source', 'check.ts', '--source', 'twice.ts',
                '--config', 'vitest.config.mjs', '--no-cache', '--test-selection',
                '--mutators', 'arithmetic,comparison-boundary', '--report', str(root / 'report.json'),
                '--workers', '1',
            ], cwd=REPO, env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
            try:
                deadline = time.monotonic() + 60
                while not (maps := list(files.glob('oximut-coverage-*/source-maps.json'))):
                    self.assertIsNone(process.poll())
                    self.assertLess(time.monotonic(), deadline)
                    time.sleep(0.02)
                process.send_signal(signal.SIGINT)
                self.assertEqual(process.wait(60), 2)
            finally:
                process.kill()
                process.wait()
            self.assertTrue(maps)
            self.assertEqual(list(files.glob('oximut-coverage-*')), [])


if __name__ == '__main__':
    unittest.main()
