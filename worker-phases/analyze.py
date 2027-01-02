from pathlib import Path as P
import json,statistics as s,collections,csv
read=lambda p:json.loads(p.read_text())
key=lambda r:{m['id']:(m['outcome'],m['tests'],m['selection'],m['errors']) for m in r['mutants']}
out=[]
for p in sorted(P('results').glob('*')):
 if not (p/'meta').exists():continue
 case,mode,num=p.name.split('-')
 if num.startswith('p') or p.name=='m1-default-d1':continue
 ref=read(P('results',case+'-default-1','report'))
 r=read(p/'report')
 rc,wall,_=read(p/'meta')
 assert rc==1 and r['summary']==ref['summary'] and r['summary']['complete'] and r['baseline']['outcome']=='passed' and key(ref)==key(r),p
 summary=r['summary']
 counts=[summary[k] for k in ('total','killed','survived','noCoverage')]
 assert counts==([16,14,1,1] if case=='stateful' else [9,6,1,2]),p
 resources=r['resources']
 print(p.name,next(line for line in (p/'log').read_text().splitlines() if 'Diagnostic: workers=' in line),
       'configured/effective/maxActive',*[resources[k] for k in ('configuredWorkers','effectiveWorkers','maxActiveJobs')],
       'total/killed/survived/uncovered',*counts)
 ids={k for k,v in key(r).items() if v[1] and v[2]['selectedTests']}
 ev=[json.loads(l) for f in (p/'trace').glob('*') for l in f.read_text().splitlines()]
 get=lambda n:[e for e in ev if e['event']==n]
 forks={e['workerPid']:e['mutant'] for e in get('forked')}
 assert len(forks)==len(ids)==len(get('forked')) and set(forks.values())==ids and forks=={e['workerPid']:e['mutant'] for e in get('child_exit')},p
 assert len(get('zygote_start'))==1
 data=[]
 for pid,m in forks.items():
  events=[e for e in ev if e['pid']==pid or e.get('mutant')==m]
  z={e['event']:e for e in events}
  assert z['runner_created']['mutant']==m and z['execute_end']['pid']==pid and z['fork_entered']['pid']==pid
  assert sum(e['event']=='execute_end' for e in events)==1
  t=lambda a:z[a]['t']
  metric=dict(zip('queue fork ipc setup collect exec result reap forkTest forkExit'.split(),[t(b)-t(a) for a,b in [('spawn_sent','fork_begin'),('fork_begin','fork_entered'),('fork_entered','first_message'),('first_message','runner_created'),('collect_begin','collect_end'),('execute_begin','execute_end'),('execute_end','lane_result'),('lane_result','child_exit'),('fork_begin','execute_begin'),('fork_begin','child_exit')]]))
  marks=z['execute_end'].get('marks',[])
  if marks and any(x[0]=='runnerImport' for x in marks):
   d={k:(w,c) for k,w,c in marks}
   for a,b,n in [('setup','setupDone','env'),('base','moduleDone','mod'),('runnerImport','runnerDone','runner'),('first_message','runner_created','prep'),('collect_begin','collect_end','files'),('execute_begin','execute_end','tests')]:
    for j,k in enumerate(['Wall','CPU']):metric[n+k]=d[b][j]-d[a][j]
   metric['external']=sum(d['done '+k[4:]][0]-v[0] for k,v in d.items() if k.startswith('ext '))
  data.append(metric);out.append(dict(case=p.name,pid=pid,id=m,template=z['runner_created']['templated'],**metric))
 phase=r['resources']['phaseWallMs']
 if len(out)==len(data): print('case n template wall mutation teardown ready thenTemplate',*data[0])
 print(p.name,len(data),sum(e['templated'] for e in get('runner_created')),wall,round(phase['mutationExecution']),round(phase['teardown']),round(get('zygote_ready')[0]['t']-get('zygote_start')[0]['t']),round((get('template_ready') or get('zygote_ready'))[0]['t']-get('zygote_ready')[0]['t']),*[round(s.median(x[k] for x in data),1) for k in data[0]])
with open('workers.csv','w') as f:
 w=csv.DictWriter(f,fieldnames=list(dict.fromkeys(k for x in out for k in x)));w.writeheader();w.writerows(out)
