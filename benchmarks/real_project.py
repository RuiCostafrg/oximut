#!/usr/bin/env python3
"""Pinned upstream corpus, sequential Linux process-tree measurements and exact gates."""
from __future__ import annotations

import argparse
import hashlib
import json
import math
import os
from pathlib import Path
import shutil
import statistics

import m6
import run as measurement

ROOT = Path(__file__).resolve().parents[1]
CORPUS = ROOT / 'benchmarks/real-project/colord'
METRICS = m6.METRICS
# Every workload shares the one vendored corpus (same source, tests and expected-test
# lists); a manifest only chooses the mutation scope. The default keeps every existing
# command, gate and test exactly as it was.
WORKLOADS = {'colord': 'workload.json', 'colord-scale': 'workload-scale.json'}
DEFAULT_WORKLOAD = 'colord'
# Stryker operators a workload manifest excludes unless it declares an Oximut family that maps
# onto them. Oximut has a family for every operator here except `CallExpression` and
# `BitwiseOperator` (new in Stryker 10.3.0), which it does not mirror; the list keeps its
# original order, and a pinned manifest (colord) still measures exactly what it always did.
# Each family maps onto the Stryker operator that makes the same kind of edit, and a family
# a manifest does not declare is excluded too.
STRYKER_ALWAYS_EXCLUDED = [
    'EqualityOperator', 'AssignmentOperator', 'CallExpression', 'ArrayDeclaration',
    'ArrowFunction', 'BlockStatement', 'ConditionalExpression', 'LogicalOperator',
    'MethodExpression', 'ObjectLiteral', 'OptionalChaining', 'StringLiteral',
    'UnaryOperator', 'UpdateOperator', 'BitwiseOperator',
]
STRYKER_FAMILIES = {
    'arithmetic': 'ArithmeticOperator',
    'boolean-literal': 'BooleanLiteral',
    # Stryker's EqualityOperator is both Oximut families: it flips `===`/`!==`/`==`/`!=` and
    # rewrites each comparison twice (`<` to `<=` and to `>=`), which Oximut splits into
    # comparison-boundary (first rewrite) and equality-operator (the rest).
    'comparison-boundary': 'EqualityOperator',
    'equality-operator': 'EqualityOperator',
    'logical-operator': 'LogicalOperator',
    # Oximut's unary-operator also removes `!`, which Stryker counts under BooleanLiteral.
    'unary-operator': 'UnaryOperator',
    'update-operator': 'UpdateOperator',
    'assignment-operator': 'AssignmentOperator',
    # Structural families: same Oximut name, Stryker's operator of that name.
    'string-literal': 'StringLiteral',
    'array-declaration': 'ArrayDeclaration',
    'object-literal': 'ObjectLiteral',
    'conditional-expression': 'ConditionalExpression',
    'block-statement': 'BlockStatement',
    'optional-chaining': 'OptionalChaining',
    'regex': 'Regex',
    'method-expression': 'MethodExpression',
    'arrow-function': 'ArrowFunction',
}


def workload_name(value):
    """argparse type: only a declared workload may be selected."""
    if value not in WORKLOADS:
        raise argparse.ArgumentTypeError(
            f'unknown workload {value!r}; choose from {", ".join(sorted(WORKLOADS))}')
    return value


def manifest_path(name=DEFAULT_WORKLOAD):
    return CORPUS / WORKLOADS[workload_name(name)]


def load_manifest(name=DEFAULT_WORKLOAD):
    """Read a workload manifest; `extends` names a sibling manifest whose keys it overrides."""
    manifest = measurement.read_json(manifest_path(name))
    base = manifest.pop('extends', None)
    if base is not None:
        parent = measurement.read_json(CORPUS / base)
        if 'extends' in parent:
            raise ValueError('workload manifests may extend only a complete manifest')
        manifest = {**parent, **manifest}
    if manifest.get('name') != name:
        raise ValueError(f'manifest {WORKLOADS[name]} does not declare name {name!r}')
    unknown = set(manifest['families']) - STRYKER_FAMILIES.keys()
    if unknown:
        raise ValueError(f'workload declares families Stryker cannot be matched on: {sorted(unknown)}')
    return manifest


