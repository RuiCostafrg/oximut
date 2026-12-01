# To do

Follow-ups kept for after the 1.0.1 release.

## Regex mutator

`Regex` is the only StrykerJS mutator family Oximut does not support (see `docs/compatibility.md#mutation-operators`). Stryker uses weapon-regex for its rewrites. Reimplementing them risks false survivors, so this needs a careful port or a vetted library, plus outcome-parity coverage on regex-heavy code.

- Once it lands, drop `Regex` from the excluded mutations in the benchmarks.
- Add `perf-gate:outcomes-changed` when outcomes change.
