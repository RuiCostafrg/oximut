# Oximut 2.4.1

Oximut 2.4.1 fixes bugs and makes parts of a run faster. **Your mutation score
can change**, up or down, because some mutants used to get a wrong result.
Commands and defaults do not change.

## Why scores can change

- **Some surviving mutants were reported as timeouts**
  ([#226](https://github.com/RuiCostafrg/oximut/pull/226)). After the tests,
  Oximut checks for processes they left behind. If the time ran out during that
  check, a mutant whose tests had all passed became a `timeout`, which counts as
  detected. It is now reported as `survived`.
- **A mutant could be tested with another mutant's generated file**
  ([#225](https://github.com/RuiCostafrg/oximut/pull/225)). This happened with
  two or more workers when tests write a module and then import it. Oximut now
  loads such a file again after it changes. Some cases remain, see
  [Known limits](#known-limits).

## Runs that failed or got stuck

- **One long regex no longer blocks the run**
  ([#219](https://github.com/RuiCostafrg/oximut/pull/219)). A regex with hundreds
  of mutants made the prepared file too deeply nested to load, and every mutant
  of every file was skipped. Such a file now gets a separate copy for each
  mutant, which is slower for that file. A diagnostic says so.
- **Prepared files of about 4 to 7 MiB now work**
  ([#222](https://github.com/RuiCostafrg/oximut/pull/222)). All their mutants
  used to end as `infrastructure-error`.
- **A mutant that is too large no longer takes the others down**
  ([#228](https://github.com/RuiCostafrg/oximut/pull/228)). A request over 8 MiB
  stopped the run. Now only that mutant is an `infrastructure-error`. The error
  gives its size and the limit, and it never counts as detected.
- **A worker could wait for its start message until it timed out**
  ([#220](https://github.com/RuiCostafrg/oximut/pull/220)).
- **Stopping the npm command right after it starts now works properly**
  ([#205](https://github.com/RuiCostafrg/oximut/pull/205)). A signal in that short
  moment ended the launcher without being passed on.

## Speed and memory

- **Warm caches load much faster.** Cache files are now read in blocks, and hold
  the prepared code of a file once instead of once per mutant
  ([#196](https://github.com/RuiCostafrg/oximut/pull/196),
  [#199](https://github.com/RuiCostafrg/oximut/pull/199)). In a synthetic project
  with 1,500 mutants, a baseline-only run with a warm cache went from about 102
  to about 8 seconds. That was on one slow Arm machine; expect less elsewhere.
- Mutants need less memory and processor time to create, and choosing the tests
  for each mutant is faster in projects with many tests.
- Fast worker starts on macOS no longer switch themselves off at random
  ([#211](https://github.com/RuiCostafrg/oximut/pull/211)).
- Warm worker templates are built only when enough mutants share them, and they
  are shared even when Vitest orders the same test files differently
  ([#221](https://github.com/RuiCostafrg/oximut/pull/221),
  [#230](https://github.com/RuiCostafrg/oximut/pull/230)). The order in which your
  tests run does not change.
- On slow machines, checking memory use no longer keeps the scheduler busy all
  the time ([#229](https://github.com/RuiCostafrg/oximut/pull/229)).

## Security

The published packages contain `minimatch` 11.0.25 instead of 11.0.10, which has
a [known vulnerability](https://github.com/advisories/GHSA-p9q2-3w37-w9wr). Oximut
does not load it when it runs
([#223](https://github.com/RuiCostafrg/oximut/pull/223)).

## Known limits

- **Mutants that run at the same time share your project folder.** If their
  tests write the same file at the same moment, they can still read each other's
  version. Use `--workers 1` to avoid this. See
  [all remaining cases](https://github.com/RuiCostafrg/oximut/blob/v2.4.1/docs/native-coordinator.md).
- **A finite but extremely long loop can be reported as a timeout.** Setting
  `--timeout-ms` or `--timeout-constant-ms` turns off the limit that does this.
- **Code that evaluates a function's source elsewhere.** Instrumented code
  passed to `new Function(f.toString())` or an inline worker does not find its
  mutation helper. Leave such files out of the mutated sources.

## Compatibility

The report schema remains at version 1. The
[supported platforms and prerequisites](https://github.com/RuiCostafrg/oximut/blob/v2.4.1/docs/compatibility.md)
are unchanged. Use Node 26.3.1, Vitest 5.1.2 and `@vitest/coverage-v8` 5.1.2
on Ubuntu 24.04 x86-64 or arm64, or macOS 15 on Apple silicon.

## Installation

- Download the source archive or a validated platform prefix from this
  release and follow the [installation guide](https://github.com/RuiCostafrg/oximut/blob/v2.4.1/docs/install.md).
- Once npm approval is complete, run `npm install --save-dev @lotinha/oximut@2.4.1`
  and `npx oximut --version`. Keep optional dependencies enabled so npm can
  install the platform runtime.
- Once the tap update lands, run `brew install RuiCostafrg/tap/oximut` for
  a new installation or `brew upgrade oximut` for an existing one.
- On Ubuntu x86-64, pin the [GitHub Action](https://github.com/RuiCostafrg/oximut/blob/v2.4.1/docs/distribution.md#github-action)
  to the full commit SHA of the `v2.4.1` tag and set its `version` input to
  `2.4.1`.
