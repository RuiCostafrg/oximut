'use strict';
// Vitest (since 5.1.1) forks `vitest-watchdog` (dist/workers/watchdog.js) the first time a pool
// starts a fork worker, and keeps it for as long as a watched worker is alive. Its only
// job is to SIGKILL workers that the main process cannot reach (it died, or is blocked)
// by watching the main process's IPC channel.
//
// Under Oximut that job is already done, and the extra process does harm. The slot's
// supervisor (supervisor.py) and the native coordinator reap every descendant of the
// controller, and the coordinator checks after each job that the controller left no
// process behind except the helpers it declared. The watchdog is a long-lived child of
// the controller that nothing declares, so the check calls it a leak and retires the
// controller after the first batch: each controller then builds its Vite server, its
// transforms and its templates again, which is what made Vitest 5.1.1 2-4x slower and
// its memory 2-5x higher. A watchdog that is not retired also costs a process start for
// every job that spawns one.
//
// Intercept the fork of the watchdog and answer with an inert stand-in. Vitest only
// uses `connected`, `send`, `disconnect`, `unref`, `channel` and the `error`/`exit`
// events of it, and every use is guarded by `connected`.
const childProcess = require('node:child_process');
const { EventEmitter } = require('node:events');
const { syncBuiltinESMExports } = require('node:module');

const WATCHDOG_ENTRY = /[\\/]vitest[\\/]dist[\\/]workers[\\/]watchdog\.js$/;

/** What Vitest sees instead of the watchdog process. */
class InertWatchdog extends EventEmitter {
  connected = false;
  pid = undefined;
  channel = undefined;
  send() {
    return false;
  }
  disconnect() {}
  kill() {
    return false;
  }
  unref() {}
  ref() {}
}

let installed = false;

/** Patch `child_process.fork` once per process; every other fork is untouched. */
function install() {
  if (installed) return;
  installed = true;
  const original = childProcess.fork;
  childProcess.fork = function oximutNoWatchdogFork(entry, ...rest) {
    if (typeof entry === 'string' && WATCHDOG_ENTRY.test(entry)) return new InertWatchdog();
    return Reflect.apply(original, this, [entry, ...rest]);
  };
  // Vitest imports `fork` by name; refresh the live ESM binding.
  syncBuiltinESMExports();
}

module.exports = { install, InertWatchdog };
