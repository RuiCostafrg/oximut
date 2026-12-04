"""Temporary diagnostic (never merged): one untraced and one traced run per project."""
import json
import os
import resource
import subprocess
import sys
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'benchmarks'))
import multi_project as m  # noqa: E402

OUT = Path(os.environ['DIAG_OUT']).resolve()
OUT.mkdir(parents=True, exist_ok=True)

projects = m.select_projects(m.load_projects(), os.environ['DIAG_PROJECTS'].split())
for project in projects:
    source = m.project_source(project, m.fetch_checkout(project))
    files = m.resolve_mutate(project, source)
    # Warm-up (page cache), then untraced, then traced.
    for label in ('warmup', 'plain', 'traced'):
        name = f"{project['name']}-{label}"
        project_dir = OUT.parent / 'diag-project' / name
        m.prepare_run(project, source, project_dir)
        command = m.tool_command('oximut', Path(os.environ['DIAG_BINARY']), project_dir, files, 2,
                                 OUT / f'{name}.json')
        env = {**os.environ, 'CI': 'true', 'NO_COLOR': '1'}
        if label == 'traced':
            env['OXIMUT_TRACE_TIMELINE'] = str(OUT / f'trace-{project["name"]}')
        before = resource.getrusage(resource.RUSAGE_CHILDREN)
        started = time.monotonic()
        with (OUT / f'{name}.log').open('wb') as log:
            code = subprocess.run(command, cwd=project_dir, env=env, stdout=log,
                                  stderr=subprocess.STDOUT).returncode
        wall = time.monotonic() - started
        after = resource.getrusage(resource.RUSAGE_CHILDREN)
        try:
            report = json.loads((OUT / f'{name}.json').read_text())
            summary, phase = report.get('summary'), report.get('resources', {}).get('phaseWallMs')
        except (OSError, ValueError) as error:
            summary, phase = str(error), None
        print(f'RESULT {name} exit={code} wall={wall:.2f} user={after.ru_utime - before.ru_utime:.2f} '
              f'sys={after.ru_stime - before.ru_stime:.2f} phase={json.dumps(phase)} '
              f'summary={json.dumps(summary)}', flush=True)
        if label == 'traced':
            subprocess.run([sys.executable, str(ROOT / 'diag' / 'lanes.py'),
                            str(OUT / f'trace-{project["name"]}')], check=False)
            sys.stdout.flush()
            subprocess.run([sys.executable, str(ROOT / 'diag' / 'jobs.py'),
                            str(OUT / f'trace-{project["name"]}')], check=False)
            sys.stdout.flush()
