# Oximut 2.2.0

Oximut 2.2.0 is faster than 2.1.0 on projects whose mutants recurse without
end or leave a test hanging. Commands, defaults and mutant outcomes do not
change.

## What is faster

- **Instrumented modules are much smaller.** Each module now ends with one
  list of mutant ids and a small helper, instead of repeating the selector and
  a 64-character id at every mutation. tslog's largest module fell from 348 to
  135 KB, and its source map from 1,737 to 238 KB.
- **Endless recursion stops sooner.** The hit limit now counts every evaluation
  of the active mutant, not only those inside a loop. Mutants that recurse
  without end stop there instead of using their whole CPU budget.
  With the smaller modules, total run time in paired runs fell by 25% on tslog
  and 5% on ufo under Linux x86-64, and by 34% on tslog under macOS.
  See [#176](https://github.com/RuiCostafrg/oximut/pull/176).
- **Hung tests end early.** When a mutant leaves a test waiting for something
  that can never happen, Oximut ends the test after about a second instead of
  waiting for Vitest's timeout (5 seconds by default). On es-toolkit, run time
  fell by 5% under Linux and 9% under macOS. Projects without such mutants pay
  about 1 ms of CPU per mutant. Set `OXIMUT_IDLE_STOP=off` to turn this off.
  See [#170](https://github.com/RuiCostafrg/oximut/pull/170) and
  [how it works](https://github.com/RuiCostafrg/oximut/blob/v2.2.0/docs/deadlines.md#idle-stop-a-test-that-can-never-finish).

## Compared with StrykerJS

Ratios are Oximut / StrykerJS with the same number of workers; lower is better.

| Project | Platform | Workers | Run time | CPU | Peak memory (summed RSS) |
| --- | --- | --- | --- | --- | --- |
| tslog | Linux x86-64 | 2 | 0.291 | 0.257 | 0.547 |
| tslog | Linux x86-64 | 4 | 0.259 | 0.255 | 0.516 |
| tslog | Linux arm64 | 2 | 0.325 | 0.291 | 0.524 |
| tslog | Linux arm64 | 4 | 0.276 | 0.263 | 0.479 |
| tslog | macOS arm64 | 2 | 0.336 | 0.294 | 0.572 |
| es-toolkit | Linux x86-64 | 2 | 0.178 | 0.161 | 0.133 |
| es-toolkit | Linux x86-64 | 4 | 0.211 | 0.193 | 0.100 |
| es-toolkit | Linux arm64 | 2 | 0.194 | 0.177 | 0.144 |
| es-toolkit | Linux arm64 | 4 | 0.194 | 0.165 | 0.136 |
| es-toolkit | macOS arm64 | 2 | 0.214 | 0.189 | 0.382 |

The es-toolkit rows use the `es-toolkit-no-globalthis` benchmark scope. Other
projects were not rerun against StrykerJS for this release; their latest numbers
are in the [2.1.0 benchmark](https://github.com/RuiCostafrg/oximut/blob/v2.2.0/benchmarks/results/2026-12-13-three-platforms/README.md).

## Known limits

- **Higher peak memory on es-toolkit under Linux x86-64.** Peak memory (summed
  RSS) rose by about 10% in paired runs against the previous code. A few
  mutants loop without end in code that allocates memory. The loops now run
  faster, so they allocate more before their CPU budget stops them.
- **Code that evaluates a function's source elsewhere.** Instrumented code
  passed to `new Function(f.toString())` or an inline worker no longer finds
  its mutation helper. Leave such files out of the mutated sources.

## Report consumers

The report schema remains at version 1. A timed-out mutant that recurses without
end can now report `Hit limit reached` instead of `Job deadline exceeded`. Its
outcome is still `timeout`.

## Compatibility

The [supported platforms and prerequisites](https://github.com/RuiCostafrg/oximut/blob/v2.2.0/docs/compatibility.md)
are unchanged. Use Node 26.3.1, Vitest 5.1.2 and `@vitest/coverage-v8` 5.1.2
on Ubuntu 24.04 x86-64 or arm64, or macOS 15 on Apple silicon.

## Installation

- Download the source archive or a validated platform prefix from this
  release and follow the [installation guide](https://github.com/RuiCostafrg/oximut/blob/v2.2.0/docs/install.md).
- Once npm approval is complete, run `npm install --save-dev @lotinha/oximut@2.2.0`
  and `npx oximut --version`. Keep optional dependencies enabled so npm can
  install the platform runtime.
- Once the tap update lands, run `brew install RuiCostafrg/tap/oximut` for
  a new installation or `brew upgrade oximut` for an existing one.
- On Ubuntu x86-64, pin the [GitHub Action](https://github.com/RuiCostafrg/oximut/blob/v2.2.0/docs/distribution.md#github-action)
  to the full commit SHA of the `v2.2.0` tag and set its `version` input to
  `2.2.0`.
