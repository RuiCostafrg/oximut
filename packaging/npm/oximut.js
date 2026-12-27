#!/usr/bin/env node
'use strict';
// Launcher for the `oximut` command. The runtime lives in a per-platform
// package (an optional dependency of this one) that npm installs only on the
// matching platform. This file finds that package and runs its wrapper with
// the same arguments, stdio, exit code, and fatal signal.
const { spawn } = require('node:child_process');
const fs = require('node:fs');
const path = require('node:path');

const SUPPORTED = ['linux-x64', 'linux-arm64', 'darwin-arm64'];
const key = `${process.platform}-${process.arch}`;

function fail(message) {
  process.stderr.write(`oximut: ${message}\n`);
  process.exit(1);
}

if (!SUPPORTED.includes(key)) {
  fail(
    `unsupported platform ${key}. Oximut supports ${SUPPORTED.join(', ')} ` +
      '(Linux with glibc, and macOS on Apple silicon).',
  );
}

const name = `@lotinha/oximut-${key}`;
let manifest;
try {
  manifest = require.resolve(`${name}/package.json`);
} catch (error) {
  if (error.code !== 'MODULE_NOT_FOUND') throw error;
  fail(
    `the platform package ${name} is not installed. It is an optional dependency of ` +
      '@lotinha/oximut, so it is missing if the install omitted optional dependencies ' +
      '(--omit=optional or --no-optional) or ran on a different platform than this one. ' +
      'Reinstall @lotinha/oximut on this machine.',
  );
}

const wrapper = path.join(path.dirname(manifest), 'bin', 'oximut-npm');

// The wrapper can report readiness before spawn returns. Register first so
// Node queues signals until the event loop resumes with child initialized.
const FORWARDED = ['SIGINT', 'SIGTERM', 'SIGHUP'];
const forwarders = FORWARDED.map((signal) => {
  const forward = () => child.kill(signal);
  process.on(signal, forward);
  return [signal, forward];
});

const child = spawn(wrapper, process.argv.slice(2), { stdio: 'inherit' });
child.on('error', (error) => {
  if (error.code === 'ENOENT' && !fs.existsSync(wrapper)) {
    fail(`the wrapper at ${wrapper} is missing. Reinstall @lotinha/oximut.`);
    return;
  }
  if (error.code === 'EACCES') {
    fail(`the wrapper at ${wrapper} is not executable. Reinstall @lotinha/oximut.`);
    return;
  }
  if (error.code === 'ENOENT') {
    fail(`cannot run ${wrapper}: ${error.message}. The wrapper needs Python 3.11 or newer on PATH.`);
    return;
  }
  fail(`cannot run ${wrapper}: ${error.message} (${error.code}).`);
});

child.on('exit', (code, signal) => {
  for (const [name, forward] of forwarders) process.removeListener(name, forward);
  if (signal) {
    // Report the same fatal signal to our parent, as a shell would see it.
    process.kill(process.pid, signal);
    return;
  }
  process.exit(code);
});
