'use strict';
// Parent-side fork() time, time to reap an immediately exiting child, and a child that touches memory.
const addon = require(process.argv[2]);
const heapMiB = Number(process.argv[3] || 0);
const keep = [];
for (let i = 0; i < heapMiB * 1024; i++) keep.push({ i, s: 'x'.repeat(500) + i, a: [i, i + 1] });
function hot(n) { let s = 0; for (let i = 0; i < n; i++) s += (i * 7) % 13; return s; }
for (let i = 0; i < 200; i++) hot(1e4);
const now = () => Number(process.hrtime.bigint()) / 1e6;
const forks = [], reaps = [];
const work = process.argv[4] === 'work';
let left = 60;
function step() {
  if (!left--) {
    const med = (v) => v.sort((a, b) => a - b)[v.length >> 1].toFixed(2);
    console.log(JSON.stringify({ heapMiB, rssMiB: Math.round(process.memoryUsage().rss / 2 ** 20), forkMs: med(forks), childLifeMs: med(reaps) }));
    process.exit(0);
  }
  const a = now();
  const pid = addon.fork();
  if (pid === 0) {
    if (work) { for (let i = 0; i < keep.length; i += 7) keep[i].i++; hot(1e5); }
    addon._exitNow(0);
  }
  const b = now();
  forks.push(b - a);
  while (!addon.waitpidNohang()) {}
  reaps.push(now() - b);
  setImmediate(step);
}
setTimeout(step, 200);
