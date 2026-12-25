"""An interrupted run leaves no temporary files, with the real Vitest adapter.

Build `cargo build -p oximut-cli --locked` first.
"""
import os
from pathlib import Path
import signal
import subprocess
import tempfile
import time
import unittest

REPO = Path(__file__).resolve().parents[1]
BIN = REPO / 'target/debug/oximut'
# Hangs in the phase named by HANG_IN, after saying that it got there.
TEST = """\
import { writeFileSync } from 'node:fs';
import { expect, test } from 'vitest';
import { on } from './subject';
test('subject', async () => {
  const phase = !on() ? 'mutant' : process.env.OXIMUT_M3_COVERAGE ? 'coverage' : '';
  if (phase && phase === process.env.HANG_IN) {
    writeFileSync(process.env.HUNG as string, '');
    await new Promise(() => {});
  }
  expect(on()).toBe(true);
}, 60_000);
"""


class Interrupt(unittest.TestCase):
    def interrupt(self, phase, *extra, nested=False):
        """Interrupts a run whose test hangs in `phase`; returns the temporary files it had
        at that moment and those it left behind. A `nested` run is one that a test of an
        outer run started; only what it creates outside the outer slot is returned."""
        (REPO / '.oximut').mkdir(exist_ok=True)
        with tempfile.TemporaryDirectory(prefix='interrupt-', dir=REPO / '.oximut') as directory:
            root = Path(directory) / 'project'
            temporary = Path(directory) / 'tmp'
            hung = Path(directory) / 'hung'
            root.mkdir()
            temporary.mkdir()
            (root / 'subject.ts').write_text('export const on = () => true;\n')
            (root / 'subject.test.ts').write_text(TEST)
            (root / 'vitest.config.ts').write_text('export default {};\n')
            environment = {**os.environ, 'TMPDIR': str(temporary), 'HANG_IN': phase, 'HUNG': str(hung)}
            if nested:
                outer = Path(directory) / 'outer-slot'
                outer.mkdir()
                environment['OXIMUT_TEMP_DIR'] = str(outer)
            process = subprocess.Popen(
                [str(BIN), '--root', str(root), '--source', 'subject.ts', '--no-cache',
                 '--workers', '2', '--timeout-ms', '60000', '--report', '-', *extra],
                env=environment,
                stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
            try:
                deadline = time.monotonic() + 60
                while not hung.exists():
                    self.assertIsNone(process.poll(), 'the run ended before its test hung')
                    self.assertLess(time.monotonic(), deadline, 'the test did not start')
                    time.sleep(0.02)
                during = [str(path.relative_to(temporary)) for path in temporary.rglob('*')]
                process.send_signal(signal.SIGINT)
                stdout, stderr = process.communicate(timeout=30)
            finally:
                if process.poll() is None:
                    process.kill()
                    process.communicate()
            self.assertEqual(process.returncode, 2, stdout + stderr)
            return during, [path.name for path in temporary.iterdir()]

    def test_during_the_coverage_run(self):
        during, left = self.interrupt('coverage')
        # The run did have the files that must be gone afterwards.
        self.assertTrue(any('oximut-m3-' in path for path in during), during)
        self.assertTrue(any(path.endswith('/ssr') for path in during), during)
        self.assertEqual(left, [])

    def test_during_a_mutant(self):
        for extra in ([], ['--no-shared-controller'], ['--execution', 'fresh']):
            with self.subTest(extra=extra):
                during, left = self.interrupt('mutant', *extra)
                self.assertTrue(any(path.endswith('/ssr') for path in during), during)
                self.assertEqual(left, [])

    def test_a_nested_run_stays_in_the_outer_slot(self):
        # An outer run that is interrupted kills it, then removes only its own slot.
        during, left = self.interrupt('mutant', nested=True)
        self.assertFalse([path for path in during if path.endswith('/ssr')], during)
        self.assertEqual(left, [])


if __name__ == '__main__':
    unittest.main()
