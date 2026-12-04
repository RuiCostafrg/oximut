#!/bin/bash
set -u
cd "$(dirname "$0")"
INC=$(dirname $(dirname $(node -p process.execPath)))/include/node
cc -bundle -undefined dynamic_lookup -O2 -Wall -I$INC -o jitfork.node jitfork.c || exit 1
codesign -dv --entitlements - "$(node -p process.execPath)" 2>&1 | head -20
for flags in "--single-threaded" "--single-threaded --max-semi-space-size=8 --expose-gc" "--single-threaded --no-short-builtin-calls"; do
  for remap in 0 1 3; do
    echo "flags=[$flags] remap=$remap"; perl -e 'alarm 200; exec @ARGV' node $flags bench.cjs ./jitfork.node $remap 2>&1 | grep -v "^region\|^mincore" | tail -6
  done
done
