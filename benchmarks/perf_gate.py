#!/usr/bin/env python3
"""Performance gate: measure a pull request's build against its base, then decide.

`measure` runs each workload with both candidates (base and head binaries, each with its
own adapter directory) on the same machine, in interleaved rounds after a warmup, and
writes one JSON record per workload. `decide` applies benchmarks/perf-gate.json and the
pull request labels to those records (the rules live in perf_gate_rules.py), writes a
markdown summary and exits non-zero when the gate fails. See docs/perf-gate.md.

Build both candidates first: this command never builds, installs or retries.
"""
from __future__ import annotations

import argparse
import json
import os
from pathlib import Path
import platform as host
import re
import shutil
import subprocess
import sys
import tempfile
from types import SimpleNamespace

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import m6  # noqa: E402
import multi_project  # noqa: E402
import perf_gate_rules as rules  # noqa: E402
import real_project  # noqa: E402
import run as measurement  # noqa: E402

CONFIG = HERE / 'perf-gate.json'
SCHEMA_VERSION = 1
# What a random test can do to a mutant. Timeouts and engine failures are never excused.
UNSTABLE_OUTCOMES = {'killed', 'survived', 'no-coverage'}


# --- plan ------------------------------------------------------------------------------------

def check_unstable_mutants(name, settings):
    """Reject a malformed `unstable_mutants` list: a typo must not silently excuse or miss a mutant."""
    entries = settings.get('unstable_mutants', [])
    if entries and settings['kind'] != 'multi-project':
        raise ValueError(f'{name}: unstable_mutants is only supported for multi-project workloads')
    for entry in entries:
        identity, outcomes = entry.get('identity'), entry.get('outcomes')
        if not isinstance(identity, str) or not re.fullmatch(r'[^:]+:[0-9a-f]{64}', identity):
            raise ValueError(f'{name}: unstable mutant identity {identity!r} is not "<file>:<sha256>"')
        if not isinstance(outcomes, list) or len(set(outcomes)) < 2 or not set(outcomes) <= UNSTABLE_OUTCOMES:
            raise ValueError(f'{name}: unstable mutant {identity} needs at least two outcomes of {sorted(UNSTABLE_OUTCOMES)}')
        if not entry.get('reason'):
            raise ValueError(f'{name}: unstable mutant {identity} has no reason')
    if len({entry['identity'] for entry in entries}) != len(entries):
        raise ValueError(f'{name}: an unstable mutant is listed twice')


def load_config(path=CONFIG):
    config = json.loads(Path(path).read_text())
    for name, settings in config['workloads'].items():
        if settings['kind'] not in ('colord', 'multi-project'):
            raise ValueError(f'{name}: unknown workload kind {settings["kind"]!r}')
        check_unstable_mutants(name, settings)
    memory_metrics = sorted(key for key in rules.TOLERANCE_KEYS if key.startswith('memory_'))
    for platform, section in config.get('platforms', {}).items():
        unknown = sorted(set(section.get('workloads', {})) - config['workloads'].keys())
        if unknown:
            raise ValueError(f'platform {platform}: unknown workloads {unknown}')
        gated_memory = section.get('memory_gated', rules.DEFAULT_MEMORY_GATED)
        bad = sorted(set(gated_memory) - set(memory_metrics))
        if bad:
            raise ValueError(f'platform {platform}: cannot gate {bad}; choose from the memory metrics {memory_metrics}')
        for name in config['workloads']:
            settings = rules.effective_settings(config, platform, name)
            gated = [*rules.TIME_METRICS, *gated_memory]
            if 'memory_pss_bytes' in gated_memory:
                # Without a Pss sample the rules fall back to summed RSS on both sides.
                gated.append('memory_rss_bytes')
            for metric in gated:
                key = rules.TOLERANCE_KEYS[metric]
                if type(settings['tolerances'].get(key)) not in (int, float):
                    raise ValueError(f'platform {platform}, workload {name}: gated metric {metric} '
                                     f'has no numeric {key!r} tolerance')
    return config


