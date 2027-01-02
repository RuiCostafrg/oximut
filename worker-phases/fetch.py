from pathlib import Path
p=next(Path('node_modules/vitest/dist/chunks').glob('index.C7N*.js'))
s=p.read_text()
x='const result = await trackFetchTime(rpc().fetch(id, importer, environment(), options, otelCarrier));'
assert s.count(x)==1
p.write_text(s.replace(x,"globalThis.__wh?.('fetch '+id);"+x+"globalThis.__wh?.('fetched '+id);"))
