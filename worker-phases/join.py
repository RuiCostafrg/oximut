from pathlib import Path
import json,csv,statistics
rows=[]
for p in sorted(Path('results').glob('*-default-f*')):
 assert json.loads((p/'meta').read_text())[0]==1,p
 req={}
 for f in p.glob('imports.*'):
  for pid,decoded,start,end,reply,i,url in json.loads(f.read_text()):
   assert (pid,i) not in req
   req[pid,i]=(decoded,start,end,reply,url)
 seen=set()
 for f in (p/'trace').glob('worker*'):
  for e in map(json.loads,f.read_text().splitlines()):
   if e['event']!='execute_end':continue
   pid=e['pid']
   stamps={}
   for name,w,c in e['marks']:
    if name.startswith(('tx ','rx ')):
     k,i,t=name.split()
     assert (k,i) not in stamps
     stamps[k,i]=float(t)
   for (k,i),tx in stamps.items():
    if k!='tx':continue
    a,b,c,d,url=req[pid,i]
    seen.add((pid,i))
    times=[tx,a,b,c,d,stamps['rx',i]]
    assert times==sorted(times),times
    rows.append([p.name,pid,i,url,*[r-l for l,r in zip(times,times[1:])],times[-1]-tx])
 assert seen==set(req) and seen,(p,len(seen),len(req))
 for group in ('runner','other'):
  part=[x for x in rows if x[0]==p.name and x[3].endswith('lane-runner.mjs')==(group=='runner')]
  if group=='runner':assert len(part)==(15 if p.name.startswith('stateful') else 0)
  if part: print(p.name,group,len(part),*[round(statistics.median(col),3) for col in list(zip(*part))[4:]])
with open('fetch.csv','w') as f:
 w=csv.writer(f);w.writerow('run pid rpc url sendToDecode dispatch service beforePost postToWorker total'.split());w.writerows(rows)
