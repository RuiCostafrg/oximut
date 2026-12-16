# Oximut 1.2.0

Oximut 1.2.0 is a minor release. Mutation switching now works in source files
that bind their own `process`, which speeds up projects such as `std-env` that
previously fell back to individual static mutants. It carries forward the 1.1.1
distribution and behavior. The supported contract is Linux x86-64 and Linux arm64
with glibc 2.39, and macOS 15 on Apple silicon (arm64), with Node 26.3.1 and
Vitest 5.1.2. macOS on Intel and Windows are not supported. See the
[compatibility contract](https://github.com/RuiCostafrg/oximut/blob/v1.2.0/docs/compatibility.md)
for prerequisites and limits.

## What you must know before upgrading

- **Files that bind a local `process` are now switched.** The mutant selector
  reads `globalThis.process.env.OXIMUT_ACTIVE_MUTANT` instead of the free
  identifier `process`. Before, a file with any `process` binding (an import
  such as `import process from "node:process"`, a parameter or a declaration)
  ran every mutant as its own static transform, with no shared module and one
  controller per mutant. Such files now share one switched transform. Mutant
  outcomes are unchanged on the outcome parity corpus.
- **New fallback rules.** A file still uses individual static mutants when it
  writes the identifier `process`, replaces or deletes `process.env`,
  `globalThis.process` or `globalThis.process.env` (also through
  `Object.assign`, `Object.defineProperty`, `Object.defineProperties`,
  `Object.setPrototypeOf`, `Reflect.set`, `Reflect.defineProperty`,
  `Reflect.deleteProperty` or `Reflect.setPrototypeOf`), binds or replaces
  `globalThis`, names `__oximut_active__` or `OXIMUT_ACTIVE_MUTANT`, or contains
  a `with` statement. The diagnostic now reads "mutation switching fallback: a
  rewritten process or process.env, a shadowed or rewritten globalThis, a
  reserved selector name or variable, or a with statement may interfere with the
  Node selector; using fresh static mutants". Aliases such as
  `const g = globalThis; g.process = x` are not tracked, as before.
- **Vitest 5.1.2 is still required**, with `@vitest/coverage-v8` 5.1.2.

## Changes since 1.1.1

- **Switching for files that bind `process` (#160).** unjs/std-env's
  `src/agents.ts` imports a local `process`, so all 99 of its mutants took the
  static path: about 100 coordinator jobs instead of 3. With the fix, std-env
  on Linux x64 runs at 0.400x/0.367x of StrykerJS's wall time at 2/4 workers,
  down from 0.569x/0.643x, and at 0.547x/0.437x of its summed RSS, down from
  0.877x/1.068x. Every outcome parity project keeps its outcome hash.
- **Benchmarks (#161).** The README
  [Performance](https://github.com/RuiCostafrg/oximut/blob/v1.2.0/README.md#performance)
  section reports the 2026-12-10 three-platform results on the 1.2.0 code. The
  wall, CPU and summed RSS targets (0.50x, 0.80x and 0.80x of StrykerJS) are
  met in all 42 Linux x64 cells, 39 of 42 Linux arm64 cells and 20 of 21 macOS
  cells. The three arm64 misses are ufo cells whose intervals cross a target;
  a rerun of both ufo cells on the same commit met every target. The macOS miss
  is std-env's wall interval, 0.453 [0.371, 0.573], on the 3-CPU runner.
- **npm trusted publishing (#159).** The publish workflow signs in to npm
  through GitHub OIDC with no token and can only stage packages; the maintainer
  approves each staged package with 2FA.

## Not supported

macOS on Intel and Windows are not released. musl-based Linux has no prebuilt
package and the install fails with a missing platform package error. The GitHub
Action still installs releases for Linux x86-64 only.

## Installation

The GitHub Release contains the source archive, one validated prefix per
platform, checksums, provenance, and per-platform installation evidence. The
npm and Homebrew channels use the same validated prefixes. Release channels may
become available at different times as their own checks and publication
complete.

- Follow the [source install guide](https://github.com/RuiCostafrg/oximut/blob/v1.2.0/docs/install.md)
  with the curated archive attached to this release.
- Once npm publication is complete, install `@lotinha/oximut@1.2.0` and run
  `npx oximut --version`. The command is `oximut`; the package name is scoped
  because npm blocks the unscoped `oximut` as too similar to an existing
  package. npm selects `@lotinha/oximut-linux-x64`,
  `@lotinha/oximut-linux-arm64` or `@lotinha/oximut-darwin-arm64` for the host.
  Do not install with `--omit=optional`.
- Once the tap formula is published, install with `brew install RuiCostafrg/tap/oximut`.
  The formula supports Linux Intel, Linux ARM and macOS on Apple silicon; on
  macOS Intel it stops with an explanation.
- The [GitHub Action](https://github.com/RuiCostafrg/oximut/blob/v1.2.0/docs/distribution.md#github-action)
  installs an explicitly pinned release on Linux x86-64 and verifies its
  provenance.

Resource admission uses periodic process-memory samples; macOS reports resident
size rather than Linux Pss. See the
[resource contract](https://github.com/RuiCostafrg/oximut/blob/v1.2.0/docs/m5.md)
for its limits and the
[support policy](https://github.com/RuiCostafrg/oximut/blob/v1.2.0/SUPPORT.md)
for reporting a reproducible problem.
