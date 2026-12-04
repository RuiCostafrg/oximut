#!/bin/bash
set -u
cd "$(dirname "$0")"
cc -O2 -o cfork cfork.c && ./cfork
ADDON=$GITHUB_WORKSPACE/packages/vitest-adapter/native/build/zygote-fork.node
node --v8-options | grep -E "code[-_]range|short[-_]builtin|jitless|maglev|sparkplug|code[-_]pages|write[-_]protect|wasm.*code|reserve" | head -40
for heap in 0 64; do
  for flags in "" "--jitless" "--no-short-builtin-calls" "--code-range-size=16" "--code-range-size=64" "--code-range-size=16 --no-short-builtin-calls" \
      "--max-lazy-code-memory=0" "--no-maglev --no-sparkplug" "--no-opt --no-sparkplug --no-maglev --no-short-builtin-calls" "--no-turbofan" \
      "--wasm-jitless" "--jitless --expose-wasm"; do
    echo "heap=$heap flags=[$flags] $(node --single-threaded $flags forkbench.cjs $ADDON $heap 2>&1 | tail -1)"
  done
done
if [[ "$(uname)" == Darwin ]]; then
  node --single-threaded -e 'setInterval(()=>{},1000)' & P=$!; sleep 1
  vmmap $P | grep -iE "jit|Memory Tag 255|rwx/rwx" | head -30; kill $P
  node --single-threaded --no-short-builtin-calls --code-range-size=16 -e 'setInterval(()=>{},1000)' & P=$!; sleep 1
  vmmap $P | grep -iE "jit|Memory Tag 255|rwx/rwx" | head -30; kill $P
fi