def detect_platform(system=None, machine_name=None):
    """The gate platform of this host: 'linux-x64' or 'macos-arm64' (anything else cannot be gated)."""
    system, machine_name = system or host.system(), machine_name or host.machine()
    found = {('Linux', 'x86_64'): 'linux-x64', ('Darwin', 'arm64'): 'macos-arm64'}.get((system, machine_name))
    if found is None:
        raise ValueError(f'unsupported platform {system}/{machine_name}: the gate runs on linux-x64 and macos-arm64')
    return found


def select_workloads(config, profile, explicit=()):
    """Workload names for a profile ('pr', 'full' or 'all'), or exactly the named ones."""
    if explicit:
        unknown = sorted(set(explicit) - config['workloads'].keys())
        if unknown:
            raise ValueError(f'unknown workloads {unknown}; choose from {sorted(config["workloads"])}')
        return list(explicit)
    return [name for name, settings in config['workloads'].items()
            if profile == 'all' or settings['profile'] == profile]


def round_order(index, with_stryker):
    """Interleaving: base/head swap places every round and Stryker sits between them.

    Even rounds run base, stryker, head; odd rounds head, stryker, base. Over a pair of
    rounds each candidate runs once first and once last (ABBA), cancelling linear drift
    on the runner, and both candidates are equally far from the Stryker run they are
    compared with.
    """
    order = ['base', 'head'] if index % 2 == 0 else ['head', 'base']
    if with_stryker:
        order.insert(1, 'stryker')
    return order


# --- measurement helpers ----------------------------------------------------------------------

def machine():
    return {'cpu_model': multi_project.cpu_model(), 'usable_cpus': multi_project.usable_cpus()}


def pss_bytes(report):
    """Oximut's own peak from a report's resources, or None.

    The figure is proportional set size on Linux and plain resident size on macOS (where
    there is no Pss); run_record stores it under the name of the matching platform.
    """
    resources = report.get('resources') if isinstance(report, dict) else None
    value = resources.get('peakAggregateRssBytes') if isinstance(resources, dict) else None
    return value if type(value) is int and value > 0 else None


def run_record(row, outcomes, outcome_sha256, report, platform=None):
    """The stored form of one measured run."""
    sampled = pss_bytes(report) if report is not None else None
    macos = platform == 'macos-arm64'
    return {'wall_seconds': row['wall_seconds'], 'cpu_seconds': row['cpu_seconds'],
            'memory_rss_bytes': row['peak_aggregate_rss_bytes'],
            # Oximut's own report peak: Pss on Linux, plain resident size on macOS.
            'memory_pss_bytes': None if macos else sampled,
            'memory_oximut_rss_bytes': sampled if macos else None,
            # macOS only: the summed phys_footprint (Activity Monitor's Memory); reference, not gated.
            'memory_footprint_bytes': row.get('peak_aggregate_footprint_bytes') or None,
            # The harness's own Pss sample of the whole process tree (both tools, same sampler): the
            # like-for-like figure against Stryker, which has no Pss of its own.
            'memory_harness_pss_bytes': row.get('peak_aggregate_pss_bytes') or None,
            'peak_process_count': row.get('peak_process_count'),
            'outcome_sha256': outcome_sha256, 'mutants': len(outcomes) if outcomes is not None else None}


def sampled_bytes(record):
    """Oximut's own peak under its platform's field: Pss on Linux, sampled RSS on macOS."""
    if record['memory_pss_bytes'] is not None:
        return record['memory_pss_bytes']
    return record['memory_oximut_rss_bytes']


def candidate(args, label):
    adapter_dir = getattr(args, f'{label}_adapter_dir')
    return SimpleNamespace(binary=getattr(args, f'{label}_binary'), adapter=adapter_dir / 'm2-runner.mjs',
                           adapter_source_dir=adapter_dir, concurrency=args.workers, oximut_arg=[],
                           diagnostic_unrestricted=False)


def env_for(report, node_bin=None):
    env = {**os.environ, 'CI': 'true', 'NO_COLOR': '1', 'OXIMUT_BENCH_REPORT': str(report)}
    if node_bin is not None:  # Oximut starts `node` from PATH
        env['PATH'] = os.pathsep.join(filter(None, (str(node_bin), env.get('PATH'))))
    return env


