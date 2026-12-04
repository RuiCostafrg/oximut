"""Temporary diagnostics: Oximut variants on one runner, with a per-process sampler. Never merged.

DIAG_PROJECTS  space-separated project names
DIAG_VARIANTS  JSON {name: {"args": [...], "env": {...}, "trace": bool, "vmmap": bool}}
DIAG_ROUNDS    rounds per variant (alternated)
"""
import ctypes, hashlib, json, math, os, re, statistics, subprocess, sys, time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'benchmarks'))
sys.path.insert(0, str(ROOT / 'benchmarks' / 'profiling'))
import multi_project as m  # noqa: E402
import memory_attribution as attribution  # noqa: E402
import zygote_timeline  # noqa: E402
import darwin_process  # noqa: E402
import run as measurement  # noqa: E402

DARWIN = sys.platform == 'darwin'
OUT = Path(os.environ['DIAG_OUT']).resolve()
OUT.mkdir(parents=True, exist_ok=True)
MIB = 1 << 20


class RusageV2(ctypes.Structure):
    _fields_ = [('uuid', ctypes.c_uint8 * 16)] + [(n, ctypes.c_uint64) for n in (
        'user', 'system', 'pkg_wkups', 'int_wkups', 'pageins', 'wired', 'resident', 'footprint',
        'start', 'exit', 'child_user', 'child_system', 'child_pkg', 'child_int', 'child_pageins',
        'child_elapsed', 'read', 'written')]


class Timebase(ctypes.Structure):
    _fields_ = [('numer', ctypes.c_uint32), ('denom', ctypes.c_uint32)]


if DARWIN:
    LIB = ctypes.CDLL('/usr/lib/libproc.dylib')
    LIBC = ctypes.CDLL('/usr/lib/libSystem.dylib')
    LIB.proc_pid_rusage.argtypes = [ctypes.c_int, ctypes.c_int, ctypes.c_void_p]
    base = Timebase()
    ctypes.CDLL('/usr/lib/libSystem.dylib').mach_timebase_info(ctypes.byref(base))
    TICK = base.numer / base.denom / 1e9


def probe(pid):
    """(rss, footprint_or_pss, cpu_seconds) of one process, or None."""
    if DARWIN:
        info = RusageV2()
        if LIB.proc_pid_rusage(pid, 2, ctypes.byref(info)) != 0:
            return None
        return info.resident, info.footprint, (info.user + info.system) * TICK
    try:
        rollup = Path(f'/proc/{pid}/smaps_rollup').read_text()
        fields = measurement.parse_rollup_fields(rollup)
        stat = Path(f'/proc/{pid}/stat').read_text().rsplit(')', 1)[1].split()
        return (measurement.parse_rollup_rss(rollup), fields.get('Pss', 0),
                (int(stat[11]) + int(stat[12])) / 100)
    except (OSError, ValueError):
        return None


def describe(pid):
    """(cmdline, is_template), without starting a process: `ps` per new PID perturbed the run."""
    if DARWIN:
        mib = (ctypes.c_int * 3)(1, 49, pid)  # CTL_KERN, KERN_PROCARGS2
        size = ctypes.c_size_t(1 << 20)
        buffer = ctypes.create_string_buffer(1 << 20)
        if LIBC.sysctl(mib, 3, buffer, ctypes.byref(size), None, 0) != 0:
            return '', False
        raw = buffer.raw[:size.value]
        argc = int.from_bytes(raw[:4], 'little')
        rest = raw[4:].split(b'\0', 1)[1].lstrip(b'\0').split(b'\0')
        cmdline = b' '.join(rest[:argc]).decode(errors='replace')
        return cmdline[:2000], any(item.startswith(b'OXIMUT_ZYGOTE_TEMPLATE=') for item in rest[argc:])
    return measurement.read_cmdline(pid), measurement.has_environment(pid, b'OXIMUT_ZYGOTE_TEMPLATE=')


