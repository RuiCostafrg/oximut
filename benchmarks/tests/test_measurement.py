import ctypes
import errno
import importlib.util
import json
import os
from pathlib import Path
import sys
import tempfile
import time
import unittest
from unittest import mock

SPEC = importlib.util.spec_from_file_location('benchmark_runner', Path(__file__).parents[1] / 'run.py')
runner = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(runner)


class ProcessStatsTests(unittest.TestCase):
    def test_rollup_rss_is_strict_and_does_not_include_pss(self):
        self.assertEqual(runner.parse_rollup_rss('Rss: 123 kB\nPss: 7 kB\n'), 123 * 1024)
        for value in ('Pss: 1 kB', 'Rss: -1 kB', 'Rss: 1 MB',
                      'Rss: 1 kB\nRss: 2 kB', 'Rss: 1', 'Rss: ١ kB'):
            with self.subTest(value=value), self.assertRaises(ValueError):
                runner.parse_rollup_rss(value)

    def test_memory_unavailable_for_live_process_invalidates_sample(self):
        tail = ['S', '12', '34'] + ['0'] * 16 + ['9876', '1234', '7']
        stat = '99 (worker) ' + ' '.join(tail)
        with mock.patch.object(Path, 'read_text', side_effect=[PermissionError('restricted'), stat]):
            rss, errors = runner.aggregate_rollup_rss({99: {'starttime': 9876}})
        self.assertEqual(rss, 0)
        self.assertEqual(len(errors), 1)
        self.assertIn('RSS unavailable', errors[0])

    def test_exit_or_reused_pid_during_memory_sample_is_ignored(self):
        tail = ['S', '12', '34'] + ['0'] * 16 + ['9877', '1234', '7']
        for values in ([FileNotFoundError(), FileNotFoundError()],
                       ['Rss: 123 kB', ProcessLookupError()],
                       [ProcessLookupError()],
                       ['Rss: 123 kB', '99 (worker) ' + ' '.join(tail)]):
            with mock.patch.object(Path, 'read_text', side_effect=values):
                self.assertEqual(runner.aggregate_rollup_rss({99: {'starttime': 9876}}), (0, []))

    def test_stat_command_can_contain_parentheses_and_spaces(self):
        # Real proc layout: fields 3..24, with arbitrary comm text in field 2.
        tail = ['S', '12', '34'] + ['0'] * 16 + ['9876', '1234', '7']
        result = runner.parse_proc_stat('99 (worker ) name) ' + ' '.join(tail))
        self.assertEqual((result['pid'], result['ppid'], result['pgrp']), (99, 12, 34))
        self.assertEqual(result['starttime'], 9876)
        self.assertEqual(result['rss_bytes'], 7 * runner.PAGE_SIZE)

    def test_optional_peak_details_use_the_same_verified_rss_reads(self):
        """Retain peak components without extra reads or reused-PID evidence."""
        tail = ['S', '12', '34'] + ['0'] * 16 + ['9876', '1234', '7']
        stat = '99 (worker) ' + ' '.join(tail)
        details=[]
        with mock.patch.object(Path,'read_text',side_effect=['Rss: 123 kB',stat]) as reader:
            total,errors=runner.aggregate_rollup_rss({99:{'starttime':9876}},details)
        self.assertEqual(reader.call_count,2)
        self.assertEqual(errors,[])
        self.assertEqual(details,[{'pid':99,'ppid':12,'starttime':9876,'rss_bytes':total,'comm':'worker','cmdline':''}])
        details=[]
        with mock.patch.object(Path,'read_text',side_effect=['Rss: 123 kB',stat]):
            self.assertEqual(runner.aggregate_rollup_rss({99:{'starttime':9875}},details),(0,[]))
        self.assertEqual(details,[])

    def test_rollup_pss_and_private_split_are_parsed_and_summed(self):
        """Pss is the like-for-like memory figure: a page two forks share is counted once in total."""
        rollup = ('Rss: 200 kB\nPss: 120 kB\nShared_Clean: 80 kB\nShared_Dirty: 0 kB\n'
                  'Private_Clean: 20 kB\nPrivate_Dirty: 100 kB\nAnonymous: 100 kB\nPss_Anon: 90 kB\n')
        self.assertEqual(runner.parse_rollup_fields(rollup), {
            'Pss': 120 * 1024, 'Shared_Clean': 80 * 1024, 'Shared_Dirty': 0, 'Private_Clean': 20 * 1024,
            'Private_Dirty': 100 * 1024, 'Anonymous': 100 * 1024})
        self.assertEqual(runner.parse_rollup_fields('Pss: x kB\nPss: 1 MB\n'), {})
        tail = ['S', '12', '34'] + ['0'] * 16 + ['9876', '1234', '7']
        stat = '99 (worker) ' + ' '.join(tail)
        extras, details = {}, []
        with mock.patch.object(Path, 'read_text', side_effect=[rollup, stat]):
            total, errors = runner.aggregate_rollup_rss({99: {'starttime': 9876}}, details, extras)
        self.assertEqual((total, errors, extras['pss_bytes']), (200 * 1024, [], 120 * 1024))
        self.assertEqual(details[0]['pss_bytes'], 120 * 1024)
        self.assertEqual(details[0]['private_dirty_bytes'], 100 * 1024)
        # A Pss above Rss is never believed; a kernel without Pss yields no Pss claim at all.
        extras = {}
        with mock.patch.object(Path, 'read_text', side_effect=['Rss: 10 kB\nPss: 99 kB\n', stat]):
            runner.aggregate_rollup_rss({99: {'starttime': 9876}}, None, extras)
        self.assertEqual(extras['pss_bytes'], 10 * 1024)
        extras = {}
        with mock.patch.object(Path, 'read_text', side_effect=['Rss: 10 kB\n', stat]):
            runner.aggregate_rollup_rss({99: {'starttime': 9876}}, None, extras)
        self.assertIsNone(extras['pss_bytes'])

    def test_tree_tracks_reparented_and_nested_children_but_excludes_other_jobs(self):
        def stat(pid, ppid, pgrp=10, start=100):
            return dict(pid=pid, ppid=ppid, pgrp=pgrp, starttime=start)
        snapshot = {10: stat(10, 1), 11: stat(11, 10),
                    12: stat(12, 11, 12), 20: stat(20, 1, 20)}
        known = {}
        self.assertEqual(set(runner.process_tree(snapshot, 10, known, 999)), {10, 11, 12})
        reparented = {12: stat(12, 999, 12), 20: stat(20, 1, 20)}
        self.assertEqual(set(runner.process_tree(reparented, 10, known, 999)), {12})


