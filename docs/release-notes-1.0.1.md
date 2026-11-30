# Oximut 1.0.1

Oximut 1.0.1 is a patch release for the 1.0.0 distribution. It keeps the same
supported contract: Ubuntu 24.04 x86-64 with glibc 2.39, Node 26.3.1 and
Vitest 5.1.0. See the
[compatibility contract](https://github.com/RuiCostafrg/oximut/blob/v1.0.1/docs/compatibility.md)
for prerequisites and limits.

## What you must know before upgrading

- **Mutants are selected per test by default.** A mutant now runs only the
  tests that cover it, not every test of each file it touches. Like StrykerJS
  `perTest`, this can miss a later test that observes state changed by a
  covering test without hitting the mutant, and a covering test that depends on
  state built by an earlier non-covering test can fail without the mutant. Pass
  `--test-selection-granularity file` for the conservative whole-file
  behavior.
- **Default mutant counts are about four times higher.** Eight new mutator
  families are on by default, so a default run generates many more mutants
  than 1.0.0 did (ufo 162 to 644, tslog 240 to 847 on the benchmark corpus).
  Scores and run times are not comparable with 1.0.0 runs. Pin the families you
  want with `--mutators` to keep the 1.0.0 mutant set.
- **Timeouts still count as detected,** as in 1.0.0, and keep their own
  `timeout` verdict in the report. The new CPU budget (below) changes which
  looping mutants are stopped early, not how a timeout is scored.

## Changes since 1.0.0

- **Per-test selection by default (#115).** `--test-selection-granularity
  test|file` chooses how finely baseline coverage selects tests (default
  `test`). Hooks and collection are unchanged and the other tests are
  reported as skipped. A passing run must report exactly the selected tests as
  passed, so a filter that did not apply is an infrastructure error, never a
  survivor. A file whose tests all cover the mutant, a file with duplicate test
  names, and a mutant with more than 20,000 covering tests fall back to the
  whole file, with the reason recorded. Deadlines count a file's fixed cost
  plus only the selected tests' baseline time.
- **Structural mutator families (#116).** Adds `string-literal`,
  `array-declaration`, `object-literal`, `conditional-expression`,
  `block-statement`, `optional-chaining`, `method-expression` and
  `arrow-function`, modelled on the StrykerJS operators of the same names. On
  the matched benchmark corpus the mutant counts are now within a few percent
  of StrykerJS's. Regular expressions are not supported. The
  [mutation operators](https://github.com/RuiCostafrg/oximut/blob/v1.0.1/docs/compatibility.md#mutation-operators)
  table lists every replacement, exclusion and difference from Stryker. Mutants
  of the existing families keep their ids.
- **Lane CPU-budget timeouts (#117).** A mutant that runs as a lane of the
  shared controller is stopped as a `busy` timeout once its worker has used the
  CPU time of its tests times `--timeout-factor` plus one second, instead of
  holding a worker for the whole wall deadline. An explicit `--timeout-ms` or
  `--timeout-constant-ms` turns the budget off. Files that only read `process`
  (for example `process.cwd()`) are now switched into the shared lanes instead
  of falling back to static mutants.
- **Precollect templates only where they pay off (#118).** The controller
  builds a precollect template for a test-file set only when at least 6 lanes
  of a batch need it. Other lanes take the ordinary zygote path with the same
  outcomes. `OXIMUT_PRECOLLECT_MIN_LANES` overrides the minimum.
- **Lower peak memory (#119).** A switched file's module and source map exist
  once, not once per mutant. Templates are retired as soon as their last lane
  has finished. The young generation of the controller and the fork workers is
  capped at 8 MiB per semi-space; set `OXIMUT_MAX_SEMI_SPACE_MIB` to change it
  (0 restores Node's default; a V8 flag you pass yourself wins). The benchmark
  harness now samples proportional set size (Pss) for both tools. On the
  benchmark corpus peak Pss against StrykerJS is 0.25 to 0.91 times.
- **Internal.** #120 pins the matched benchmark to arithmetic mutants, and the
  perf-gate and compare workflows build each side with its own dependencies
  (#122). Neither changes the shipped tool.

## Measured against StrykerJS

Wall time of Oximut divided by StrykerJS at matched mutation scope, with the
default flags and 2 or 4 workers, from the benchmark workflow on GitHub-hosted
runners:

| project | wall ratio |
| --- | ---: |
| hookable | 0.24 |
| ufo | 0.31 |
| colord-scale | 0.32 |
| pathe | 0.47 |
| tslog | about 0.5 |
| es-toolkit (no globalThis) | 0.49 to 0.60 |

These are host- and corpus-specific CI measurements, not a performance
guarantee for other projects or hardware. Each run lands on whatever runner
CPU GitHub assigns, so compare ratios, not seconds. The method is in
[benchmarks](https://github.com/RuiCostafrg/oximut/blob/v1.0.1/docs/benchmarks.md).

## Installation

The GitHub Release contains the source archive, validated Linux prefix,
checksums, provenance, and installation evidence. The npm and Homebrew
channels use the same validated prefix. Release channels may become available
at different times as their own checks and publication complete.

- Follow the [source install guide](https://github.com/RuiCostafrg/oximut/blob/v1.0.1/docs/install.md)
  with the curated archive attached to this release.
- Once npm publication is complete, install `@lotinha/oximut@1.0.1` and run
  `npx oximut --version`. The command is `oximut`; the package name is scoped
  because npm blocks the unscoped `oximut` as too similar to an existing
  package.
- Once the tap formula is published, install with `brew install RuiCostafrg/tap/oximut`.
- The [GitHub Action](https://github.com/RuiCostafrg/oximut/blob/v1.0.1/docs/distribution.md#github-action)
  installs an explicitly pinned release and verifies its provenance.

Resource admission uses periodic process-memory samples. See the
[resource contract](https://github.com/RuiCostafrg/oximut/blob/v1.0.1/docs/m5.md)
for its limits and the
[support policy](https://github.com/RuiCostafrg/oximut/blob/v1.0.1/SUPPORT.md)
for reporting a reproducible problem.