def mappings(pid):
    """Linux: resident KiB of one process by kind of mapping."""
    out = {}
    try:
        text = Path(f'/proc/{pid}/smaps').read_text()
    except OSError:
        return out
    kind = None
    for line in text.splitlines():
        head = re.match(r'^[0-9a-f]+-[0-9a-f]+ (\S+) \S+ \S+ \S+\s*(.*)$', line)
        if head:
            perms, name = head.groups()
            base = name.rsplit('/', 1)[-1]
            if not name:
                kind = 'anon-x' if 'x' in perms else 'anon'
            elif name.startswith('['):
                kind = name
            elif base == 'node':
                kind = 'node-binary'
            elif base.endswith('.node'):
                kind = 'addon:' + base
            elif '.so' in base:
                kind = 'lib'
            else:
                kind = 'file:' + base
        elif line.startswith(('Rss:', 'Private_Dirty:')) and kind:
            key, value = line.split()[0][:-1], int(line.split()[1])
            if value:
                row = out.setdefault(kind, {'Rss': 0, 'Private_Dirty': 0})
                row[key] += value
    return out


def sample_run(command, cwd, env, log_path, vmmap_dir=None, deep=False):
    started = time.monotonic()
    log = log_path.open('wb')
    proc = subprocess.Popen(command, cwd=cwd, env=env, stdout=log, stderr=subprocess.STDOUT,
                            start_new_session=True)
    known, seen, timeline, cpu = {}, {}, [], {}
    peak = {'rss': (0, None), 'second': (0, None)}
    vmmapped = False
    maps, maps_at = {}, 0
    while True:
        pid, status, usage = os.wait4(proc.pid, os.WNOHANG)
        if pid:
            break
        snapshot = darwin_process.process_snapshot() if DARWIN else measurement.process_snapshot()
        tree = measurement.process_tree(snapshot, proc.pid, known, os.getpid())
        procs = []
        for child, stat in tree.items():
            if stat['state'] == 'Z':
                continue
            reading = probe(child)
            if reading is None:
                continue
            key = (child, stat['starttime'])
            if key not in seen:
                seen[key] = describe(child)
            cmdline, template = seen[key]
            procs.append({'pid': child, 'ppid': stat['ppid'], 'comm': stat['comm'], 'cmdline': cmdline,
                          'zygote_template': template, 'rss_bytes': reading[0], 'second_bytes': reading[1]})
            cpu[key] = (reading[2], stat['ppid'])
        now = time.monotonic() - started
        for name, field in (('rss', 'rss_bytes'), ('second', 'second_bytes')):
            total = sum(p[field] for p in procs)
            if total > peak[name][0]:
                peak[name] = (total, {'t': now, 'processes': procs})
        timeline.append({'t': now, 'processes': procs})
        if deep and not DARWIN and now - maps_at > 0.5 and sum(p['rss_bytes'] for p in procs) >= peak['rss'][0]:
            maps_at = now
            roles = attribution.classify(procs, {p['ppid'] for p in procs}, 'oximut')
            maps = {f"{roles[p['pid']]}:{p['pid']}": mappings(p['pid']) for p in procs}
            maps['t'] = now
        if vmmap_dir and not vmmapped and now > 8 and len(procs) >= 7:
            vmmapped = True
            roles = attribution.classify(procs, {p['ppid'] for p in procs}, 'oximut')
            vmmap_dir.mkdir(exist_ok=True)
            done = set()
            for p in sorted(procs, key=lambda p: -p['rss_bytes']):
                role = roles[p['pid']]
                if role in done:
                    continue
                done.add(role)
                text = subprocess.run(['vmmap', '-summary', str(p['pid'])], capture_output=True,
                                      text=True, errors='replace', timeout=60)
                (vmmap_dir / f'{role}.txt').write_text(p['cmdline'] + '\n' + text.stdout + text.stderr)
        time.sleep(.05)
    wall = time.monotonic() - started
    log.close()
    parents = {p['ppid'] for entry in timeline for p in entry['processes']}
    # Roles over every process ever seen, for CPU attribution.
    everyone = {}
    for entry in timeline:
        for p in entry['processes']:
            everyone.setdefault(p['pid'], p)
    roles = attribution.classify(list(everyone.values()), parents, 'oximut')
    cpu_by_role, count_by_role = {}, {}
    for (child, _), (seconds, _ppid) in cpu.items():
        role = roles.get(child, 'other')
        cpu_by_role[role] = cpu_by_role.get(role, 0) + seconds
        count_by_role[role] = count_by_role.get(role, 0) + 1
    result = {'exit': os.waitstatus_to_exitcode(status), 'wall': wall,
              'cpu': usage.ru_utime + usage.ru_stime, 'sys': usage.ru_stime,
              'minflt': usage.ru_minflt, 'majflt': usage.ru_majflt,
              'nvcsw': usage.ru_nvcsw, 'nivcsw': usage.ru_nivcsw,
              'cpu_by_role_sampled': {k: round(v, 2) for k, v in sorted(cpu_by_role.items())},
              'processes_by_role': count_by_role}
    for name in ('rss', 'second'):
        total, at = peak[name]
        procs = at['processes'] if at else []
        peak_roles = attribution.classify(procs, parents, 'oximut')
        split = {}
        for p in procs:
            role = peak_roles[p['pid']]
            row = split.setdefault(role, {'n': 0, 'rss': 0, 'second': 0})
            row['n'] += 1
            row['rss'] += p['rss_bytes'] / MIB
            row['second'] += p['second_bytes'] / MIB
        result[f'peak_{name}'] = {'total_mib': total / MIB, 't': at['t'] if at else None,
                                  'split': {k: {kk: round(vv) for kk, vv in v.items()} for k, v in split.items()}}
    result['maps_near_peak'] = maps
    return result


