"""Memory attribution must name each process by its place in the tree and find the peak."""
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import memory_attribution as attribution

MIB = 1 << 20


def proc(pid, ppid, comm, cmdline, pss, dirty=0):
    return {'pid': pid, 'ppid': ppid, 'comm': comm, 'cmdline': cmdline, 'pss_bytes': pss * MIB,
            'rss_bytes': pss * MIB * 2, 'private_dirty_bytes': dirty * MIB}


def tree(lanes):
    """cli > supervisor > controller > (zygote, template) > lanes: one lane off the zygote, `lanes` off the template."""
    zygote = '/usr/bin/node --single-threaded zygote.cjs'
    base = [proc(1, 0, 'oximut', '/work/oximut --root .', 10), proc(2, 1, 'python3', 'python3 supervisor.py node', 5),
            proc(3, 2, 'node', 'node m2-runner.mjs', 200), {**proc(4, 3, 'node', zygote, 80), 'zygote_template': False},
            {**proc(5, 3, 'node', zygote, 60), 'zygote_template': True}, proc(6, 4, 'node', zygote, 15, 9)]
    return base + [proc(10 + index, 5, 'node', zygote, 20, 12) for index in range(lanes)]


class AttributionTests(unittest.TestCase):
    def test_roles_follow_the_process_tree(self):
        sample = tree(2)
        ever = {entry['ppid'] for entry in sample}
        roles = attribution.classify(sample, ever, 'oximut')
        self.assertEqual([roles[pid] for pid in (1, 2, 3, 4, 5, 6, 10, 11)],
                         ['cli', 'supervisor', 'controller', 'zygote', 'template', 'lane', 'lane', 'lane'])

    def test_stock_workers_are_not_lanes_and_stryker_is_split_main_and_workers(self):
        sample = [proc(1, 0, 'oximut', '/work/oximut', 5), proc(2, 1, 'node', 'node m2-runner.mjs', 90),
                  proc(3, 2, 'node', 'node vitest worker', 70)]
        roles = attribution.classify(sample, {1, 2}, 'oximut')
        self.assertEqual([roles[2], roles[3]], ['controller', 'worker'])
        roles = attribution.classify([proc(1, 0, 'node', 'stryker', 100), proc(2, 1, 'node', 'worker', 80)], {1}, 'stryker')
        self.assertEqual([roles[1], roles[2]], ['stryker-main', 'stryker-worker'])

    def test_the_peak_time_and_split_come_from_the_sample_with_the_most_pss(self):
        timeline = [{'wall_seconds': 1., 'processes': tree(1)}, {'wall_seconds': 2., 'processes': tree(4)},
                    {'wall_seconds': 3., 'processes': tree(2)}]
        result = attribution.analyze({'label': 'head', 'timeline': timeline})
        self.assertEqual(result['peak_t'], 2.)
        self.assertEqual(result['peak_split']['lane']['count'], 5)
        self.assertEqual(result['peak_split']['lane']['pss'], (15 + 4 * 20) * MIB)
        self.assertEqual(result['peak_pss'], (10 + 5 + 200 + 80 + 60 + 15 + 80) * MIB)
        # Lanes over the run: the zygote's direct lane (9 MiB dirty) plus n template lanes (12 MiB each).
        self.assertAlmostEqual(result['lane_mean_private_dirty'] / MIB, (21 + 57 + 33) / (2 + 5 + 3))
        text = '\n'.join(attribution.render('run', result))
        self.assertIn('| lane | 5 |', text)
        self.assertIn('at 2.0 s of 3.0 s', text)


if __name__ == '__main__':
    unittest.main()
