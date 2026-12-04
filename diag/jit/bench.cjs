'use strict';
const addon = require(process.argv[2]);
const remap = Number(process.argv[3]);
const now = () => Number(process.hrtime.bigint()) / 1e6;
// Warm some JIT code in the parent so the child inherits compiled functions.
const warm = [];
for (let k = 0; k < 40; k++) {
  const f = new Function('n', `let s=0; for (let i=0;i<n;i++) s+=(i*${k + 3})%${k + 7}; return s;`);
  for (let i = 0; i < 30; i++) f(3000);
  warm.push(f);
}
const expected = warm.map((f) => f(3000));
function childWork() {
  // Run inherited JIT code, compile new code to every tier, and collect garbage.
  warm.forEach((f, i) => { if (f(3000) !== expected[i]) addon.exit(3); });
  for (let k = 0; k < 60; k++) {
    const g = new Function('n', `let a=[]; for (let i=0;i<n;i++) a.push({v:i+${k}}); return a.reduce((s,x)=>s+x.v,0);`);
    for (let i = 0; i < 40; i++) if (g(500) !== 124750 + 500 * k) addon.exit(4);
  }
  const keep = [];
  for (let i = 0; i < 200000; i++) keep.push({ i, s: String(i) });
  if (global.gc) global.gc();
  for (const f of warm) f(100000);
  const re = /(a+)(b+)c/;
  for (let i = 0; i < 1000; i++) if (!re.test('aaabbbc')) addon.exit(5);
}
const forks = [], lives = [], statuses = {}, times = [[], [], [], []];
let left = 40;
function step() {
  if (!left--) {
    const med = (v) => v.sort((a, b) => a - b)[v.length >> 1].toFixed(2);
    console.log(JSON.stringify({ remap, forkMs: med(forks), childMs: med(lives), scan: med(times[0]), save: med(times[1]), inherit: med(times[2]), fork: med(times[3]), statuses }));
    process.exit(0);
  }
  const a = now();
  const pid = addon.fork(remap && left === 39 ? 2 : remap);
  if (pid === 0) {
    if (left % 2) childWork();
    addon.exit(0);
  }
  forks.push(now() - a);
  addon.times().split(' ').forEach((v, i) => times[i].push(Number(v)));
  const b = now();
  let status = 0;
  while (!(status = addon.wait())) {
    if (now() - b > 3000) {
      process.kill(pid, 'SIGKILL');
      status = 'hung';
      while (!addon.wait()) {}
    }
  }
  if (left % 2) lives.push(now() - b);
  statuses[status] = (statuses[status] || 0) + 1;
  // Keep the parent compiling between forks, as a zygote serving requests does.
  const h = new Function('x', `return x * ${left} + 1`);
  for (let i = 0; i < 100; i++) h(i);
  setImmediate(step);
}
setTimeout(step, 100);
