"""Instrumented baselines validate the exact modules every mutant job serves."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest

REPO = Path(__file__).resolve().parents[1]
ROOT = REPO / 'fixtures/matched-scale'
SOURCES = [ROOT / 'src/arithmetic-0.ts', ROOT / 'src/arithmetic-1.ts']
FILES = sorted(map(str, SOURCES))
ADAPTER = r"""
import { appendFileSync, existsSync, readFileSync, renameSync, statSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
const session = process.argv[2];
const modes = process.env.OXIMUT_FAKE_MODE.split(' ');
const mode = modes[0];
let sequence = 0;
for (;;) {
  if (existsSync(join(session, 'stop'))) process.exit(0);
  const input = join(session, `request-${sequence}.json`);
  if (!existsSync(input)) { await new Promise(r => setTimeout(r, 5)); continue; }
  const request = JSON.parse(readFileSync(input, 'utf8'));
  const maps = request.coverageMaps && modes.includes('read-maps')
    ? JSON.parse(readFileSync(join(request.coverageDir, request.coverageMaps), 'utf8')) : undefined;
  if (maps) {
    request.loggedMaps = maps;
    request.loggedModes = [request.coverageDir, join(request.coverageDir, request.coverageMaps)]
      .map((path) => statSync(path).mode & 0o777);
  }
  appendFileSync(process.env.OXIMUT_FAKE_LOG, JSON.stringify(request) + '\n');
  const instrumented = request.jobId.startsWith('instrumented-baseline');
  const failed = (instrumented && (mode === 'fail' || mode === 'both')) || (!instrumented && request.kind === 'baseline' && (mode === 'original' || mode === 'both'));
  const passed = (instrumented && mode === 'count') || (mode === 'drift' && sequence === 1) ? 2 : failed ? 0 : 1;
  const acknowledged = request.resident && mode !== 'no-ack';
  const response = { protocol: request.protocol, runId: request.runId, jobId: request.jobId,
    generation: request.generation, ...(acknowledged ? { resident: request.resident.length } : {}),
    ...(maps ? { coverageMaps: maps.length } : {}),
    ...(mode === 'wrong-maps-ack' && request.collectCoverage ? { coverageMaps: 1 } : {}),
    outcome: failed ? 'failed' : 'passed',
    tests: { passed, failed: failed ? 1 : 0, skipped: 0 }, errors: [] };
  const output = join(session, `response-${sequence++}.json`);
  writeFileSync(output + '.tmp', JSON.stringify(response));
  renameSync(output + '.tmp', output);
}
"""


def encoded(value):
    """Byte length of serde_json's compact encoding of the logged request part."""
    return len(json.dumps(value, separators=(',', ':'), ensure_ascii=False).encode())


class InstrumentedBaseline(unittest.TestCase):
    def run_cli(self, mode='', selection=False, budget=None, extra=(), sources=SOURCES, root=ROOT):
        with tempfile.TemporaryDirectory(prefix='oximut-instrumented-') as directory:
            adapter = Path(directory) / 'adapter.mjs'
            adapter.write_text(ADAPTER)
            log = Path(directory) / 'requests.jsonl'
            command = [
                str(REPO / 'target/debug/oximut'), '--root', str(root),
                '--execution', 'persistent', '--adapter', str(adapter), '--report', '-',
                '--timeout-ms', '5000', '--no-cache', '--workers', '1', *extra,
            ]
            for source in sources:
                command += ['--source', str(source)]
            command.append('--test-selection' if selection else '--no-test-selection')
            env = {**os.environ, 'OXIMUT_FAKE_MODE': mode, 'OXIMUT_FAKE_LOG': str(log)}
            env.pop('OXIMUT_DEBUG_REQUEST_BUDGET', None)
            if budget is not None:
                env['OXIMUT_DEBUG_REQUEST_BUDGET'] = str(budget)
            result = subprocess.run(command, env=env, text=True, capture_output=True, timeout=120)
            self.assertIn(result.returncode, (0, 1, 2), result.stderr)
            requests = [json.loads(line) for line in log.read_text().splitlines()]
            report = json.loads(result.stdout)
            self.assertNotIn('resident', report['baseline'])
            return report, requests

    def modules(self, selection):
        """The resident modules the CLI plans, from an unconstrained run."""
        _, requests = self.run_cli(selection=selection)
        first = next(r for r in requests if r['kind'] == 'mutant')
        return {module['file']: module for module in first['resident']}

    def assert_mutants_serve(self, requests, modules, grouped):
        mutants = [r for r in requests if r['kind'] == 'mutant']
        self.assertGreater(len(mutants), 2)
        self.assertEqual({r['mutation']['file'] for r in mutants}, set(FILES))
        for request in mutants:
            self.assertNotIn('collectCoverage', request)
            mutation = request['mutation']
            # Code and source map: attribution depends on both.
            for field in ('code', 'map'):
                self.assertEqual(mutation[field], modules[mutation['file']][field])
            if grouped:
                # Every module of the validated group, never a partial set.
                self.assertEqual({m['file'] for m in request['resident']}, set(FILES))
                for module in request['resident']:
                    for field in ('code', 'map'):
                        self.assertEqual(module[field], modules[module['file']][field])
            else:
                # A lone module is served through `mutation` alone.
                self.assertNotIn('resident', request)

    def assert_records(self, report, groups, coverage):
        resources = report['resources']
        self.assertIn('instrumentedBaseline', resources['phaseWallMs'])
        self.assertNotIn('disabledSwitchValidation', resources['phaseWallMs'])
        self.assertNotIn('coverageBaseline', resources['phaseWallMs'])
        runs = resources['disabledValidationRuns']
        self.assertEqual([sorted(run['files']) for run in runs], groups)
        for run in runs:
            self.assertEqual((run['run'], run['coverage']), ('instrumentedBaseline', coverage))
            self.assertGreaterEqual(run['wallMs'], 0)

    def test_one_validation_run_serves_every_switched_module_to_every_mutant(self):
        report, requests = self.run_cli()
        self.assertEqual(report['baseline']['outcome'], 'passed')
        self.assertIn('baseline=instrumented-first', ' '.join(report['diagnostics']))
        self.assertEqual(requests[0]['jobId'], 'instrumented-baseline')
        instrumented = requests[0]
        self.assertEqual(sum(r['jobId'] == 'baseline' for r in requests), 0)
        self.assertNotIn('collectCoverage', instrumented)
        self.assertIsNone(instrumented['mutation'])
        resident = {module['file']: module for module in instrumented['resident']}
        self.assertEqual(sorted(resident), FILES)
        for module in resident.values():
            self.assertIn('process.env.OXIMUT_ACTIVE_MUTANT', module['code'])
            self.assertNotIn('__oximut_m3_hit__', module['code'])
        self.assertEqual(sum(r['jobId'].startswith('instrumented') for r in requests), 1)
        self.assertFalse(any(r['jobId'].startswith('__oximut_disabled__') for r in requests))
        self.assert_mutants_serve(requests, resident, grouped=True)
        self.assert_records(report, [FILES], coverage=False)

    def test_selection_collects_coverage_from_the_validated_modules_without_duplicates(self):
        report, requests = self.run_cli(selection=True)
        self.assertEqual(report['baseline']['outcome'], 'passed')
        self.assertEqual(requests[0]['jobId'], 'instrumented-baseline')
        instrumented = requests[0]
        coverage = {module['file']: module for module in instrumented['collectCoverage']}
        self.assertEqual(sorted(coverage), FILES)
        for module in coverage.values():
            self.assertIn('process.env.OXIMUT_ACTIVE_MUTANT', module['code'])
            self.assertIn('__oximut_m3_hit__', module['code'])
        # Identical resident modules are served through the coverage transforms.
        self.assertNotIn('resident', instrumented)
        self.assert_mutants_serve(requests, coverage, grouped=True)
        self.assert_records(report, [FILES], coverage=True)

    def test_one_coverage_run_validates_every_group_whose_modules_it_executes(self):
        modules = self.modules(selection=True)
        sizes = [encoded(modules[file]) for file in FILES]
        coverage = sum(sizes) + len(sizes) + 1
        # Too small for one group plus a duplicate member, enough for coverage.
        budget = sum(sizes) + max(sizes) - 64
        self.assertGreater(budget, coverage + 32)
        report, requests = self.run_cli(selection=True, budget=budget)
        self.assertEqual(report['baseline']['outcome'], 'passed')
        jobs = [r['jobId'] for r in requests if r['kind'] == 'baseline']
        self.assertEqual(jobs, ['instrumented-baseline'])
        self.assertEqual(sorted(m['file'] for m in requests[0]['collectCoverage']), FILES)
        self.assertNotIn('resident', requests[0])
        self.assert_mutants_serve(requests, modules, grouped=False)
        # One run is one record, however many groups it validated.
        self.assert_records(report, [FILES], coverage=True)
        self.assertNotIn('coverage-request-exceeds-limit', json.dumps(report))

    def test_source_maps_that_make_coverage_too_large_travel_in_a_file(self):
        modules = self.modules(selection=True)
        sizes = [encoded(modules[file]) for file in FILES]
        budget = max(sizes) + 64
        # With their maps the probes would not fit one request; without, they do.
        self.assertLess(budget, sum(sizes))
        report, requests = self.run_cli('read-maps', selection=True, budget=budget)
        self.assertEqual(report['baseline']['outcome'], 'passed')
        jobs = [r['jobId'] for r in requests if r['kind'] == 'baseline']
        self.assertEqual(jobs, ['instrumented-baseline'])
        coverage = requests[0]
        self.assertEqual(sorted(m['file'] for m in coverage['collectCoverage']), FILES)
        for probe in coverage['collectCoverage']:
            self.assertIn('__oximut_m3_hit__', probe['code'])
            self.assertEqual(probe['code'], modules[probe['file']]['code'])
            self.assertEqual(probe['map']['mappings'], '')
        self.assertLessEqual(encoded(coverage['collectCoverage']), budget)
        # The file holds the maps mutants get, in the order of the request's modules.
        self.assertEqual(coverage['loggedMaps'], [
            {'file': probe['file'], 'map': modules[probe['file']]['map']}
            for probe in coverage['collectCoverage']])
        # They contain the project's source: private, and gone after the run.
        self.assertEqual(coverage['loggedModes'], [0o700, 0o600])
        self.assertFalse(Path(coverage['coverageDir']).exists())
        self.assertIn('source maps in a file', ' '.join(report['diagnostics']))
        # The validated code is what mutants run, and they still get its maps.
        self.assert_mutants_serve(requests, modules, grouped=False)
        self.assertFalse([r for r in requests if r['kind'] == 'mutant' and 'coverageMaps' in r])
        self.assert_records(report, [FILES], coverage=True)
        self.assertNotIn('coverage-request-exceeds-limit', json.dumps(report['baseline']))

    def test_coverage_within_the_budget_keeps_its_maps_in_the_request(self):
        report, requests = self.run_cli(selection=True)
        self.assertNotIn('coverageMaps', requests[0])
        self.assertTrue(all(m['map']['mappings'] for m in requests[0]['collectCoverage']))
        self.assertNotIn('source maps in a file', ' '.join(report['diagnostics']))

    def test_only_a_failure_of_an_adapter_that_ignored_the_maps_names_them(self):
        budget = max(encoded(module) for module in self.modules(selection=True).values()) + 64
        for mode, budget, hinted in (
            ('fail', budget, True), ('fail read-maps', budget, False), ('fail', None, False),
        ):
            with self.subTest(mode=mode, budget=budget):
                report, requests = self.run_cli(mode, selection=True, budget=budget)
                # The failure blocks mutants and is never retried into a pass.
                self.assertFalse([r for r in requests if r['kind'] == 'mutant'])
                self.assertEqual(sum(r['jobId'] == 'instrumented-baseline' for r in requests), 1)
                self.assertEqual(report['baseline']['outcome'], 'failed')
                hints = [d for d in report['diagnostics'] if '--no-test-selection' in d]
                self.assertEqual(len(hints), 1 if hinted else 0, report['diagnostics'])
                self.assertTrue(all('did not read' in hint for hint in hints))

    def test_a_wrong_source_map_acknowledgement_is_refused(self):
        budget = max(encoded(module) for module in self.modules(selection=True).values()) + 64
        for budget in (budget, None):
            with self.subTest(budget=budget):
                report, requests = self.run_cli('wrong-maps-ack', selection=True, budget=budget)
                self.assertFalse([r for r in requests if r['kind'] == 'mutant'])
                self.assertEqual(report['baseline']['outcome'], 'infrastructure-error')
                self.assertIn('source map acknowledgement', report['baseline']['errors'][0])

    def test_a_module_its_source_map_makes_untransportable_is_refused_before_mutants(self):
        source = SOURCES[:1]
        _, requests = self.run_cli(selection=True, sources=source)
        module = next(r for r in requests if r['kind'] == 'mutant')['mutation']
        stripped = {**module, 'map': {**module['map'], 'mappings': '', 'sourcesContent': []}}
        # The coverage run fits without the map, but no mutant request fits with it.
        budget = encoded([stripped]) + 256
        self.assertGreater(encoded(module), budget + budget // 7)
        report, requests = self.run_cli(selection=True, budget=budget, sources=source)
        self.assertIn('source maps in a file', ' '.join(report['diagnostics']))
        # Coverage itself was sent and fits: only the module with its map is refused.
        self.assertEqual(requests[0]['jobId'], 'instrumented-baseline-0')
        self.assertEqual([m['file'] for m in requests[0]['collectCoverage']], FILES[:1])
        self.assertLessEqual(encoded(requests[0]['collectCoverage']), budget)
        self.assertFalse([r for r in requests if r.get('resident')])
        self.assertFalse([r for r in requests if r['kind'] == 'mutant'])
        self.assertEqual(report['baseline']['outcome'], 'infrastructure-error')
        self.assertIn('cannot be validated', report['baseline']['errors'][0])
        self.assertTrue(all(m['outcome'] == 'skipped' for m in report['mutants']))

    def test_untransportable_module_is_refused_before_dispatch(self):
        modules = self.modules(selection=False)
        smallest = min(encoded(module) for module in modules.values())
        # The hard limit is budget + budget/7; a lone module over it can't travel.
        report, requests = self.run_cli(budget=smallest // 2)
        self.assertEqual([r['jobId'] for r in requests], ['baseline'])
        self.assertEqual(report['baseline']['outcome'], 'infrastructure-error')
        self.assertIn('exceeds the', report['baseline']['errors'][0])
        self.assertIn('cannot be validated', report['baseline']['errors'][0])
        self.assertTrue(all(m['outcome'] == 'skipped' for m in report['mutants']))

    def test_lone_module_above_the_budget_but_within_the_limit_still_runs(self):
        _, requests = self.run_cli()
        mutants = [r for r in requests if r['kind'] == 'mutant']
        modules = {module['file']: module for module in mutants[0]['resident']}
        largest = max(encoded(module) for module in modules.values())
        # Above the planning budget (lone groups), within budget + budget/7, which has
        # to hold the whole request: a lone module is sent as `mutation`, without residents.
        budget = largest - 64
        request = max(encoded({**r, 'resident': None}) for r in mutants)
        self.assertGreater(budget + budget // 7, request)
        report, requests = self.run_cli(budget=budget)
        self.assertEqual(report['baseline']['outcome'], 'passed')
        jobs = [r['jobId'] for r in requests if r['kind'] == 'baseline']
        self.assertEqual(jobs, ['instrumented-baseline-0', 'instrumented-baseline-1'])
        self.assert_mutants_serve(requests, modules, grouped=False)

    def test_mutants_too_large_for_a_request_fail_alone(self):
        # A module over 8 MiB cannot be switched, so each of its mutants carries all of it.
        with tempfile.TemporaryDirectory(prefix='oximut-oversized-') as directory:
            root = Path(directory).resolve() / 'project'
            shutil.copytree(ROOT, root, ignore=shutil.ignore_patterns('node_modules'))
            small, large = root / 'src/arithmetic-0.ts', root / 'src/large.ts'
            large.write_text('export const add = (a: number, b: number) => a + b;\n//' + 'x' * (8 << 20) + '\n')
            # The large file's mutants come first and last in turn.
            for sources in ([large, small], [small, large]):
                with self.subTest(first=sources[0].name):
                    report, requests = self.run_cli(sources=sources, root=root)
                    self.assertEqual(report['baseline']['outcome'], 'passed')
                    outcomes = {small.name: [], large.name: []}
                    for mutant in report['mutants']:
                        outcomes[Path(mutant['file']).name].append(mutant)
                    self.assertGreater(len(outcomes[small.name]), 1)
                    self.assertEqual({m['outcome'] for m in outcomes[small.name]}, {'survived'})
                    self.assertTrue(outcomes[large.name])
                    for mutant in outcomes[large.name]:
                        self.assertEqual(mutant['outcome'], 'infrastructure-error')
                        self.assertIn('exceeds the 8 MiB limit', mutant['errors'][0])
                    self.assertEqual(report['summary']['killed'], 0)
                    self.assertFalse(report['summary']['complete'])
                    sent = {r['mutation']['file'] for r in requests if r['kind'] == 'mutant'}
                    self.assertEqual(sent, {str(small)})

    def test_failed_count_changing_or_unacknowledged_validation_blocks_every_mutant(self):
        for mode, extra, outcome, message in [
            ('fail', (), 'failed', 'instrumented baseline failed'),
            ('count', ('--original-baseline',), 'infrastructure-error', 'changed baseline test counts'),
            ('no-ack', (), 'infrastructure-error', 'did not acknowledge the resident modules'),
        ]:
            with self.subTest(mode=mode):
                report, requests = self.run_cli(mode, extra=extra)
                first = ['baseline', 'instrumented-baseline'] if extra else ['instrumented-baseline', 'baseline']
                self.assertEqual([r['jobId'] for r in requests][:2], first)
                self.assertFalse(any(r['kind'] == 'mutant' for r in requests))
                self.assertEqual(report['baseline']['outcome'], outcome)
                self.assertFalse(report['summary']['complete'])
                self.assertIn(message, json.dumps(report))
                self.assertTrue(all(m['outcome'] == 'skipped' for m in report['mutants']))

    def test_later_group_count_drift_blocks_mutants_even_if_original_passes(self):
        modules = self.modules(selection=False)
        budget = max(encoded(module) for module in modules.values()) + 64
        report, requests = self.run_cli('drift', budget=budget)
        self.assertEqual([r['jobId'] for r in requests],
                         ['instrumented-baseline-0', 'instrumented-baseline-1', 'baseline'])
        self.assertEqual(report['baseline']['outcome'], 'infrastructure-error')
        self.assertIn('changed baseline test counts', json.dumps(report))
        self.assertTrue(all(m['outcome'] == 'skipped' for m in report['mutants']))

    def test_baseline_only_reports_original_order(self):
        for sources, jobs, order in [
            ((), ['baseline'], 'original-only'),
            (SOURCES, ['baseline', 'instrumented-baseline'], 'original-and-instrumented'),
        ]:
            with self.subTest(order=order):
                report, requests = self.run_cli(extra=('--baseline-only',), sources=sources)
                self.assertEqual([r['jobId'] for r in requests], jobs)
                self.assertIn(f'baseline={order}', ' '.join(report['diagnostics']))

    def test_failing_rerun_cannot_replace_the_first_failure(self):
        for mode, extra in (('both', ()), ('original', ('--original-baseline',))):
            with self.subTest(mode=mode):
                report, requests = self.run_cli(mode, extra=extra)
                self.assertFalse(any(r['kind'] == 'mutant' for r in requests))
                self.assertEqual(report['baseline']['outcome'], 'failed')
                self.assertFalse(report['summary']['complete'])
                self.assertTrue(all(m['outcome'] == 'skipped' for m in report['mutants']))
                if mode == 'both':
                    self.assertEqual(report['baseline']['jobId'], 'instrumented-baseline')
                    self.assertIn('original suite after failed validation: Failed',
                                  ' '.join(report['diagnostics']))
                    self.assertTrue(report['resources']['disabledValidationRuns'])
                else:
                    self.assertEqual(report['baseline']['jobId'], 'baseline')
                    self.assertIn('baseline=original-and-instrumented', ' '.join(report['diagnostics']))


if __name__ == '__main__':
    unittest.main()