# The digest recorded in every row identifies the measured scope. Descriptive keys and the
# sentinel gate are left out so a manifest gaining them keeps the digest retained campaigns
# were qualified against; the manifest files themselves are hashed into run provenance.
WORKLOAD_IDENTITY_EXCLUDED = {'name', 'sentinel', 'extends', 'description', 'scopeNotes'}


def workload_digest(manifest):
    return m6.digest({key: value for key, value in manifest.items()
                      if key not in WORKLOAD_IDENTITY_EXCLUDED})


def stryker_excluded_mutations(manifest):
    kept = {STRYKER_FAMILIES[family] for family in manifest['families']}
    return [operator for operator in STRYKER_ALWAYS_EXCLUDED if operator not in kept] + [
        operator for family, operator in STRYKER_FAMILIES.items()
        if family not in manifest['families'] and operator not in kept
        and operator not in STRYKER_ALWAYS_EXCLUDED]


def manifest_provenance_paths(name=DEFAULT_WORKLOAD):
    """Every manifest file whose bytes decide the chosen workload."""
    paths = [manifest_path(name)]
    base = measurement.read_json(paths[0]).get('extends')
    return paths + ([CORPUS / base] if base is not None else [])


def verify_inputs(project, manifest):
    actual = {p.relative_to(project).as_posix() for folder in ('src', 'tests')
              for p in (project / folder).rglob('*.ts')}
    if actual != set(manifest['upstreamSha256']):
        raise ValueError('upstream source/test file inventory changed')
    for name, expected in {**manifest['upstreamSha256'],
                           **manifest.get('upstreamMetadataSha256', {})}.items():
        if measurement.file_hash(project / name) != expected:
            raise ValueError(f'upstream source/test hash changed: {name}')
    if not set(manifest['mutate']) <= actual:
        raise ValueError('mutation source absent from upstream inventory')


def relative(filename, project):
    path = Path(filename)
    return path.relative_to(project).as_posix() if path.is_absolute() else path.as_posix()


def validate_tests(tool, report, project, manifest):
    if tool == 'vitest':
        identities = [[relative(suite['name'], project), test['fullName']]
                      for suite in report['testResults'] for test in suite['assertionResults']]
    elif tool == 'stryker':
        identities = [[relative(filename, project), test['name']]
                      for filename, suite in report['testFiles'].items() for test in suite['tests']]
    else:
        baseline = report['baseline']
        if baseline['tests']['passed'] != len(manifest['expectedTests']):
            raise ValueError('Oximut baseline count differs from declared upstream tests')
        coverage = baseline.get('coverage') or {}
        if not coverage.get('complete') or coverage.get('reasons'):
            raise ValueError('Oximut baseline test attribution incomplete')
        identities = [[relative(test['file'], project), test['name']]
                      for test in coverage['tests']]
    # From Vitest 5, Stryker reports names joined with ' > ', exactly as Oximut does.
    expected = manifest['expectedTests'] if tool == 'vitest' else manifest['expectedOximutTests']
    if sorted(identities) != sorted(expected):
        raise ValueError(f'{tool} test identities differ from declared upstream tests')
    # Both exact representations are pinned from ordinary Vitest ancestorTitles/title.
    # No fuzzy rewriting of emitted names is permitted.
    return m6.digest(sorted(manifest['expectedTests']))


def validate(tool, report_path, project, row, manifest):
    verify_inputs(project, manifest)
    artifact = m6.artifact(tool, report_path, project, row)
    row.update(artifact)  # Keep parsed scope evidence even when later test gates reject the run.
    report = measurement.read_json(report_path)
    artifact['declared_test_identity_sha256'] = validate_tests(tool, report, project, manifest)
    if tool != 'vitest':
        if any(m['file'] not in manifest['mutate'] for m in artifact['mutations'].values()):
            raise ValueError('mutant outside declared source scope')
        if not artifact['known_killed_sentinel_identity']:
            # Exact production edit the upstream tests directly assert; the manifest names it.
            declared = manifest['sentinel']
            filename = declared['file']
            source = (project / filename).read_text()
            if source.count(declared['original']) < 1:
                raise ValueError('declared sentinel edit is absent from the source')
            sentinel = filename + ':' + hashlib.sha256(
                source.replace(declared['original'], declared['replacement'], 1).encode()).hexdigest()
            if artifact['mutations'].get(sentinel, {}).get('outcome') != 'killed':
                raise ValueError('declared upstream sentinel mutant was not killed')
            artifact['known_killed_sentinel_identity'] = sentinel
    return artifact


