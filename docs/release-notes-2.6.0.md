# Oximut 2.6.0

Oximut 2.6.0 also runs on **Node 24.24.0**. Node **26.15.1** works as before.
Commands, defaults and the mutants that Oximut creates do not change.

## Before you upgrade

Oximut supports exactly two Node versions: **26.15.1** and **24.24.0**. Both come
with npm 11.21.3.

- **From 2.5.0:** nothing to do. You can stay on Node 26.15.1. To use Node 24.24.0,
  upgrade Oximut first.
- **From 2.4.1 or earlier:** those releases used Node 26.3.1. Move to one of the two
  versions above in the same change as the Oximut upgrade.
- **npm:** another Node version gives a warning, or an error if your project sets
  `engine-strict=true`.
- **GitHub Action:** the action uses the Node that is already on `PATH`. Run
  `actions/setup-node` before it, with `node-version` set to `24.24.0` or
  `26.15.1`. Older Oximut releases installed through the action still need
  `26.15.1`.
- **Homebrew:** nothing to do. The formula brings its own Node 26.15.1.

## What changed

- **Node 24.24.0**
  ([#239](https://github.com/RuiCostafrg/oximut/pull/239)). On this version,
  Oximut can now use its fast worker start on Linux, load the prepared adapter
  files that come with a release, and stop hung tests early as it does on Node
  26. The tests pass on Linux x86-64, Linux arm64 and macOS. In the four projects
  that we ran on both versions, every mutant had the same result.
- **Speed is about the same on both.** We compared Node 24.24.0 with Node 26.15.1
  on four projects. Run times were between 4% faster and 3% slower on Linux
  x86-64, and between 9% faster and 9% slower on macOS, where the machine is
  noisier. Peak memory was 3 to 10% lower on Linux x86-64 and 5 to 10% lower on
  macOS. That is the resident size (RSS) summed over all processes. We did not
  measure speed or memory on Linux arm64.

## Known limits

These are the same as in
[2.4.1](https://github.com/RuiCostafrg/oximut/blob/v2.6.0/docs/release-notes-2.4.1.md#known-limits).

## Compatibility

The report schema remains at version 1, and the
[supported platforms](https://github.com/RuiCostafrg/oximut/blob/v2.6.0/docs/compatibility.md)
are unchanged. Use Node 26.15.1 or 24.24.0, Vitest 5.1.2 and
`@vitest/coverage-v8` 5.1.2 on Ubuntu 24.04 x86-64 or arm64, or macOS 15 on Apple
silicon.

## Installation

- Download the source archive or a validated platform prefix from this
  release and follow the [installation guide](https://github.com/RuiCostafrg/oximut/blob/v2.6.0/docs/install.md).
- Once npm approval is complete, run `npm install --save-dev @lotinha/oximut@2.6.0`
  and `npx oximut --version`. Keep optional dependencies enabled so npm can
  install the platform runtime.
- Once the tap update lands, run `brew install RuiCostafrg/tap/oximut` for
  a new installation or `brew upgrade oximut` for an existing one.
- On Ubuntu x86-64, pin the [GitHub Action](https://github.com/RuiCostafrg/oximut/blob/v2.6.0/docs/distribution.md#github-action)
  to the full commit SHA of the `v2.6.0` tag and set its `version` input to
  `2.6.0`.
