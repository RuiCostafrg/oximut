from pathlib import Path
def edit(p,x,y):
 s=p.read_text()
 assert s.count(x)==1,(p,x)
 p.write_text(s.replace(x,y))
p=Path('packages/vitest-adapter/zygote/pool.cjs')
edit(p,"for (const message of decode(pending, chunk)) {","""for (const message of decode(pending, chunk)) {
        if(message?.m==='fetch' && message.t==='q') message.__whRx=[pid,Number(process.hrtime.bigint())/1e6];""")
p=Path('node_modules/vitest/dist/chunks/index.CAmut2NG.js')
edit(p,'await send(newReq);',"""if(method==='fetch' && globalThis.__wh) globalThis.__wh('tx '+id+' '+Number(process.hrtime.bigint())/1e6);
            await send(newReq);""")
edit(p,'if (promise) {',"""if (promise) {
                if(promise.method==='fetch' && globalThis.__wh) globalThis.__wh('rx '+ack+' '+Number(process.hrtime.bigint())/1e6);""")
x='result = await fn.apply(bind === "rpc" ? rpc : $functions, args);'
edit(p,x,"""const probe = msg.__whRx;
                if(probe) probe.push(Number(process.hrtime.bigint())/1e6);
                """+x+"""
                if(probe) probe.push(Number(process.hrtime.bigint())/1e6);""")
edit(p,'if (!error) try {',"""if (!error) try {
                    if(msg.__whRx) {
                        if(!globalThis.__whBuffer) {
                            globalThis.__whBuffer=[];
                            process.once('exit',()=>process.getBuiltinModule('fs').writeFileSync(process.env.WH_LOG+'.'+process.pid,JSON.stringify(globalThis.__whBuffer)));
                        }
                        globalThis.__whBuffer.push([...msg.__whRx,Number(process.hrtime.bigint())/1e6,msg.i,args[0]]);
                    }""")