def concurrency_arg(value):
    """Accept the range Oximut's --workers accepts, before any campaign starts."""
    number = int(value)
    if not 1 <= number <= 1024:
        raise argparse.ArgumentTypeError('concurrency must be between 1 and 1024')
    return number


def require_matched_concurrency(concurrency, available=None):
    """Oximut caps workers at usable CPUs and Stryker does not, so refuse to mismatch them."""
    available = len(os.sched_getaffinity(0)) if available is None else available
    if concurrency > available:
        raise ValueError(f'concurrency {concurrency} exceeds {available} usable CPUs; '
                         'Oximut would cap its workers while Stryker would not')


def parallelism_errors(row, concurrency):
    """A run that ended up with fewer workers than Stryker is not a matched comparison."""
    if concurrency == 1:
        return []
    resources = row.get('resources')
    if not isinstance(resources, dict):
        return ['missing resources for matched parallelism']
    errors = []
    if resources.get('effectiveWorkers') != concurrency:
        errors.append(f"ran {resources.get('effectiveWorkers')} workers, not the matched {concurrency}")
    if resources.get('admissionPauses') != 0:
        errors.append(f"memory pressure paused admission {resources.get('admissionPauses')} times")
    return errors


def prepare(project, manifest, concurrency=1):
    shutil.copytree(CORPUS, project, ignore=shutil.ignore_patterns(
        'node_modules', '.oximut', '.vitest', '.stryker-tmp*'))
    (project / 'node_modules').symlink_to(ROOT / 'node_modules', target_is_directory=True)
    verify_inputs(project, manifest)
    config = {
        'mutate': manifest['mutate'],
        'files': ['src/**/*.ts', 'tests/**/*.ts', 'vitest.config.ts', 'package.json'],
        'testRunner': 'vitest', 'vitest': {'configFile': 'vitest.config.ts', 'related': False},
        'coverageAnalysis': 'perTest', 'concurrency': concurrency, 'checkers': [],
        'mutator': {'excludedMutations': stryker_excluded_mutations(manifest)},
        'incremental': False, 'reporters': ['json', 'progress'],
        'tempDirName': '.stryker-tmp-real-project', 'cleanTempDir': True,
    }
    (project / 'stryker.config.mjs').write_text(
        'export default { ...' + json.dumps(config) +
        ', jsonReporter: { fileName: process.env.OXIMUT_BENCH_REPORT } };\n')


def command(tool, args, project, report, manifest):
    if tool == 'vitest':
        return ['node', str(ROOT / 'node_modules/vitest/vitest.mjs'), 'run',
                '--config', 'vitest.config.ts', '--reporter=json', f'--outputFile={report}']
    if tool == 'stryker':
        return ['node', str(ROOT / 'node_modules/@stryker-mutator/core/bin/stryker.js'),
                'run', 'stryker.config.mjs']
    # The harness pins persistent execution and test selection explicitly: the
    # before candidate predates the defaults. Only the opt-out replaces a pin.
    extra = getattr(args, 'oximut_arg', [])
    result = [str(args.binary), '--root', str(project), '--config', 'vitest.config.ts',
              '--report', str(report), '--workers', str(getattr(args, 'concurrency', 1)), '--execution', 'persistent',
              *([] if '--no-test-selection' in extra else ['--test-selection']),
              '--no-cache', '--order-seed', '100']
    if args.adapter is not None:
        result.extend(['--adapter', str(args.adapter)])
    for filename in manifest['mutate']:
        result.extend(['--source', filename])
    if not args.diagnostic_unrestricted:
        result.extend(['--mutators', ','.join(manifest['families'])])
    result.extend(extra)
    return result



