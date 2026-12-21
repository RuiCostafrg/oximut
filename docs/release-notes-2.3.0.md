# Oximut 2.3.0

Oximut 2.3.0 uses much less memory than 2.2.0, and finishes sooner, on projects
whose mutants leave a loop running without end. Commands and defaults do not
change.

## What is better

- **More endless loops stop early.** Some mutants take their branch once and
  leave a loop in unmutated code without an end, for example by removing a
  `step <= 0` check. They used to run until their CPU budget ended, and some
  kept allocating memory until then. Oximut now also counts the other mutation
  points such a loop passes, and stops the mutant when the count is far beyond
  what the baseline needed. On es-toolkit, 15 of the 17 mutants that used their
  whole CPU budget now stop early.
  See [#181](https://github.com/RuiCostafrg/oximut/pull/181) and
  [how it works](https://github.com/RuiCostafrg/oximut/blob/v2.3.0/docs/deadlines.md).

Paired runs against the code before this change; lower is better:

| Project | Platform | Workers | Run time | CPU | Peak memory (summed RSS) |
| --- | --- | --- | --- | --- | --- |
| es-toolkit | Linux x86-64 | 4 | 0.957 | 0.964 | 0.734 |
| es-toolkit | macOS arm64 | 2 | 0.865 (not significant) | 0.854 (not significant) | 0.558 |
| tslog | Linux x86-64 | 4 | 0.895 | 0.891 | 0.937 |
| tslog | macOS arm64 | 2 | 0.870 | 0.870 | 0.905 |

This also removes the higher es-toolkit memory peak listed as a known limit of
2.2.0. The colord and ufo benchmarks show no regression.

## Compared with StrykerJS

Ratios are Oximut / StrykerJS with the same number of workers; lower is better.

| Project | Platform | Workers | Run time | CPU | Peak memory (summed RSS) |
| --- | --- | --- | --- | --- | --- |
| tslog | Linux x86-64 | 2 | 0.264 | 0.242 | 0.492 |
| tslog | Linux x86-64 | 4 | 0.226 | 0.219 | 0.504 |
| tslog | Linux arm64 | 2 | 0.291 | 0.262 | 0.500 |
| tslog | Linux arm64 | 4 | 0.262 | 0.255 | 0.485 |
| tslog | macOS arm64 | 2 | 0.245 | 0.207 | 0.514 |
| es-toolkit | Linux x86-64 | 2 | 0.169 | 0.153 | 0.099 |
| es-toolkit | Linux x86-64 | 4 | 0.183 | 0.160 | 0.070 |
| es-toolkit | Linux arm64 | 2 | 0.182 | 0.166 | 0.089 |
| es-toolkit | Linux arm64 | 4 | 0.194 | 0.171 | 0.069 |
| es-toolkit | macOS arm64 | 2 | 0.204 | 0.179 | 0.190 |

The es-toolkit rows use the `es-toolkit-no-globalthis` benchmark scope. Other
projects were not rerun against StrykerJS for this release; their latest numbers
are in the [2.1.0 benchmark](https://github.com/RuiCostafrg/oximut/blob/v2.3.0/benchmarks/results/2026-12-13-three-platforms/README.md).

## Known limits

- **A finite but extremely long loop can be reported as a timeout.** The new
  limit is at least 3,000,000 evaluations after the mutant fires. In the traced
  benchmark runs, mutants that finished stayed below 400,000, except in modules
  whose own baseline evaluates millions; those get a higher limit. Setting
  `--timeout-ms` or `--timeout-constant-ms` turns the limit off.
- **Code that evaluates a function's source elsewhere.** Instrumented code
  passed to `new Function(f.toString())` or an inline worker does not find its
  mutation helper. Leave such files out of the mutated sources.

## Report consumers

The report schema remains at version 1. A timed-out mutant that leaves an
unmutated loop running can now report `Hit limit reached` instead of
`Job deadline exceeded`. Its outcome is still `timeout`.

## Compatibility

The [supported platforms and prerequisites](https://github.com/RuiCostafrg/oximut/blob/v2.3.0/docs/compatibility.md)
are unchanged. Use Node 26.3.1, Vitest 5.1.2 and `@vitest/coverage-v8` 5.1.2
on Ubuntu 24.04 x86-64 or arm64, or macOS 15 on Apple silicon.

## Installation

- Download the source archive or a validated platform prefix from this
  release and follow the [installation guide](https://github.com/RuiCostafrg/oximut/blob/v2.3.0/docs/install.md).
- Once npm approval is complete, run `npm install --save-dev @lotinha/oximut@2.3.0`
  and `npx oximut --version`. Keep optional dependencies enabled so npm can
  install the platform runtime.
- Once the tap update lands, run `brew install RuiCostafrg/tap/oximut` for
  a new installation or `brew upgrade oximut` for an existing one.
- On Ubuntu x86-64, pin the [GitHub Action](https://github.com/RuiCostafrg/oximut/blob/v2.3.0/docs/distribution.md#github-action)
  to the full commit SHA of the `v2.3.0` tag and set its `version` input to
  `2.3.0`.
