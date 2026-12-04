#!/bin/bash
set -u
cd "$(dirname "$0")"
cc -O2 -o cfork cfork.c && ./cfork
ADDON=$GITHUB_WORKSPACE/packages/vitest-adapter/native/build/zygote-fork.node
for heap in 0 32 128; do
  for flags in "" "--single-threaded" "--single-threaded --jitless" "--single-threaded --max-semi-space-size=1" "--single-threaded --no-opt --no-sparkplug --no-maglev" "--single-threaded --no-node-snapshot" "--single-threaded --max-semi-space-size=8"; do
    echo "heap=$heap flags=[$flags] $(node $flags forkbench.cjs $ADDON $heap)"
  done
  echo "heap=$heap work child: $(node --single-threaded forkbench.cjs $ADDON $heap work)"
  for env in MallocNanoZone=0 MallocSpaceEfficient=1; do echo "heap=$heap $env: $(env $env node --single-threaded forkbench.cjs $ADDON $heap)"; done
done
if [[ "$(uname)" == Darwin ]]; then
  for spec in "65536 64" "262144 64" "1048576 32" "4194304 16" "16777216 6" "67108864 2"; do
    LABEL=default ./cfork alloc $spec
    LABEL=LargeCache0 MallocLargeCache=0 ./cfork alloc $spec
    LABEL=SpaceEff MallocSpaceEfficient=1 ./cfork alloc $spec
    LABEL=Aggressive MallocAggressiveMadvise=1 ./cfork alloc $spec
    LABEL=NanoZone0 MallocNanoZone=0 ./cfork alloc $spec
  done
fi