class LostProcessTests(unittest.TestCase):
    """macOS cannot wait4 a tree process reparented to launchd; these are the ones it adds."""

    def test_a_process_reparented_to_launchd_is_lost(self):
        sightings = {(10, 1): (5, 7), (20, 2): (1, None)}
        self.assertEqual(runner.lost_processes(sightings, 10), {(20, 2)})

    def test_a_descendant_of_a_lost_process_is_lost(self):
        sightings = {(10, 1): (5, 7), (20, 2): (1, None), (21, 3): (20, 2), (22, 4): (21, 3)}
        self.assertEqual(runner.lost_processes(sightings, 10), {(20, 2), (21, 3), (22, 4)})

    def test_the_root_is_never_lost(self):
        self.assertEqual(runner.lost_processes({(10, 1): (1, None)}, 10), set())

    def test_an_unrelated_process_is_not_lost(self):
        sightings = {(10, 1): (5, 7), (21, 3): (20, 2), (30, 4): (5, 7)}
        self.assertEqual(runner.lost_processes(sightings, 10), set())

    def test_pid_reuse_with_a_different_starttime_is_not_lost(self):
        # The old (20, 2) was orphaned; the new (20, 9) is a child of a still-rooted process.
        sightings = {(10, 1): (5, 7), (20, 2): (1, None), (20, 9): (21, 3), (21, 3): (10, 1)}
        self.assertEqual(runner.lost_processes(sightings, 10), {(20, 2)})


