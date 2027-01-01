# Oximut 2.5.0

Oximut 2.5.0 moves the required Node version from 26.3.1 to **26.15.1**.
Commands, defaults and the mutants that Oximut creates do not change.

## Before you upgrade

Oximut supports one exact Node version, so install **Node 26.15.1** first. It
comes with npm 11.21.3.

- **npm:** the packages ask for Node 26.15.1. Another version gives a warning, or
  an error if your project sets `engine-strict=true`.
- **GitHub Action:** set `node-version` to `26.15.1` when you move the action to
  the 2.5.0 commit. It stops if it finds another version.
- **Homebrew:** nothing to do. The formula brings its own Node, now 26.15.1.

## What changed

- **Node 26.15.1**
  ([#235](https://github.com/RuiCostafrg/oximut/pull/235)). The tests pass on
  Linux x86-64, Linux arm64 and macOS, and the outcome checks found no mutant
  whose result changed because of the new version.
- **Speed is about the same.** We compared it with the previous code on Node
  26.3.1, on four projects. On Linux x86-64, two ran 4 to 5% faster and two were
  within 2%. On macOS, run times were between 6% faster and 4% slower, mostly
  within the noise of that machine. Peak memory was between 0 and 6% higher on
  Linux x86-64 and 1 to 6% lower on macOS. That is the resident size (RSS) summed
  over all processes. We did not measure speed or memory on Linux arm64.
- **Coverage data that is too large is now reported as incomplete**
  ([#234](https://github.com/RuiCostafrg/oximut/pull/234)). If coverage that was
  already in its short form did not fit in a response, Oximut could drop every
  link between mutants and tests and still call the data complete. It now says
  that the coverage is incomplete and runs all tests for each mutant. We know of no
  real run that hit this.

## Known limits

These are the same as in
[2.4.1](https://github.com/RuiCostafrg/oximut/blob/v2.5.0/docs/release-notes-2.4.1.md#known-limits).

## Compatibility

The report schema remains at version 1, and the
[supported platforms](https://github.com/RuiCostafrg/oximut/blob/v2.5.0/docs/compatibility.md)
are unchanged. Use Node 26.15.1, Vitest 5.1.2 and `@vitest/coverage-v8` 5.1.2
on Ubuntu 24.04 x86-64 or arm64, or macOS 15 on Apple silicon.

## Installation

- Download the source archive or a validated platform prefix from this
  release and follow the [installation guide](https://github.com/RuiCostafrg/oximut/blob/v2.5.0/docs/install.md).
- Once npm approval is complete, run `npm install --save-dev @lotinha/oximut@2.5.0`
  and `npx oximut --version`. Keep optional dependencies enabled so npm can
  install the platform runtime.
- Once the tap update lands, run `brew install RuiCostafrg/tap/oximut` for
  a new installation or `brew upgrade oximut` for an existing one.
- On Ubuntu x86-64, pin the [GitHub Action](https://github.com/RuiCostafrg/oximut/blob/v2.5.0/docs/distribution.md#github-action)
  to the full commit SHA of the `v2.5.0` tag and set its `version` input to
  `2.5.0`.
