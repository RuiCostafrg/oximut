# Oximut 2.3.1

Oximut 2.3.1 fixes bugs. **Your mutation score can go down, and a run that used
to finish can end incomplete (exit code 2)**, because 2.3.0 counted some mutants
as detected without evidence. Commands and defaults do not change.

## Why scores can go down

A mutant that runs out of time counts as detected, because a change that makes
the tests hang has been noticed. In these cases the clock ran out for another
reason, so the mutant is now an `infrastructure-error`. It is left out of the
score, and the run is incomplete:

- **`--timeout-ms` is shorter than the tests take.** The unchanged code would
  run out of time too. A project whose only test takes 8 seconds scored 100%
  with `--timeout-ms 6000 --baseline-timeout-ms 120000`. The error now says that the limit is too short and
  about how much time the tests need. Use a longer limit, or leave
  `--timeout-ms` out: by default, Oximut works out each mutant's limit from the
  time its tests take. A mutant whose test fails within the limit is still
  `killed`.
  See [#187](https://github.com/RuiCostafrg/oximut/pull/187) and
  [the rule in detail](https://github.com/RuiCostafrg/oximut/blob/v2.3.1/docs/deadlines.md#a-limit-shorter-than-the-tests).
- **The time ran out before the test run could begin**, because Oximut was still
  reading the project's files or the test runner was still starting. Once the
  test run has been requested, running out of time counts as before.
  See [#186](https://github.com/RuiCostafrg/oximut/pull/186).

Two more fixes can change results:

- A stalled worker could count as detected when Oximut had just turned off its
  faster way of starting workers. Such a mutant now gets its second run.
- Some mutants were broken code and counted as detected because they could not
  run. They are now valid code or are no longer generated (see below).

If a CI job now exits with 2, read the errors of the `infrastructure-error`
mutants in the report. They name the cause.

## Other fixes

**Source files that did not work or behaved differently**
([#185](https://github.com/RuiCostafrg/oximut/pull/185),
[#186](https://github.com/RuiCostafrg/oximut/pull/186))

- Code without semicolons could fail to load once Oximut had prepared it.
- Optional calls behind a TypeScript cast, such as `(o?.f as F)()`, lost `this`.
- Files that use `import.meta.glob` failed to load. The arguments of
  `import.meta.glob` and `import.meta.hot.accept` now get no mutants.
- A function that declares the same name twice could fail to load. It now gets no
  `block-statement` mutant.
- Some regex mutants were invalid and stopped the whole file from loading. Those
  are now left out, and a diagnostic says so.
- Two regex mutants could share one ID.

**Test isolation** ([#186](https://github.com/RuiCostafrg/oximut/pull/186))

- A worker could evaluate the same module twice, for example when a test imports
  it by its absolute path.
- With `--isolation fresh-thread`, tests saw a `gc` function that a normal Vitest
  run does not have.

**Large runs** ([#185](https://github.com/RuiCostafrg/oximut/pull/185))

- Runs with 33 or more workers could fail because a batch was too large.

## Known limits

- With a `--timeout-ms` that is too short, an endless loop is also reported as
  `infrastructure-error`, because it cannot be told apart from slow tests.
- A `--timeout-ms` only a little longer than the tests can still be too short,
  because it also has to cover starting a worker. Leave a margin.
- **A finite but extremely long loop can be reported as a timeout.** Setting
  `--timeout-ms` or `--timeout-constant-ms` turns off the limit that does this.
- **Code that evaluates a function's source elsewhere.** Instrumented code
  passed to `new Function(f.toString())` or an inline worker does not find its
  mutation helper. Leave such files out of the mutated sources.

## Report consumers

The report schema remains at version 1. The mutants described above now have the
outcome `infrastructure-error` instead of `timeout`. Results cached by 2.3.0 are
not reused.

## Compatibility

The [supported platforms and prerequisites](https://github.com/RuiCostafrg/oximut/blob/v2.3.1/docs/compatibility.md)
are unchanged. Use Node 26.3.1, Vitest 5.1.2 and `@vitest/coverage-v8` 5.1.2
on Ubuntu 24.04 x86-64 or arm64, or macOS 15 on Apple silicon.

## Installation

- Download the source archive or a validated platform prefix from this
  release and follow the [installation guide](https://github.com/RuiCostafrg/oximut/blob/v2.3.1/docs/install.md).
- Once npm approval is complete, run `npm install --save-dev @lotinha/oximut@2.3.1`
  and `npx oximut --version`. Keep optional dependencies enabled so npm can
  install the platform runtime.
- Once the tap update lands, run `brew install RuiCostafrg/tap/oximut` for
  a new installation or `brew upgrade oximut` for an existing one.
- On Ubuntu x86-64, pin the [GitHub Action](https://github.com/RuiCostafrg/oximut/blob/v2.3.1/docs/distribution.md#github-action)
  to the full commit SHA of the `v2.3.1` tag and set its `version` input to
  `2.3.1`.