def outcome_sha(report_path, project_dir):
    report = json.loads(report_path.read_text())
    outcomes = m.oximut_outcomes(report, project_dir)
    return hashlib.sha256(json.dumps(sorted(outcomes.items())).encode()).hexdigest()[:16], len(outcomes)


def trace_counts(directory):
    builds, spawns, retired, zygotes = [], {}, 0, 0
    for path in sorted(directory.glob('*.jsonl')):
        for line in path.read_text().splitlines():
            try:
                event = json.loads(line)
            except ValueError:
                continue
            name = event.get('event')
            if name == 'template_build_begin':
                builds.append(event.get('key'))
            elif name == 'spawn_requested':
                key = 'templated' if event.get('templated') else 'general'
                spawns[key] = spawns.get(key, 0) + 1
            elif name == 'zygote_retired':
                retired += 1
            elif name == 'zygote_start':
                zygotes += 1
    return {'template_builds': len(builds), 'template_keys': len(set(builds)), 'spawns': spawns,
            'zygote_retired': retired, 'zygote_starts_incl_templates': zygotes}


def main():
    projects = m.select_projects(m.load_projects(), os.environ['DIAG_PROJECTS'].split())
    variants = json.loads(os.environ['DIAG_VARIANTS'])
    rounds = int(os.environ.get('DIAG_ROUNDS', '1'))
    results = []
    for project in projects:
        source = m.project_source(project, m.fetch_checkout(project))
        files = m.resolve_mutate(project, source)
        for index in range(rounds):
            order = list(variants.items())
            if index % 2:
                order.reverse()
            for name, variant in order:
                if index and (variant.get('trace') or variant.get('vmmap') or variant.get('controller')):
                    continue
                label = f"{project['name']}-{name}-{index}"
                project_dir = OUT.parent / 'diag-project' / label
                m.prepare_run(project, source, project_dir)
                binary = Path(os.environ[variant.get('binary', 'DIAG_BINARY')])
                command = m.tool_command('oximut', binary, project_dir, files,
                                         variant.get('workers', int(os.environ.get('DIAG_WORKERS', 2))), OUT / f'{label}.json')
                command += variant.get('args', [])
                env = {**os.environ, 'CI': 'true', 'NO_COLOR': '1', **variant.get('env', {})}
                if variant.get('trace'):
                    env['OXIMUT_TRACE_TIMELINE'] = str(OUT / f'trace-{label}')
                if variant.get('controller'):
                    env['OXIMUT_DIAG_CONTROLLER'] = str(OUT / f'ctl-{label}')
                result = sample_run(command, project_dir, env, OUT / f'{label}.log',
                                    OUT / f'vmmap-{label}' if variant.get("vmmap") else None,
                                    deep=bool(variant.get('controller')))
                try:
                    report = json.loads((OUT / f'{label}.json').read_text())
                    result['summary'] = report['summary']
                    result['phase'] = report['resources'].get('phaseWallMs')
                    result['outcome_sha'] = outcome_sha(OUT / f'{label}.json', project_dir)
                except Exception as error:
                    result['error'] = str(error)
                if variant.get('trace'):
                    result['trace_counts'] = trace_counts(OUT / f'trace-{label}')
                    try:
                        analysis = zygote_timeline.analyze(OUT / f'trace-{label}')
                        (OUT / f'{label}-timeline.json').write_text(json.dumps(analysis, indent=1))
                        keep = ('per_mutant_ms', 'precollect_per_mutant_ms', 'controller_event_loop',
                                'lane_occupancy', 'rolling', 'scheduler_ms', 'mutation_phase', 'startup_ms')
                        print('TIMELINE', label, json.dumps({k: analysis.get(k) for k in keep}), flush=True)
                    except Exception as error:
                        print('TIMELINE failed', error)
                results.append({'project': project['name'], 'variant': name, 'round': index,
                                'traced': bool(variant.get('trace') or variant.get('controller')), **result})
                print('RESULT', label, json.dumps({k: v for k, v in result.items()
                      if k not in ('summary', 'maps_near_peak', 'phase')}), flush=True)
                if result.get('maps_near_peak'):
                    print('MAPS', label, json.dumps(result['maps_near_peak']), flush=True)
                (OUT / 'results.json').write_text(json.dumps(results, indent=1))
    print('\nproject variant | wall | cpu | peak rss | peak second(footprint/pss) | outcomes')
    for project in projects:
        for name in variants:
            rows = [r for r in results if r['project'] == project['name'] and r['variant'] == name]
            if not rows:
                continue
            print(project['name'], name, '|', round(statistics.median(r['wall'] for r in rows), 1), '|',
                  round(statistics.median(r['cpu'] for r in rows), 1), '|',
                  round(statistics.median(r['peak_rss']['total_mib'] for r in rows)), '|',
                  round(statistics.median(r['peak_second']['total_mib'] for r in rows)), '|',
                  sorted({str(r.get('outcome_sha', r.get('error'))) for r in rows}))

    paired(results, list(variants))
    for path in sorted(OUT.glob('ctl-*.jsonl')):
        rows = [json.loads(line) for line in path.read_text().splitlines()]
        if len(rows) > 4:
            print('CTL', path.name, json.dumps([rows[int(i * (len(rows) - 1) / 6)] for i in range(7)]))


