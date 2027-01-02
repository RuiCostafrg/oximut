from pathlib import Path as P
import json,statistics as s
for p in sorted(P('results').glob('*-default-[df]?')):
 if not (p/'meta').exists() or json.loads((p/'meta').read_text())[0]!=1:continue
 a=[]
 for f in (p/'trace').glob('worker*'):
  for e in map(json.loads,f.read_text().splitlines()):
   if e['event']!='execute_end':continue
   marks=e['marks'];d={k:(w,c) for k,w,c in marks}
   spans=[(k[6:],v[0],d['fetched '+k[6:]][0]) for k,v in d.items() if k.startswith('fetch ')]
   def union(start,end):
    t=d[start][0];total=0
    for _,l,h in sorted(spans,key=lambda x:x[1]):
     total+=max(0,min(h,d[end][0])-max(t,l));t=max(t,h)
    return total
   ext=[k for k in d if k.startswith('ext ') and k.endswith('vitest/dist/index.js')]
   a.append([len(ext),len(spans),sum(k.endswith('lane-runner.mjs') for k,_,_ in spans),union('runnerImport','runnerDone'),union('collect_begin','collect_end'),sum(d['done '+k[4:]][0]-d[k][0] for k in ext),sum(d['done '+k[4:]][1]-d[k][1] for k in ext)])
 print(p.name,len(a),'totals vitest rpc runnerRPC',*[sum(z) for z in list(zip(*a))[:3]],'medians runnerRPC collectRPC vitestWall vitestCPU',*[round(s.median(z),1) for z in list(zip(*a))[3:]])