def node_bin_for(args, label):
    """StrykerJS is compared with the head, so it runs on the head's Node."""
    return args.base_node_bin if label == 'base' else args.head_node_bin


def node_version(node_bin=None):
    return subprocess.check_output(['node', '--version'], env=env_for('', node_bin), text=True).strip()


def measure_colord(args, name, settings, output):
    """colord-scale: the vendored corpus, both candidates and Stryker, exact workload gates."""
    manifest = real_project.load_manifest(settings['manifest'])
    real_project.verify_inputs(real_project.CORPUS, manifest)
    candidates = {label: candidate(args, label) for label in ('base', 'head')}
    rounds, outcome_maps = [], {}
    for index in range(args.warmups + args.rounds):
        warmup = index < args.warmups
        entry = {'round': index, 'warmup': warmup, 'order': round_order(index, True), 'runs': {}}
        rounds.append(entry)
        for label in entry['order']:
            tool = 'stryker' if label == 'stryker' else 'oximut'
            directory = output / f'{index:02d}-{label}'
            directory.mkdir(parents=True)
            project, report = directory / 'project', directory / 'report.json'
            real_project.prepare(project, manifest, args.workers)
            cmd = real_project.command(tool, candidates.get(label, args), project, report, manifest)
            print(f'{name} round {index}{" (warmup)" if warmup else ""}: {label}', flush=True)
            row = measurement.run_command(cmd, project, directory / 'output.log', settings['timeout'],
                                          .02, 16_777_216,
                                          env_for(report, node_bin_for(args, label)))
            multi_project.save_memory_profile(row, directory, label)
            try:
                row.update(real_project.validate(tool, report, project, row, manifest))
                if tool == 'oximut':
                    unmatched = real_project.parallelism_errors(row, args.workers)
                    if unmatched:
                        raise ValueError('; '.join(unmatched))
                    outcomes = {k: v['outcome'] for k, v in row['mutations'].items()}
                    record = run_record(row, outcomes, row['mutation_identity_outcome_sha256'],
                                        {'resources': row.get('resources')}, args.platform)
                    outcome_maps.setdefault(label, outcomes)
                else:
                    record = run_record(row, None, None, None, args.platform)
            except (OSError, ValueError, TypeError, KeyError) as error:
                shutil.rmtree(project, ignore_errors=True)
                return {'status': 'failed', 'error': f'round {index} {label}: {error}', 'rounds': rounds}
            entry['runs'][label] = record
            print(f"  wall={record['wall_seconds']:.2f}s cpu={record['cpu_seconds']:.2f}s "
                  f"rss={record['memory_rss_bytes'] / 2**20:.0f}MiB sampled={(sampled_bytes(record) or 0) / 2**20:.0f}MiB "
                  f"harness-pss={(record['memory_harness_pss_bytes'] or 0) / 2**20:.0f}MiB "
                  f"footprint={(record['memory_footprint_bytes'] or 0) / 2**20:.0f}MiB",
                  flush=True)
            shutil.rmtree(project, ignore_errors=True)  # bulky and reproducible; reports and logs stay
    return {'status': 'ok', 'error': None, 'rounds': rounds,
            'base_outcomes': outcome_maps.get('base'), 'head_outcomes': outcome_maps.get('head')}


