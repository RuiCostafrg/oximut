# Oximut 2.0.0

Oximut can now skip one full test suite run before executing mutants.
This release changes which checks run by default. **Add
`--original-baseline` to your existing command to keep the 1.x baseline
order and test-count comparison.**

## What changes on upgrade

With persistent execution and switched mutants, Oximut first runs the suite
with instrumentation enabled and no active mutant. A passing run supplies the
control for mutation testing. Additional validation groups must match its test
counts. Runs without switched mutants still start with the original suite.

In 1.2.0, Oximut also ran the original suite first and checked instrumented
counts against it. Skipping that check can hide a failure that occurs only
without instrumentation or a change in the number of tests. Use
`--original-baseline` when you need that independent check. Mutant deadlines
use timings from the baseline runs that actually execute.

Failed validation blocks every mutant. In instrumented-first mode Oximut
reruns the original suite for context and keeps the first failure in the
report. Tests can leave changes in files or databases. Restore external
state before checking the original suite independently.

## Report consumers

The report schema remains at version 1. The control job in `baseline.jobId`
can now be `instrumented-baseline` or `instrumented-baseline-0` as well as
`baseline`. The built-in profiler checks the job identities for either order.
See [#164](https://github.com/RuiCostafrg/oximut/pull/164) for the change.

## Compatibility

The [supported platforms and prerequisites](https://github.com/RuiCostafrg/oximut/blob/v2.0.0/docs/compatibility.md)
are unchanged. Use Node 26.3.1, Vitest 5.1.2 and `@vitest/coverage-v8` 5.1.2
on Ubuntu 24.04 x86-64 or arm64, or macOS 15 on Apple silicon.

## Installation

- Download the source archive or a validated platform prefix from this
  release and follow the [installation guide](https://github.com/RuiCostafrg/oximut/blob/v2.0.0/docs/install.md).
- Once npm approval is complete, run `npm install --save-dev @lotinha/oximut@2.0.0`
  and `npx oximut --version`. Keep optional dependencies enabled so npm can
  install the platform runtime.
- Once the tap update lands, run `brew install RuiCostafrg/tap/oximut` for
  a new installation or `brew upgrade oximut` for an existing one.
- On Ubuntu x86-64, pin the [GitHub Action](https://github.com/RuiCostafrg/oximut/blob/v2.0.0/docs/distribution.md#github-action)
  to `RuiCostafrg/oximut@v2.0.0` and set its `version` input to `v2.0.0`.