def execution_inputs(args):
    """Hash actual selected adapter sources; callers assert default-binary pairing."""
    sources = {}
    if args.adapter_source_dir is not None:
        for path in sorted(args.adapter_source_dir.rglob('*')):
            if path.is_file() and not any(part in {'node_modules', '__pycache__', '.git'}
                                          for part in path.relative_to(args.adapter_source_dir).parts):
                sources[path.relative_to(args.adapter_source_dir).as_posix()] = measurement.file_hash(path)
    return {
        'oximut_args': getattr(args, 'oximut_arg', []),
        'binary': str(args.binary),
        'binary_sha256': measurement.file_hash(args.binary) if args.binary.is_file() else None,
        'adapter_override': str(args.adapter) if args.adapter is not None else None,
        'adapter_source_dir': str(args.adapter_source_dir) if args.adapter_source_dir is not None else None,
        'adapter_source_sha256': sources,
        'adapter_pairing': 'explicit override' if args.adapter is not None else
                           'binary default; caller asserts source directory matches compiled candidate',
    }


def compare_rows(rows):
    comparisons, ratios = [], []
    for index in sorted({row['round'] for row in rows}):
        round_rows = [row for row in rows if row['round'] == index]
        group = {row['tool']: row for row in round_rows}
        if not {'vitest', 'oximut', 'stryker'} <= group.keys():
            continue
        ordinary, left, right = (group[k] for k in ('vitest', 'oximut', 'stryker'))
        comparison = m6.compare(left, right)
        comparison['round'] = index
        comparison['declared_families_agree'] = left.get('mutator_families') == right.get('mutator_families')
        comparison['ratio_eligible'] &= comparison['declared_families_agree']
        comparison['ratio_eligible'] &= all(row['success'] for row in group.values())
        identities = {row.get('declared_test_identity_sha256') for row in group.values()}
        comparison['ratio_eligible'] &= len(identities) == 1 and None not in identities
        comparison['ratio_eligible'] &= len(round_rows) == len(group) == 3
        comparison['ratio_eligible'] &= len({row['warmup'] for row in round_rows}) == 1
        comparison['ratio_eligible'] &= all(
            row.get('memory_method') == 'sum-live-smaps_rollup-rss' and not row.get('memory_errors')
            and all(type(row.get(metric)) in (int, float) and math.isfinite(row[metric])
                    and row[metric] > 0 for metric in METRICS)
            for row in (left, right))
        comparisons.append(comparison)
        if comparison['ratio_eligible'] and not ordinary['warmup']:
            ratios.append({'round': index, 'direction': 'stryker/oximut',
                           **{metric: right[metric] / left[metric] for metric in METRICS
                              if left[metric] > 0}})
    return comparisons, ratios


# Extra Oximut arguments may only select execution modes (opt-ins and opt-outs); workload,
# adapter, scope and reporting flags stay owned by the harness and provenance.
MODE_VALUES = {'--isolation': {'fresh-process', 'fresh-thread'}}
MODE_FLAGS = {'--zygote', '--no-zygote', '--zygote-precollect', '--no-zygote-precollect',
              '--rolling-lanes', '--no-rolling-lanes', '--no-test-selection'}


