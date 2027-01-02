#!/usr/bin/env bash
# From an Oximut git checkout containing the pinned revision, bash /path/to/kit/run.sh
set -euo pipefail
kit=$(cd "$(dirname "$0")" && pwd)
sha=b290c7c240eacd97ebba9d18c1db97e6fc510b2c
[[ $(uname -s) == Linux && $(node -v) == v24.24.0 ]]
out=$(mktemp -d /tmp/oximut-phases.XXXXXXXX)
echo "Results and source in $out"
echo "PHASE_ROOT=$out" >> "$GITHUB_ENV"
git archive "$sha" | tar -x -C "$out"
cd "$out"
unset NODE_OPTIONS NODE_COMPILE_CACHE WH_ISOLATE
export CARGO_TARGET_DIR="$out/target"
{ echo "$sha"; uname -a; node -v; npm -v; rustc -V; nproc; cat /sys/fs/cgroup/cpu.max || true; grep TracerPid /proc/self/status; } >host.txt
cat host.txt
npm ci --ignore-scripts
cargo build --locked --release -p oximut-cli
python3 scripts/build-zygote-addon.py
test -f packages/vitest-adapter/native/build/zygote-fork.node
node packages/vitest-adapter/strip-adapter.mjs
cp -r fixtures/{stateful,m1} .
mkdir {stateful,m1}/node_modules
python3 "$kit/detail.py" stateful-default-1 stateful-two-1 m1-two-1 m1-default-1 stateful-two-2 stateful-default-2 m1-default-2 m1-two-2 m1-two-3 m1-default-3 stateful-default-3 stateful-two-3
python3 "$kit/instrument.py"
python3 "$kit/fetch.py"
python3 "$kit/controller.py"
python3 "$kit/detail.py" stateful-default-f1 m1-default-f1 m1-default-f2 stateful-default-f2
python3 "$kit/analyze.py" | tee summary
python3 "$kit/rpc.py" | tee rpc-summary
python3 "$kit/join.py" | tee controller-summary
