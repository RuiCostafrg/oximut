"""Temporary diagnostics (never merged): traced Oximut runs plus a light CPU sampler.

DIAG_PROJECTS  space-separated project names
DIAG_WORKERS   space-separated worker counts
DIAG_VARIANTS  JSON {name: {"binary": env var name, "args": [...], "env": {...}}}
DIAG_ROUNDS    rounds per variant (order alternates)
DIAG_TRACE     "1": trace round 0 of every cell
"""
import json, os, subprocess, sys, time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'benchmarks'))
import multi_project as m  # noqa: E402

OUT = Path(os.environ['DIAG_OUT']).resolve()
OUT.mkdir(parents=True, exist_ok=True)
TICK = os.sysconf('SC_CLK_TCK')


def system_cpu():
    if sys.platform == 'darwin':
        return {'busy': 0, 'idle': 0, 'steal': 0}
    fields = [int(v) for v in Path('/proc/stat').read_text().split('\n', 1)[0].split()[1:]]
    # user nice system idle iowait irq softirq steal
    return {'busy': sum(fields[i] for i in (0, 1, 2, 5, 6)) / TICK, 'idle': (fields[3] + fields[4]) / TICK,
            'steal': fields[7] / TICK}


def tree(root):
    table = {}
    for entry in os.listdir('/proc'):
        if not entry.isdigit():
            continue
        try:
            raw = Path(f'/proc/{entry}/stat').read_text()
        except OSError:
            continue
        rest = raw.rsplit(')', 1)[1].split()
        table[int(entry)] = (int(rest[1]), rest)
    members = {root}
    grew = True
    while grew:
        grew = False
        for pid, (ppid, _) in table.items():
            if ppid in members and pid not in members:
                members.add(pid)
                grew = True
    return {pid: table[pid] for pid in members if pid in table}


def sample_run(command, cwd, env, log_path, samples_path, sample):
    started = time.monotonic()
    log = log_path.open('wb')
    proc = subprocess.Popen(command, cwd=cwd, env=env, stdout=log, stderr=subprocess.STDOUT)
    out = samples_path.open('w') if sample else None
    names = {}
    before = system_cpu()
    while True:
        pid, status, usage = os.wait4(proc.pid, os.WNOHANG)
        if pid:
            break
        if out:
            procs = []
            for child, (ppid, rest) in tree(proc.pid).items():
                if child not in names:
                    try:
                        names[child] = Path(f'/proc/{child}/cmdline').read_bytes().replace(b'\0', b' ').decode(errors='replace')[:300]
                    except OSError:
                        names[child] = ''
                    out.write(json.dumps({'pid': child, 'ppid': ppid, 'cmdline': names[child]}) + '\n')
                # utime stime cutime cstime, state, num_threads
                procs.append([child, ppid, *(int(rest[i]) / TICK for i in (11, 12, 13, 14)), rest[0]])
            out.write(json.dumps({'t': time.time() * 1000, 'sys': system_cpu(), 'p': procs}) + '\n')
        time.sleep(.1 if out else .02)
    wall = time.monotonic() - started
    after = system_cpu()
    log.close()
    if out:
        out.close()
    return {'exit': os.waitstatus_to_exitcode(status), 'wall': wall, 'cpu': usage.ru_utime + usage.ru_stime,
            'system_busy': after['busy'] - before['busy'], 'system_steal': after['steal'] - before['steal'],
            'started': time.time() - wall}


def outcome_sha(report):
    import hashlib
    rows = sorted((x['id'], x['outcome']) for x in report['mutants'])
    return hashlib.sha256(json.dumps(rows).encode()).hexdigest()


def main():
    plan = json.loads(os.environ['DIAG_PLAN'])[sys.platform]
    variants = json.loads(os.environ['DIAG_VARIANTS'])
    trace = os.environ.get('DIAG_TRACE') == '1' and sys.platform == 'linux'
    results = []
    for entry in plan:
        project = m.select_projects(m.load_projects(), [entry['project']])[0]
        rounds = entry['rounds']
        source = m.project_source(project, m.fetch_checkout(project))
        files = m.resolve_mutate(project, source)
        for workers in entry['workers']:
            for index in range(rounds):
                order = list(variants.items())
                if index % 2:
                    order.reverse()
                for name, variant in order:
                    label = f"{project['name']}-w{workers}-{name}-{index}"
                    project_dir = OUT.parent / 'diag-project' / label
                    m.prepare_run(project, source, project_dir)
                    binary = Path(os.environ[variant.get('binary', 'DIAG_BINARY')])
                    command = m.tool_command('oximut', binary, project_dir, files, workers, OUT / f'{label}.json')
                    command += variant.get('args', [])
                    env = {**os.environ, 'CI': 'true', 'NO_COLOR': '1', **variant.get('env', {})}
                    traced = trace and index == 0
                    if traced:
                        env['OXIMUT_TRACE_TIMELINE'] = str(OUT / f'trace-{label}')
                    result = sample_run(command, project_dir, env, OUT / f'{label}.log',
                                        OUT / f'{label}-samples.jsonl', traced)
                    try:
                        report = json.loads((OUT / f'{label}.json').read_text())
                        result.update(summary=report['summary'], sha=outcome_sha(report),
                                      phase=report['resources'].get('phaseWallMs'))
                    except Exception as error:
                        result['error'] = str(error)
                    results.append({'project': project['name'], 'workers': workers, 'variant': name,
                                    'round': index, 'traced': traced, **result})
                    print('RESULT', label, json.dumps({k: v for k, v in result.items() if k not in ('summary', 'phase')}),
                          (result.get('summary') or {}).get('timeout'), flush=True)
                    (OUT / 'results.json').write_text(json.dumps(results, indent=1))


main()