def mode_args_error(values):
    """Return why extra Oximut arguments are not an allowed mode selection."""
    pending = None
    for value in values:
        if pending is not None:
            if value not in MODE_VALUES[pending]:
                return f'unsupported value for {pending}: {value!r}'
            pending = None
        elif value in MODE_FLAGS:
            continue
        elif value in MODE_VALUES:
            pending = value
        elif '=' in value and value.split('=', 1)[0] in MODE_VALUES:
            flag, choice = value.split('=', 1)
            if choice not in MODE_VALUES[flag]:
                return f'unsupported value for {flag}: {choice!r}'
        else:
            return f'only {", ".join(sorted([*MODE_VALUES, *MODE_FLAGS]))} may be passed as extra Oximut arguments: {value!r}'
    return f'missing value for {pending}' if pending is not None else None


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--workload', type=workload_name, default=DEFAULT_WORKLOAD,
                        help='Mutation scope manifest on the vendored colord corpus: '
                             + ', '.join(sorted(WORKLOADS)))
    parser.add_argument('--oximut-arg', action='append', default=[])
    parser.add_argument('--concurrency', type=concurrency_arg, default=1,
                        help='Matched parallelism: Stryker concurrency and Oximut --workers (1-1024, at most the usable CPUs)')
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--binary', type=Path, default=ROOT / 'target/release/oximut')
    parser.add_argument('--adapter', type=Path,
                        help='Explicit adapter entrypoint; omitted uses the binary matching default')
    parser.add_argument('--adapter-source-dir', type=Path,
                        help='Full matching adapter package directory to hash; defaults to override parent')
    parser.add_argument('--tools', choices=['vitest', 'oximut', 'stryker'], nargs='+',
                        default=['vitest', 'oximut', 'stryker'])
    parser.add_argument('--warmups', type=int, default=1)
    parser.add_argument('--repetitions', type=int, default=5)
    parser.add_argument('--timeout', type=float, default=600)
    parser.add_argument('--defer-ratios', action='store_true',
                        help='Retain gates/raw evidence; orchestration publishes ratios after all rounds qualify')
    parser.add_argument('--diagnostic-unrestricted', action='store_true',
                        help='Oximut full operator set; mismatches remain ineligible for ratios')
    args = parser.parse_args(argv)
    if (error := mode_args_error(args.oximut_arg)) is not None:
        parser.error(f'--oximut-arg: {error}')
    if args.warmups < 0 or args.repetitions < 0 or args.warmups + args.repetitions < 1:
        parser.error('require nonnegative warmups/repetitions and at least one round')
    if not math.isfinite(args.timeout) or args.timeout <= 0:
        parser.error('--timeout must be positive and finite')
    if len(set(args.tools)) != len(args.tools):
        parser.error('--tools must not repeat a tool')
    args.binary = args.binary.resolve()
    if args.adapter is not None:
        args.adapter = args.adapter.resolve()
        if not args.adapter.is_file():
            parser.error('--adapter must name an existing entrypoint')
        if args.adapter_source_dir is None:
            args.adapter_source_dir = args.adapter.parent
    if args.adapter_source_dir is not None:
        args.adapter_source_dir = args.adapter_source_dir.resolve()
        if not (args.adapter_source_dir / 'm2-runner.mjs').is_file():
            parser.error('--adapter-source-dir must contain the matching m2-runner.mjs')
        if args.adapter is not None and not args.adapter.is_relative_to(args.adapter_source_dir):
            parser.error('--adapter must be inside --adapter-source-dir')
    if 'oximut' in args.tools and args.adapter_source_dir is None:
        parser.error('provide --adapter or --adapter-source-dir to record matching adapter provenance')
    try:
        require_matched_concurrency(args.concurrency)
    except ValueError as error:
        parser.error(str(error))
    output = args.output.resolve()
    output.mkdir(parents=True, exist_ok=False)
    (output / '.gitignore').write_text('*/project/\n')
    manifest = load_manifest(args.workload)
    verify_inputs(CORPUS, manifest)
    meta = measurement.metadata()
    if (meta['versions']['node'] != 'v26.15.1' or meta['versions']['vitest'] != '5.1.2'
            or meta['versions']['@stryker-mutator/core'] != '10.3.0'
            or meta['versions']['@stryker-mutator/vitest-runner'] != '10.3.0'):
        raise ValueError('pinned Node/Vitest/Stryker toolchain required')
    meta.update(execution_inputs=execution_inputs(args), workload=manifest, workload_name=args.workload, diagnostic_unrestricted=args.diagnostic_unrestricted,
                concurrency=args.concurrency,
                binary_sha256=measurement.file_hash(args.binary) if args.binary.exists() else None,
                harness_sha256={str(path.relative_to(ROOT)): measurement.file_hash(path)
                                for path in [Path(__file__), Path(m6.__file__), Path(measurement.__file__),
                                             CORPUS / 'vitest.config.ts', CORPUS / 'package.json',
                                             *manifest_provenance_paths(args.workload)]},
                policy='Clean private copies; no cache; sequential tools, alternating order. '
                       'RSS is sampled aggregate smaps_rollup, CPU is process-tree wait4 rusage. '
                       'All raw artifacts/projects retained. Ratios require all tests and exact full '
                       'edited-source identities/outcomes; no overlap normalization. '
                       'Clean performance only; this harness makes no cache validation claim.')
    m6.write_json(output / 'metadata.json', meta)
    rows = []
    with (output / 'measurements.jsonl').open('w') as stream:
        for index in range(args.warmups + args.repetitions):
            tools = args.tools if index % 2 == 0 else list(reversed(args.tools))
            for tool in tools:
                directory = output / f'{index:02d}-{tool}'
                directory.mkdir()
                project, report = directory / 'project', directory / 'report.json'
                prepare(project, manifest, getattr(args, 'concurrency', 1))
                m6.write_json(directory / 'project-inputs.json', {
                    'sha256': {str(path.relative_to(project)): measurement.file_hash(path)
                               for path in project.rglob('*') if path.is_file()
                               and 'node_modules' not in path.relative_to(project).parts},
                    'harnessConfig': {name: (project / name).read_text() for name in
                                      ('vitest.config.ts', 'stryker.config.mjs', 'package.json')},
                    'sourceContent': 'Unmodified vendored files identified by workload upstreamSha256; '
                                     'full private project retained locally and in CI artifacts.',
                })
                env = {**os.environ, 'CI': 'true', 'NO_COLOR': '1',
                       'OXIMUT_BENCH_REPORT': str(report)}
                cmd = command(tool, args, project, report, manifest)
                inputs = execution_inputs(args)
                print(f'round {index}: {tool}', flush=True)
                row = measurement.run_command(cmd, project, directory / 'output.log',
                                              args.timeout, .02, 16_777_216, env)
                row.update(execution_inputs=inputs, tool=tool, round=index, warmup=index < args.warmups,
                           report_file=str(report), workload_sha256=workload_digest(manifest),
                           mutator_families=(['unrestricted'] if tool == 'oximut'
                                             and args.diagnostic_unrestricted else manifest['families']))
                try:
                    if execution_inputs(args) != inputs:
                        raise ValueError('binary or adapter sources changed during measured command')
                    row.update(validate(tool, report, project, row, manifest))
                    if tool == 'oximut':
                        unmatched = parallelism_errors(row, getattr(args, 'concurrency', 1))
                        if unmatched:
                            raise ValueError('; '.join(unmatched))
                    row['success'] = True
                except (OSError, ValueError, TypeError, KeyError) as error:
                    row.update(success=False, validation_error=str(error))
                rows.append(row)
                stream.write(json.dumps(row, sort_keys=True) + '\n')
                stream.flush()
                print(f"  success={row['success']} wall={row['wall_seconds']:.3f}s "
                      f"cpu={row['cpu_seconds']:.3f}s rss={row['peak_aggregate_rss_bytes']}", flush=True)
    comparisons, ratios = compare_rows(rows)
    passed = (all(row['success'] for row in rows) and bool(comparisons)
              and all(item['ratio_eligible'] for item in comparisons))
    # Passing rounds of a failed campaign are not a qualified sample.
    if args.defer_ratios or not passed:
        ratios = []
    m6.write_json(output / 'comparisons.json', comparisons)
    groups = []
    for tool in args.tools:
        measured = [row for row in rows if row['tool'] == tool and not row['warmup']]
        groups.append({'tool': tool, 'runs': len(measured),
                       'successes': sum(row['success'] for row in measured),
                       'raw_medians': {metric: (statistics.median(row[metric] for row in measured)
                                               if measured else None)
                                       for metric in METRICS}})
    m6.write_json(output / 'summary.json', {'correctness_gate': passed, 'groups': groups, 'concurrency': args.concurrency,
                                          'workload': args.workload,
                                          'ratios': ratios, 'raw_measurement_count': len(rows)})
    print(f'Exact comparison gate: {passed}; {output}', flush=True)
    return 0 if passed else 1


if __name__ == '__main__':
    raise SystemExit(main())
