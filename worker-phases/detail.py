import os,json,time,subprocess,sys
from pathlib import Path as P
for case in sys.argv[1:]:
 name,mode,run=case.split('-')
 d=P(name).resolve()
 out=P('results',case).resolve()
 out.mkdir(parents=True)
 args=['target/release/oximut','--root',str(d),'--config',str(d/'vitest.config.ts'),'--report',str(out/'report')]
 args+=['--adapter',str(P('packages/vitest-adapter/m2-runner.mjs').resolve())]
 for src in sorted(d.glob('src/*.ts')):args+=['--source',str(src)]
 if mode=='fresh':args+=['--execution','fresh']
 if mode=='plain':args+=['--no-zygote']
 if mode=='two':args+=['--workers','2']
 env=dict(os.environ,WH_LOG=str(out/'imports'),WH_TEST=str(out/'tests'),OXIMUT_TRACE_TIMELINE=str(out/'trace'))
 if run=='probe':env['WH_ISOLATE']=str(out/'isolated')
 start=time.monotonic()
 with (out/'log').open('w') as stream:
  p=subprocess.run(args,env=env,stdout=stream,stderr=subprocess.STDOUT,timeout=150)
 wall=round(1000*(time.monotonic()-start))
 (out/'meta').write_text(json.dumps([p.returncode,wall,args]))
 print(case,p.returncode,wall,(out/'log').read_text()[-520:],flush=True)