class DarwinSamplingTests(unittest.TestCase):
    """The macOS libproc path, with the kernel answers faked so it is checked on every platform."""
    darwin = runner.darwin_process

    def bsd(self, pid=99, ppid=12, pgrp=34, status=2, start=(7, 5)):
        info = self.darwin.BsdInfo(pbi_pid=pid, pbi_ppid=ppid, pbi_pgid=pgrp, pbi_status=status,
                                   pbi_comm=b'node', pbi_start_tvsec=start[0], pbi_start_tvusec=start[1])
        return info

    def test_structures_have_the_sizes_of_the_c_headers(self):
        self.assertEqual(ctypes.sizeof(self.darwin.BsdInfo), 136)
        self.assertEqual(ctypes.sizeof(self.darwin.TaskInfo), 96)
        self.assertEqual(self.darwin.TaskInfo.pti_resident_size.offset, 8)
        self.assertEqual(self.darwin.BsdInfo.pbi_pgid.offset, 100)
        self.assertEqual(self.darwin.BsdInfo.pbi_start_tvsec.offset, 120)
        self.assertEqual(ctypes.sizeof(self.darwin.RusageInfoV2), 160)
        self.assertEqual(self.darwin.RusageInfoV2.ri_phys_footprint.offset, 72)

    def test_bsd_info_maps_to_the_fields_the_process_tree_uses(self):
        stat = self.darwin.stat_of(self.bsd())
        self.assertEqual(stat, {'pid': 99, 'comm': 'node', 'state': 'R', 'ppid': 12, 'pgrp': 34,
                                'starttime': 7_000_005})
        self.assertEqual(self.darwin.stat_of(self.bsd(status=self.darwin.SZOMB))['state'], 'Z')
        self.assertEqual(set(runner.process_tree({99: stat}, 34, {}, 1000)), {99})

    def test_resident_sizes_are_summed_only_for_the_sampled_identities(self):
        sizes = {1: 1000, 2: 2000, 3: 4000, 4: None, 5: 3000}
        stats = {1: {'starttime': 10, 'state': 'R', 'ppid': 0, 'comm': 'a'},
                 2: {'starttime': 21, 'state': 'R', 'ppid': 1, 'comm': 'b'},  # reused PID
                 3: {'starttime': 30, 'state': 'Z', 'ppid': 1, 'comm': 'c'},
                 4: None,  # exited
                 5: {'starttime': 50, 'state': 'R', 'ppid': 1, 'comm': 'e'}}

        def info(pid, flavor, structure):
            return None if sizes[pid] is None else structure(pti_resident_size=sizes[pid])
        tree = {pid: {'starttime': pid * 10} for pid in sizes}
        details = []
        with mock.patch.object(self.darwin, 'pid_info', side_effect=info), \
             mock.patch.object(self.darwin, 'process_stat', side_effect=stats.get):
            self.assertEqual(self.darwin.aggregate_resident(tree, details), (4000, []))
        self.assertEqual([(entry['pid'], entry['rss_bytes']) for entry in details],
                         [(1, 1000), (5, 3000)])

    def test_a_missing_footprint_drops_the_sample_footprint_not_the_run(self):
        stats = {1: {'starttime': 10, 'state': 'R', 'ppid': 0, 'comm': 'node'},
                 2: {'starttime': 20, 'state': 'R', 'ppid': 1, 'comm': 'ps'}}
        tree = {1: {'starttime': 10}, 2: {'starttime': 20}}
        extras = {}
        with mock.patch.object(self.darwin, 'pid_info',
                               side_effect=lambda pid, flavor, structure: structure(pti_resident_size=pid * 100)), \
             mock.patch.object(self.darwin, 'process_stat', side_effect=stats.get), \
             mock.patch.object(self.darwin, 'physical_footprint', side_effect=lambda pid: None if pid == 2 else 7), \
             mock.patch.object(self.darwin, 'mach_seconds', side_effect=lambda value: value / 1e9):
            self.assertEqual(self.darwin.aggregate_resident(tree, None, extras), (300, []))
        self.assertIsNone(extras['footprint_bytes'])

    def test_cpu_totals_are_reported_for_each_identity_checked_process(self):
        stats = {1: {'starttime': 10, 'state': 'R', 'ppid': 0, 'comm': 'node'}}
        extras = {}
        with mock.patch.object(
                self.darwin, 'pid_info',
                side_effect=lambda pid, flavor, structure: structure(
                    pti_resident_size=100, pti_total_user=2_000_000_000, pti_total_system=1_000_000_000)), \
             mock.patch.object(self.darwin, 'process_stat', side_effect=stats.get), \
             mock.patch.object(self.darwin, 'physical_footprint', return_value=7), \
             mock.patch.object(self.darwin, 'mach_seconds', side_effect=lambda value: value / 1e9):
            self.assertEqual(self.darwin.aggregate_resident({1: {'starttime': 10}}, None, extras), (100, []))
        self.assertEqual(extras['cpu'], {(1, 10): (2., 1.)})

    def test_mach_absolute_time_is_converted_with_the_timebase(self):
        with mock.patch.object(self.darwin, 'mach_timebase', return_value=(125, 3)):
            self.assertAlmostEqual(self.darwin.mach_seconds(1_000_000_000), 125 / 3)
            self.assertAlmostEqual(self.darwin.mach_seconds(24), 24 * 125 / 3 / 1e9)

    @unittest.skipUnless(runner.DARWIN, 'reads this process through libproc')
    def test_task_cpu_totals_are_mach_time_and_convert_to_process_time(self):
        # proc_taskinfo CPU totals are Mach absolute time (ticks on Apple Silicon, where the
        # timebase is 125/3): read as nanoseconds they would be about 42x too small, and
        # converted twice about 42x too large.
        deadline = time.process_time() + .3
        while time.process_time() < deadline:
            pass
        info = self.darwin.pid_info(os.getpid(), self.darwin.PROC_PIDTASKINFO, self.darwin.TaskInfo)
        used = time.process_time()
        sampled = self.darwin.mach_seconds(info.pti_total_user + info.pti_total_system)
        self.assertAlmostEqual(sampled, used, delta=max(.05, .2 * used))

    def test_an_unreadable_live_process_is_an_accounting_error(self):
        for error in (OSError(5, 'broken'), OSError(errno.EPERM, 'not permitted')):
            with self.subTest(error=error), \
                 mock.patch.object(self.darwin, 'pid_info', side_effect=error):
                total, errors = self.darwin.aggregate_resident({9: {'starttime': 1}})
            self.assertEqual(total, 0)
            self.assertIn('9: RSS unavailable', errors[0])

    def test_process_snapshot_skips_a_pid_it_may_not_read(self):
        permitted = {'pid': 2, 'starttime': 20, 'state': 'R'}

        def stat(pid):
            if pid == 1:
                raise OSError(errno.EPERM, 'not permitted')
            return permitted

        with mock.patch.object(self.darwin, 'list_pids', return_value=[1, 2]), \
             mock.patch.object(self.darwin, 'process_stat', side_effect=stat):
            self.assertEqual(self.darwin.process_snapshot(), {2: permitted})


