# To do

Follow-ups kept for after the 1.0.1 release.

## Memory on small projects

The 0.8x Stryker memory goal (peak Pss, sampled alike for both tools) is met on colord-scale, es-toolkit-no-globalthis and ufo at 4 workers. It is still missed on tslog (0.81–0.84x) and ufo at 2 workers (0.91x).

The shared Vitest controller holds a fixed 375–430 MiB, and on small projects too few workers share that cost. Reduce the controller's resident memory without losing speed. `benchmarks/memory_attribution.py` and the `memory_profile` workflow input (see #119 and `docs/perf-gate.md`) attribute the peak to each process role. `perf-gate` must stay green.

## Regex mutator

`Regex` is the only StrykerJS mutator family Oximut does not support (see `docs/compatibility.md#mutation-operators`). Stryker uses weapon-regex for its rewrites. Reimplementing them risks false survivors, so this needs a careful port or a vetted library, plus outcome-parity coverage on regex-heavy code.

- Once it lands, drop `Regex` from the excluded mutations in the benchmarks.
- Add `perf-gate:outcomes-changed` when outcomes change.
