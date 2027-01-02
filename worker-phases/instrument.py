from pathlib import Path as P
a=P('packages/vitest-adapter')
v=P('node_modules/vitest/dist')
def edit(p,x,y):
 s=p.read_text();assert s.count(x)==1,(p,x);p.write_text(s.replace(x,y))
def mark(f,x,n,before=True):
 p=next(v.glob(f))
 z="globalThis.__wh?.('"+n+"');"
 edit(p,x,z+x if before else x+z)
for x,n in [('await setupCommonEnv(config);','global'),('const { createCustomConsole }','console'),('const [testRunner]','parallel'),('const offCancel','joined'),('const moduleRunner = await startModuleRunner','module'),('emitModuleRunner(moduleRunner);','moduleDone'),('const { ctx } = state;','base')]:mark('chunks/base.*.js',x,n)
mark('chunks/base.*.js',"await import('./console.DdxlsSsm.js');",'consoleDone',False)
mark('chunks/index.BSq*.js','const mod = await moduleRunner.import(config.runner);','runnerImport')
mark('chunks/index.BSq*.js','const mod = await moduleRunner.import(config.runner);','runnerDone',False)
mark('chunks/init.dG*.js','workerTeardown = await traces.$','setup')
mark('chunks/init.dG*.js','() => worker.setup?.(setupContext));','setupDone',False)
p=v/'module-evaluator.js'
for x,n in [('const namespace = await this._otel.$("vitest.module.external"','ext '),('if (!this.shouldInterop(file, namespace))','done ')]:
 edit(p,x,"globalThis.__wh?.('"+n+"'+file);"+x)
p=a/'zygote/worker.cjs'
edit(p,"if (trace) trace.emit('worker', 'fork_entered'", """const wh=[];
    globalThis.__wh=(n)=>{const u=process.cpuUsage();wh.push([n,performance.timeOrigin+performance.now(),(u.user+u.system)/1000])};
    globalThis.__whData=wh;
    if (trace) trace.emit('worker', 'fork_entered'""")
p=a/'timeline.cjs'
edit(p,'const fd = directory',"""if(role==='worker' && globalThis.__wh){
    globalThis.__wh(event);
    if(event==='execute_end') fields={...fields,marks:globalThis.__whData};
  }
  const fd = directory""")