def alive(pid):
    if runner.DARWIN:
        stat = runner.darwin_process.process_stat(pid)
        return stat is not None and stat['state'] != 'Z'
    return Path(f'/proc/{pid}').exists()


@unittest.skipUnless(runner.LINUX_KERNEL or runner.DARWIN, 'requires the Linux or macOS process sampler')
class CommandTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.path = Path(self.temp.name)

    def tearDown(self):
        self.temp.cleanup()

    def run_python(self, script, **kwargs):
        return runner.run_command([sys.executable, '-u', '-c', script], self.path,
                                  self.path / 'output.log', sample_interval=.01, **kwargs)

    def test_exit_failure_and_spawn_failure_are_not_success(self):
        result = self.run_python("print('diagnostic'); raise SystemExit(3)")
        self.assertFalse(result['success'])
        self.assertEqual(result['exit_code'], 3)
        self.assertIn('diagnostic', (self.path / 'output.log').read_text())
        missing = runner.run_command(['/nonexistent/oximut-command'], self.path,
                                     self.path / 'missing.log')
        self.assertFalse(missing['success'])
        self.assertIsNotNone(missing['spawn_error'])

    def test_noisy_output_is_bounded_without_changing_success(self):
        result = self.run_python("import os; os.write(1, b'x' * 200000)", output_limit=1234)
        self.assertTrue(result['success'])
        self.assertTrue(result['output_truncated'])
        self.assertEqual(result['output_bytes'], 200000)
        self.assertEqual((self.path / 'output.log').stat().st_size, 1234)

    def test_timeout_reaps_a_detached_descendant(self):
        script = ("import subprocess,sys,time; "
                  "p=subprocess.Popen([sys.executable,'-c','import time; time.sleep(60)'], "
                  "start_new_session=True); print(p.pid,flush=True); time.sleep(60)")
        before = time.monotonic()
        # The fixture must create its detached child before the deadline.
        # Python startup/imports can exceed 300ms on PRoot or loaded CI hosts.
        timeout = 2
        result = self.run_python(script, timeout=timeout)
        self.assertTrue(result['timed_out'])
        self.assertFalse(result['success'])
        # Both children would sleep for 60 s: a bound well below that shows the deadline
        # killed them, however long a loaded host takes to notice (it took 5.2 s once).
        self.assertLess(time.monotonic() - before, 30)
        descendant = int((self.path / 'output.log').read_text().strip())
        self.assertFalse(alive(descendant), 'descendant must be reaped')
        # Discovery can span scans when the parent exits before the child is seen.
        self.assertGreaterEqual(result['observed_process_count'], 2)

    def test_successful_parent_leaving_descendant_is_failed_and_cleaned(self):
        # macOS has no subreaper: a detached child is only found if it is sampled while its parent lives.
        script = ("import subprocess,sys,time; "
                  "p=subprocess.Popen([sys.executable,'-c','import time; time.sleep(60)'], "
                  "start_new_session=True); print(p.pid,flush=True); time.sleep(1)")
        result = self.run_python(script, timeout=3)
        self.assertEqual(result['exit_code'], 0)
        self.assertTrue(result['descendant_cleanup_required'])
        self.assertFalse(result['success'])
        descendant = int((self.path / 'output.log').read_text().strip())
        self.assertFalse(alive(descendant))

    # The sampler reads /proc every 10 ms, so a process only counts if it is still alive
    # when a sample runs. A loaded host can starve the sampler for longer than a 50 ms
    # fixture lives; the fixtures below stay alive for a second after their work instead.
    LIVE_FOR_SAMPLING = 'time.sleep(1)'

    def run_sampled(self, script, **kwargs):
        """run_python, repeated (at most 3 runs) until the sampler saw the process alive.

        A starved sampler can still miss even a one-second fixture. That is the host, not
        the property under test (what is recorded about a process the sampler did see),
        so only a run that observed nothing is repeated."""
        for _ in range(2):
            result = self.run_python(script, **kwargs)
            if result['peak_aggregate_rss_bytes'] > 0:
                return result
        return self.run_python(script, **kwargs)

    def test_reaped_child_cpu_and_process_tree_memory_are_recorded(self):
        child = ("import time; a=bytearray(10000000); end=time.process_time()+.05\n"
                 f"while time.process_time()<end: pass\n{self.LIVE_FOR_SAMPLING}")
        result = self.run_sampled(f'import subprocess,sys; subprocess.run([sys.executable,"-c",{child!r}],check=True)')
        self.assertTrue(result['success'])
        self.assertGreater(result['cpu_seconds'], .03)
        self.assertGreater(result['peak_aggregate_rss_bytes'], 0)
        self.assertEqual(result['memory_method'], runner.MEMORY_METHOD)
        self.assertEqual(result['peak_aggregate_pss_bytes'] is None, runner.DARWIN)
        if runner.DARWIN:
            self.assertGreater(result['peak_aggregate_footprint_bytes'], 10_000_000)  # the child's bytearray
        else:
            self.assertIsNone(result['peak_aggregate_footprint_bytes'])
        self.assertEqual(result['memory_errors'], [])
        self.assertGreaterEqual(result['peak_process_count'], 2)

    def test_cpu_of_a_reaped_grandchild_is_counted(self):
        grandchild = "import time\nend=time.process_time()+.3\nwhile time.process_time()<end: pass"
        child = f'import subprocess,sys; subprocess.run([sys.executable,"-c",{grandchild!r}],check=True)'
        result = self.run_python(f'import subprocess,sys; subprocess.run([sys.executable,"-c",{child!r}],check=True)')
        self.assertTrue(result['success'])
        self.assertGreater(result['cpu_seconds'], .25)

    def test_opt_in_peak_snapshot_reconciles_with_the_reported_memory_peak(self):
        """Reconcile recorded process components with the measured aggregate peak."""
        with mock.patch.dict(os.environ,{'OXIMUT_PROFILE_MEMORY':'1'}):
            result=self.run_sampled(f'import time; data=bytearray(8000000); {self.LIVE_FOR_SAMPLING}')
        self.assertTrue(result['success'])
        snapshot=result['peak_rss_snapshot']
        self.assertEqual(sum(p['rss_bytes'] for p in snapshot['processes']),result['peak_aggregate_rss_bytes'])
        self.assertGreater(snapshot['root_pid'],0)
        self.assertLessEqual(snapshot['sampled_wall_seconds'],result['wall_seconds'])

    def test_explicit_environment_controls_peak_capture_in_both_directions(self):
        """Honor explicit profiling environments rather than parent switches."""
        script=f'import time; {self.LIVE_FOR_SAMPLING}'
        with mock.patch.dict(os.environ,{'OXIMUT_PROFILE_MEMORY':'0'}):
            result=self.run_sampled(script,env={**os.environ,'OXIMUT_PROFILE_MEMORY':'1'})
        self.assertTrue(result['success'])
        self.assertIsNotNone(result.get('peak_rss_snapshot'))
        with mock.patch.dict(os.environ,{'OXIMUT_PROFILE_MEMORY':'1'}):
            result=self.run_python(script,env={**os.environ,'OXIMUT_PROFILE_MEMORY':'0'})
        self.assertTrue(result['success'])
        self.assertNotIn('peak_rss_snapshot',result)