def paired(results, names):
    import random
    base = names[0]
    if 'mid' in names and 'new' in names:
        compare(results, 'mid', ['new'])
    compare(results, base, names[1:])


def compare(results, base, names):
    import random
    names = [base, *names]
    timed = [r for r in results if r['variant'] in names and 'outcome_sha' in r and not r['traced']]
    print('\npaired variant/%s: geometric mean ratio [95%% bootstrap]' % base)
    for project in sorted({r['project'] for r in timed}) + ['ALL']:
        for name in names[1:]:
            row = {}
            for metric, get in (('wall', lambda r: r['wall']), ('cpu', lambda r: r['cpu']),
                                ('rss', lambda r: r['peak_rss']['total_mib']),
                                ('second', lambda r: r['peak_second']['total_mib'])):
                index = {(r['project'], r['round'], r['variant']): get(r) for r in timed}
                logs = [math.log(v / index[(p, i, base)]) for (p, i, n), v in index.items()
                        if n == name and (project in (p, 'ALL')) and (p, i, base) in index]
                if not logs:
                    continue
                rng = random.Random(1)
                boot = sorted(sum(rng.choices(logs, k=len(logs))) / len(logs) for _ in range(5000))
                row[metric] = '%.3f [%.3f, %.3f]' % (math.exp(sum(logs) / len(logs)),
                                                     math.exp(boot[125]), math.exp(boot[4874]))
            if row:
                print(project, name, 'n=%d' % len(logs), json.dumps(row))


main()
