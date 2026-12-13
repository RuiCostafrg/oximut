# Oximut 2.1.0

Oximut 2.1.0 is faster than 2.0.0, most of all on projects with many test
files. Commands, defaults and mutant outcomes do not change.

## What is faster

- **Killed mutants stop sooner.** After a mutant's first failing test, Oximut
  no longer imports the mutant's remaining test files. In paired runs on Linux
  x86-64, total run time fell by 12% on ufo, 5% on tslog and 5% to 8% on
  es-toolkit. colord did not change measurably.
  See [#166](https://github.com/RuiCostafrg/oximut/pull/166).
- **Large projects need fewer baseline runs.** The coverage run now also
  validates the instrumented modules it contains. On es-toolkit the
  instrumented baseline fell from four suite runs to one, from about 44 to 13
  seconds. This affects projects with roughly 150 or more source files;
  smaller projects already used one run.
  See [#167](https://github.com/RuiCostafrg/oximut/pull/167).

On es-toolkit under Linux, the first change also raised peak memory by about
5% (summed RSS) in a paired run.

The [three-platform benchmark](https://github.com/RuiCostafrg/oximut/blob/v2.1.0/benchmarks/results/2026-12-13-three-platforms/README.md)
compares the same product code with StrykerJS.

## Report consumers

The report schema remains at version 1. Two values can differ from 2.0.0:

- A killed mutant can report fewer skipped tests, because files that are not
  imported are no longer counted. Passed and failed counts do not change.
- `disabledValidationRuns` has one record per run. A run that validated
  several module groups lists all their files.

## Compatibility

The [supported platforms and prerequisites](https://github.com/RuiCostafrg/oximut/blob/v2.1.0/docs/compatibility.md)
are unchanged. Use Node 26.3.1, Vitest 5.1.2 and `@vitest/coverage-v8` 5.1.2
on Ubuntu 24.04 x86-64 or arm64, or macOS 15 on Apple silicon.

## Installation

- Download the source archive or a validated platform prefix from this
  release and follow the [installation guide](https://github.com/RuiCostafrg/oximut/blob/v2.1.0/docs/install.md).
- Once npm approval is complete, run `npm install --save-dev @lotinha/oximut@2.1.0`
  and `npx oximut --version`. Keep optional dependencies enabled so npm can
  install the platform runtime.
- Once the tap update lands, run `brew install RuiCostafrg/tap/oximut` for
  a new installation or `brew upgrade oximut` for an existing one.
- On Ubuntu x86-64, pin the [GitHub Action](https://github.com/RuiCostafrg/oximut/blob/v2.1.0/docs/distribution.md#github-action)
  to the full commit SHA of the `v2.1.0` tag and set its `version` input to
  `2.1.0`.