def measure_multi_project(args, name, settings, output):
    """A pinned real project: Oximut's default flags, both candidates, no Stryker."""
    project = multi_project.select_projects(multi_project.load_projects(), [settings['project']])[0]
    checkout = multi_project.fetch_checkout(project, args.work_dir)
    source = multi_project.project_source(project, checkout)
    files = multi_project.resolve_mutate(project, source)
    rounds, outcome_maps = [], {}
    for index in range(args.warmups + args.rounds):
        warmup = index < args.warmups
        entry = {'round': index, 'warmup': warmup, 'order': round_order(index, False), 'runs': {}}
        rounds.append(entry)
        for label in entry['order']:
            directory = output / f'{index:02d}-{label}'
            directory.mkdir(parents=True)
            project_dir, report = directory / 'project', directory / 'report.json'
            multi_project.prepare_run(project, source, project_dir)
            adapter = getattr(args, f'{label}_adapter_dir') / 'm2-runner.mjs'
            cmd = multi_project.tool_command('oximut', getattr(args, f'{label}_binary'), project_dir, files,
                                             args.workers, report) + ['--adapter', str(adapter)]
            print(f'{name} round {index}{" (warmup)" if warmup else ""}: {label}', flush=True)
            row = measurement.run_command(cmd, project_dir, directory / 'output.log', settings['timeout'],
                                          .02, 16_777_216,
                                          env_for(report, node_bin_for(args, label)))
            multi_project.save_memory_profile(row, directory, label)
            try:
                extra = multi_project.analyze('oximut', row, report, project_dir, args.workers)
                unstable = settings.get('unstable_mutants', [])
                raw = extra['outcomes']
                outcomes = rules.mask_unstable(raw, unstable)
                report_json = measurement.read_json(report)
                record = run_record(row, outcomes, m6.digest(outcomes), report_json, args.platform)
                record['admission_pauses'] = extra.get('admission_pauses')
                record['unstable_outcomes'] = {entry['identity']: raw.get(entry['identity']) for entry in unstable}
                first = outcome_maps.setdefault(label, outcomes)
                record['outcome_changes'] = [
                    {'identity': item['identity'], 'first': item['base'], 'now': item['head']}
                    for item in rules.outcome_diff(first, outcomes)['examples']]
            except (multi_project.BenchmarkError, OSError, ValueError, TypeError, KeyError) as error:
                shutil.rmtree(project_dir, ignore_errors=True)
                return {'status': 'failed', 'error': f'round {index} {label}: {error}', 'rounds': rounds}
            entry['runs'][label] = record
            print(f"  wall={record['wall_seconds']:.2f}s cpu={record['cpu_seconds']:.2f}s "
                  f"rss={record['memory_rss_bytes'] / 2**20:.0f}MiB sampled={(sampled_bytes(record) or 0) / 2**20:.0f}MiB "
                  f"mutants={record['mutants']}", flush=True)
            shutil.rmtree(project_dir, ignore_errors=True)
    return {'status': 'ok', 'error': None, 'rounds': rounds,
            'base_outcomes': outcome_maps.get('base'), 'head_outcomes': outcome_maps.get('head')}


MEASURERS = {'colord': measure_colord, 'multi-project': measure_multi_project}


def command_measure(args):
    config = load_config(args.config)
    names = select_workloads(config, args.profile, args.workloads)
    for label in ('base', 'head'):
        binary = getattr(args, f'{label}_binary').resolve()
        adapter = getattr(args, f'{label}_adapter_dir').resolve()
        if not binary.is_file() or not (adapter / 'm2-runner.mjs').is_file():
            sys.exit(f'{label}: build the binary and supply its adapter directory before measuring')
        setattr(args, f'{label}_binary', binary)
        setattr(args, f'{label}_adapter_dir', adapter)
        node_bin = getattr(args, f'{label}_node_bin')
        if node_bin is not None:
            node_bin = node_bin.resolve()
            if not (node_bin / 'node').is_file():
                sys.exit(f'{label}: no node executable in {node_bin}')
            setattr(args, f'{label}_node_bin', node_bin)
    args.platform = args.platform or detect_platform()
    if args.platform not in config.get('platforms', {}):
        sys.exit(f'platform {args.platform!r} has no section in {args.config.name}')
    output = args.output.resolve()
    output.mkdir(parents=True, exist_ok=False)
    plan = {'schemaVersion': SCHEMA_VERSION, 'platform': args.platform,
            'workloads': names, 'base_commit': args.base_commit,
            'head_commit': args.head_commit, 'noise': args.base_commit == args.head_commit,
            'machine': machine(), 'versions': measurement.metadata()['versions'],
            'node': {label: node_version(getattr(args, f'{label}_node_bin')) for label in ('base', 'head')},
            'binary_sha256': {label: measurement.file_hash(getattr(args, f'{label}_binary'))
                              for label in ('base', 'head')}}
    m6.write_json(output / 'plan.json', plan)
    for name in names:
        settings = rules.effective_settings(config, args.platform, name)
        args.workers = settings['workers']
        if args.workers > multi_project.usable_cpus():
            sys.exit(f'{name}: {args.workers} workers exceed the {multi_project.usable_cpus()} usable CPUs')
        args.warmups = settings['warmups']
        args.rounds = args.rounds_override or settings['rounds']
        directory = output / name
        directory.mkdir()
        try:
            record = MEASURERS[settings['kind']](args, name, settings, directory)
        except (multi_project.BenchmarkError, OSError, ValueError, KeyError) as error:
            record = {'status': 'failed', 'error': str(error), 'rounds': []}
        record.update(schemaVersion=SCHEMA_VERSION, workload=name, workers=args.workers,
                      warmups=args.warmups, rounds_requested=args.rounds)
        m6.write_json(output / f'workload-{name}.json', record)
        print(f'{name}: {record["status"]}' + (f' ({record["error"]})' if record['error'] else ''), flush=True)
    return 0


