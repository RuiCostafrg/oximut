# Oximut 2.4.0

Oximut 2.4.0 creates mutants for regexes that it used to skip, and fixes two
bugs. **Your mutation score can change**, up or down, if your code has such
regexes. Commands and defaults do not change.

## Why scores can change

Both changes are in [#191](https://github.com/RuiCostafrg/oximut/pull/191):

- **More regex mutants.** A regex with the `u` or `v` flag and `\n`, `\t`, `\r`
  or `\f` outside a character class, such as `/\r?\n/u`, got no mutants at all,
  and the report did not say so. It now gets the same mutants as other regexes.
  Any that your tests do not catch are reported as survived.
- **Fewer mutants that could only fail.** Some mutants of `new RegExp("...")`
  were not valid syntax. They always threw an error, so they counted as killed.
  They are now left out, and a diagnostic says so. This applies when the flags
  are absent or a string literal and the original pattern is valid.

## Fixes

- **Large projects are no longer blocked by missing source maps**
  ([#193](https://github.com/RuiCostafrg/oximut/pull/193)). When the mutated
  files and their source maps took more than about 7 MiB, the coverage run had
  no source maps. A test that checks the line or column of an error then failed,
  and no mutant ran. The maps now travel in a private temporary file. If you used
  `--no-test-selection` only to avoid this, you can remove it.
- **Ctrl-C leaves no temporary folders behind**
  ([#192](https://github.com/RuiCostafrg/oximut/pull/192)). Oximut now removes
  everything it created in the system's temporary directory.
- The folder for coverage data is now readable only by you, as documented.

## Known limits

- With `--execution fresh`, a single module too large for one request gives an
  error for each of its mutants, instead of being refused before the run.
- **A finite but extremely long loop can be reported as a timeout.** Setting
  `--timeout-ms` or `--timeout-constant-ms` turns off the limit that does this.
- **Code that evaluates a function's source elsewhere.** Instrumented code
  passed to `new Function(f.toString())` or an inline worker does not find its
  mutation helper. Leave such files out of the mutated sources.

## Custom adapters and report consumers

The report schema remains at version 1. A coverage request can now name a file
with source maps in the new field `coverageMaps`. A custom adapter that ignores
it works as before: error positions in that run are then wrong. See
[the format](https://github.com/RuiCostafrg/oximut/blob/v2.4.0/docs/m3.md#coverage-at-scale).

## Compatibility

The [supported platforms and prerequisites](https://github.com/RuiCostafrg/oximut/blob/v2.4.0/docs/compatibility.md)
are unchanged. Use Node 26.3.1, Vitest 5.1.2 and `@vitest/coverage-v8` 5.1.2
on Ubuntu 24.04 x86-64 or arm64, or macOS 15 on Apple silicon.

## Installation

- Download the source archive or a validated platform prefix from this
  release and follow the [installation guide](https://github.com/RuiCostafrg/oximut/blob/v2.4.0/docs/install.md).
- Once npm approval is complete, run `npm install --save-dev @lotinha/oximut@2.4.0`
  and `npx oximut --version`. Keep optional dependencies enabled so npm can
  install the platform runtime.
- Once the tap update lands, run `brew install RuiCostafrg/tap/oximut` for
  a new installation or `brew upgrade oximut` for an existing one.
- On Ubuntu x86-64, pin the [GitHub Action](https://github.com/RuiCostafrg/oximut/blob/v2.4.0/docs/distribution.md#github-action)
  to the full commit SHA of the `v2.4.0` tag and set its `version` input to
  `2.4.0`.