class ArtifactTests(unittest.TestCase):
    @staticmethod
    def pure_test_files():
        return {'fixtures/pure/test/logic.test.ts': {
            'tests': [{'id': str(i), 'name': f'test {i}'} for i in range(7)]}}

    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.path = Path(self.temp.name) / 'report.json'

    def tearDown(self):
        self.temp.cleanup()

    def write(self, value):
        self.path.write_text(json.dumps(value))

    def test_failed_exit_cannot_be_rescued_by_a_passing_report(self):
        self.write({'success': True, 'numTotalTests': 1, 'numPassedTests': 1})
        with self.assertRaises(ValueError):
            runner.validate_artifact('vitest', self.path, False)

    def test_missing_malformed_empty_and_failed_reports_are_rejected(self):
        with self.assertRaises(OSError):
            runner.validate_artifact('vitest', self.path, True)
        self.path.write_text('{partial')
        with self.assertRaises(ValueError):
            runner.validate_artifact('vitest', self.path, True)
        for report in [{'success': True, 'numTotalTests': 0, 'numPassedTests': 0},
                       {'success': False, 'numTotalTests': 1, 'numPassedTests': 0}]:
            self.write(report)
            with self.assertRaises(ValueError):
                runner.validate_artifact('vitest', self.path, True)
        self.write({'schemaVersion': '2', 'files': {}})
        with self.assertRaises(ValueError):
            runner.validate_artifact('stryker', self.path, True)

    def test_counts_and_outcome_identity_preserve_real_classification_changes(self):
        def report(statuses):
            return {'schemaVersion': '2', 'files': {'a.ts': {'mutants': [
                {'id': str(i), 'status': status, 'testsCompleted': 1} for i, status in enumerate(statuses)]}}}
        self.write(report(['Killed', 'Survived', 'NoCoverage', 'CompileError', 'Timeout', 'Ignored']))
        original = runner.validate_artifact('stryker', self.path, True)
        self.assertEqual(original['mutant_count'], 6)
        self.assertEqual(original['mutation_status_counts']['Killed'], 1)
        self.write(report(['Survived', 'Killed', 'NoCoverage', 'CompileError', 'Timeout', 'Ignored']))
        changed = runner.validate_artifact('stryker', self.path, True)
        self.assertEqual(original['mutation_status_counts'], changed['mutation_status_counts'])
        self.assertNotEqual(original['mutation_outcome_sha256'], changed['mutation_outcome_sha256'])
        for status in ['Pending', 'unknown', 'RuntimeError']:
            self.write(report([status]))
            with self.assertRaises(ValueError):
                runner.validate_artifact('stryker', self.path, True)

    @unittest.skipUnless(runner.LINUX_KERNEL, 'the fixture campaign is Linux only')
    def test_existing_output_directory_cannot_reuse_reports(self):
        # No tools are launched because a pre-existing destination is rejected first.
        with self.assertRaises(FileExistsError):
            runner.main(['--output', self.temp.name, '--repetitions', '1', '--warmups', '0'])

    def test_zero_test_classifications_and_failed_semantic_sentinel_are_rejected(self):
        sentinel = {'id': '0', 'mutatorName': 'BlockStatement', 'replacement': '{}',
                    'location': {'start': {'line': 1}}, 'status': 'Killed', 'testsCompleted': 1}
        report = {'schemaVersion': '1.0', 'testFiles': self.pure_test_files(),
                  'files': {'fixtures/pure/src/logic.ts': {'mutants': [sentinel]}}}
        self.write(report)
        self.assertEqual(runner.validate_artifact('stryker', self.path, True, 'pure')['mutant_count'], 1)
        report['testFiles'] = {}
        self.write(report)
        with self.assertRaises(ValueError):
            runner.validate_artifact('stryker', self.path, True, 'pure')
        report['testFiles'] = self.pure_test_files()
        for status, completed in [('Survived', 0), ('Killed', 0), ('Survived', 1)]:
            sentinel.update(status=status, testsCompleted=completed)
            self.write(report)
            with self.assertRaises(ValueError):
                runner.validate_artifact('stryker', self.path, True, 'pure')

    @unittest.skipUnless(runner.LINUX_KERNEL, 'the fixture campaign is Linux only')
    def test_main_fails_when_measured_mutant_outcomes_disagree(self):
        runs = 0
        def fake_run(command, cwd, log_path, timeout, interval, limit, env):
            nonlocal runs
            runs += 1
            self.assertEqual(env['OXIMUT_FIXTURE_MODE'], 'fixture')
            sentinel = {'id': '0', 'mutatorName': 'BlockStatement', 'replacement': '{}',
                        'location': {'start': {'line': 1}}, 'status': 'Killed', 'testsCompleted': 1}
            outcomes = [sentinel, {'id': '1', 'status': 'Killed' if runs == 1 else 'Survived',
                                   'testsCompleted': 1}]
            Path(env['OXIMUT_BENCH_REPORT']).write_text(json.dumps(
                {'schemaVersion': '1.0', 'testFiles': self.pure_test_files(),
                 'files': {'fixtures/pure/src/logic.ts': {'mutants': outcomes}}}))
            log_path.write_text('')
            return dict(success=True, wall_seconds=1, cpu_seconds=1,
                        peak_aggregate_rss_bytes=1000, peak_process_count=1)
        output = Path(self.temp.name) / 'new-output'
        with mock.patch.object(runner, 'metadata', return_value={'input_sha256': {}}), \
             mock.patch.object(runner, 'run_command', side_effect=fake_run), \
             mock.patch.dict(os.environ, {'OXIMUT_FIXTURE_MODE': 'unexpected'}):
            code = runner.main(['--output', str(output), '--tools', 'stryker',
                                '--fixtures', 'pure', '--repetitions', '2', '--warmups', '0'])
        self.assertEqual(code, 1)
        self.assertFalse(json.loads((output / 'summary.json').read_text())[0]['outcomes_agree'])

    def test_vitest_identity_changes_even_with_equal_test_counts(self):
        report = {'success': True, 'numTotalTests': 1, 'numPassedTests': 1,
                  'testResults': [{'name': 'test/a.test.ts', 'assertionResults': [
                      {'fullName': 'first test', 'status': 'passed', 'duration': 1}]}]}
        self.write(report)
        first = runner.validate_artifact('vitest', self.path, True)
        report['testResults'][0]['assertionResults'][0]['fullName'] = 'different test'
        self.write(report)
        second = runner.validate_artifact('vitest', self.path, True)
        rows = [dict(fixture='pure', tool='vitest', warmup=False, success=True,
                     wall_seconds=1, cpu_seconds=1, peak_aggregate_rss_bytes=1,
                     peak_process_count=1, **data) for data in [first, second]]
        self.assertFalse(runner.summarize(rows)[0]['outcomes_agree'])

    def test_vitest_fixture_scope_rejects_wrong_counts_and_other_fixture_files(self):
        report = {'success': True, 'numTotalTests': 7, 'numPassedTests': 7,
                  'testResults': [{'name': str(runner.ROOT / 'fixtures/pure/test/logic.test.ts'),
                                   'assertionResults': [
                                       {'fullName': f'test {i}', 'status': 'passed'} for i in range(7)]}]}
        self.write(report)
        self.assertEqual(runner.validate_artifact('vitest', self.path, True, 'pure')
                         ['test_counts']['numTotalTests'], 7)
        with self.assertRaises(ValueError):
            runner.validate_artifact('vitest', self.path, True, 'stateful')
        report['testResults'][0]['name'] = str(runner.ROOT / 'fixtures/stateful/test/service.test.ts')
        self.write(report)
        with self.assertRaises(ValueError):
            runner.validate_artifact('vitest', self.path, True, 'pure')


if __name__ == '__main__':
    unittest.main()