# --- decision ----------------------------------------------------------------------------------

def parse_labels(text):
    """A JSON list of label names (as GitHub's toJSON renders them) or a space-separated list."""
    text = (text or '').strip()
    if not text:
        return []
    if text.startswith('['):
        value = json.loads(text)
        if not isinstance(value, list) or not all(isinstance(item, str) for item in value):
            raise ValueError('labels must be a JSON list of strings')
        return value
    return text.split()


def command_decide(args):
    config = load_config(args.config)
    plan = json.loads((args.measurements / 'plan.json').read_text()) if (args.measurements / 'plan.json').is_file() else {}
    names = plan.get('workloads')
    measurements = {}
    for name in config['workloads']:
        path = args.measurements / f'workload-{name}.json'
        if path.is_file():
            measurements[name] = json.loads(path.read_text())
    platform = args.platform or plan.get('platform')
    try:
        decision = rules.decide(config, measurements, parse_labels(args.labels),
                                expected=names if names is not None else [], platform=platform)
    except ValueError as error:
        sys.exit(str(error))
    markdown = rules.render_markdown(decision, plan)
    m6.write_json(args.measurements / 'decision.json', decision)
    (args.measurements / 'summary.md').write_text(markdown)
    print(markdown)
    if args.summary:
        with open(args.summary, 'a') as stream:
            stream.write(markdown)
    return 0 if decision['passed'] else 1


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = parser.add_subparsers(dest='command', required=True)
    measure = sub.add_parser('measure', help='run the workloads with both candidates')
    measure.add_argument('--config', type=Path, default=CONFIG)
    measure.add_argument('--profile', choices=('pr', 'full', 'all'), default='pr')
    measure.add_argument('--workloads', nargs='*', default=[], help='run exactly these workloads')
    measure.add_argument('--rounds-override', type=int, default=0, help='measured rounds for every workload')
    measure.add_argument('--platform', help='gate platform (default: this host); selects the config\'s platforms section')
    measure.add_argument('--output', type=Path, required=True)
    measure.add_argument('--work-dir', type=Path, default=Path(tempfile.gettempdir()) / 'perf-gate-work')
    for label in ('base', 'head'):
        measure.add_argument(f'--{label}-binary', type=Path, required=True)
        measure.add_argument(f'--{label}-adapter-dir', type=Path, required=True)
        measure.add_argument(f'--{label}-commit', required=True)
        measure.add_argument(f'--{label}-node-bin', type=Path,
                             help=f'directory of the node that runs the {label} (default: the one on PATH)')
    decide = sub.add_parser('decide', help='apply the rules and labels to the measurements')
    decide.add_argument('--config', type=Path, default=CONFIG)
    decide.add_argument('--measurements', type=Path, required=True)
    decide.add_argument('--platform', help='gate platform (default: the one recorded in plan.json)')
    decide.add_argument('--labels', default='', help='JSON list or space-separated pull request labels')
    decide.add_argument('--summary', help='file to append the markdown summary to ($GITHUB_STEP_SUMMARY)')
    args = parser.parse_args(argv)
    if args.command == 'measure':
        args.work_dir = args.work_dir.resolve()
        return command_measure(args)
    return command_decide(args)


if __name__ == '__main__':
    raise SystemExit(main())
