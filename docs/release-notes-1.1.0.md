# Oximut 1.1.0

Oximut 1.1.0 is a minor release that adds Linux arm64 and macOS on Apple
silicon to the prebuilt distribution and carries forward the 1.0.1 behavior.
The supported contract is Linux x86-64 and Linux arm64 with glibc 2.39, and
macOS 15 on Apple silicon (arm64), with Node 26.3.1 and Vitest 5.1.1. macOS on
Intel and Windows are not supported. See the
[compatibility contract](https://github.com/RuiCostafrg/oximut/blob/v1.1.0/docs/compatibility.md)
for prerequisites and limits.

## What you must know before upgrading

- **npm installs a launcher plus one platform package.** `@lotinha/oximut` no
  longer contains the runtime. Its optional dependencies pin
  `@lotinha/oximut-linux-x64`, `@lotinha/oximut-linux-arm64` and
  `@lotinha/oximut-darwin-arm64` to the same version, and npm installs the one
  that matches the host. Do not install with `--omit=optional`: without the
  platform package `oximut` exits with an error that names the missing package.
  Unsupported platforms (macOS Intel, Windows and musl-based Linux) fail with
  an explanation. The `oximut` command is unchanged.
- **The regex mutator family is on by default.** Regex-heavy projects generate
  more mutants than they did with 1.0.1, so scores and run times are not
  comparable across the two releases. Select the families you want with
  `--mutators` to keep the 1.0.1 mutant set.
- **The controller starts with smaller V8 old-generation flags.** The defaults
  change memory use and a small amount of CPU time, not mutant outcomes. Set
  `OXIMUT_INITIAL_OLD_SPACE_MIB` or `OXIMUT_HEAP_GROWING_PERCENT` to override
  them; a flag of the same name in `NODE_OPTIONS` wins. Only the shared
  controller takes the flags; lanes are unchanged.
- **macOS gets a four-second controller close budget.** Linux keeps its
  one-second budget, and Linux runtime behavior is unchanged. The longer macOS
  budget fixes intermittent `Controller did not close` failures, and close
  failures now name the phase and elapsed time.

## Changes since 1.0.1

- **Linux arm64 and macOS arm64 (#129, #130).** Prebuilt packages now cover
  Linux x86-64 (glibc), Linux arm64 (glibc) and macOS 15 on Apple silicon
  (arm64), alongside the existing source install. The npm layout is now the
  launcher `@lotinha/oximut` plus the three runtime packages above; the Homebrew
  formula covers all three with `on_linux` Intel and ARM blocks and an
  `on_macos` ARM block. The release workflow builds the source archive once,
  qualifies it on a native runner of each platform, then assembles the npm
  packages, formula and checksums. #129 adds the macOS runtime: libproc process
  discovery and RSS accounting in place of `/proc` and Pss, identity rechecks
  before signaling, kqueue exit waits, and a running zygote and watchdog. macOS
  has no `/proc`, `PR_SET_CHILD_SUBREAPER` or pidfd; the
  [platform support](https://github.com/RuiCostafrg/oximut/blob/v1.1.0/docs/compatibility.md#platform-support)
  section lists the substitutions and their limits.
- **Regex mutator family (#131).** Adds the seventeenth default family,
  `regex`, ported from weapon-regex level 1 and named `Regex` as in Stryker. It
  mutates regex literals and `new RegExp("...")` pattern strings: removes `^`
  and `$`, flips character classes (`[abc]` to `[^abc]`), predefined classes
  (`\d`/`\D`, `\w`/`\W`, `\s`/`\S`, `\v` to `\V`), Unicode properties (`\p` to
  `\P` with `u`/`v`), removes quantifiers, and negates lookarounds (`(?=` to
  `(?!`, `(?<=` to `(?<!`). A pattern the ported parser rejects emits no
  mutants. The [mutation operators](https://github.com/RuiCostafrg/oximut/blob/v1.1.0/docs/compatibility.md#mutation-operators)
  table lists every replacement and exclusion.
- **Lower controller memory (#132).** The shared controller starts with
  `--initial-old-space-size=16 --heap-growing-percent=100`. On the benchmark
  corpus the controller peaked near 300 MiB instead of 430 to 470 MiB, at about
  1% more CPU time, and total peak memory fell as well. `OXIMUT_INITIAL_OLD_SPACE_MIB`
  and `OXIMUT_HEAP_GROWING_PERCENT` override the values (0 leaves V8's own); a
  flag of the same name in `NODE_OPTIONS` is never overridden. Lanes, templates
  and the zygote are unchanged, and outcome hashes are identical.
- **macOS reliability (#134).** A controller that acknowledged `close` and
  disconnected got one second to disappear, which macOS teardown intermittently
  exceeded and the CLI reported as a hung controller. macOS now gets four
  seconds; Linux stays at one. Close failures name the phase and elapsed time,
  and the macOS test helpers see processes through `ps`. The adapter test run
  has an explicit per-test timeout so a hanging test fails by name.
- **Security (#133).** The dev-only transitive `cross-spawn` dependency is
  updated to 7.1.2, clearing GHSA-ghv9-86vm-4v8m (command injection on Windows
  when spawning batch files), and the development-only `minimatch` override is
  updated to 11.0.10, clearing GHSA-cf2h-pxjq-68xw, GHSA-c859-jr93-m5j4 and
  GHSA-hqmv-qgp3-jx75. Neither is part of the shipped runtime.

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

- Follow the [source install guide](https://github.com/RuiCostafrg/oximut/blob/v1.1.0/docs/install.md)
  with the curated archive attached to this release.
- Once npm publication is complete, install `@lotinha/oximut@1.1.0` and run
  `npx oximut --version`. The command is `oximut`; the package name is scoped
  because npm blocks the unscoped `oximut` as too similar to an existing
  package. npm selects `@lotinha/oximut-linux-x64`,
  `@lotinha/oximut-linux-arm64` or `@lotinha/oximut-darwin-arm64` for the host.
- Once the tap formula is published, install with `brew install RuiCostafrg/tap/oximut`.
  The formula supports Linux Intel, Linux ARM and macOS on Apple silicon; on
  macOS Intel it stops with an explanation.
- The [GitHub Action](https://github.com/RuiCostafrg/oximut/blob/v1.1.0/docs/distribution.md#github-action)
  installs an explicitly pinned release on Linux x86-64 and verifies its
  provenance.

Resource admission uses periodic process-memory samples; macOS reports resident
size rather than Linux Pss. See the
[resource contract](https://github.com/RuiCostafrg/oximut/blob/v1.1.0/docs/m5.md)
for its limits and the
[support policy](https://github.com/RuiCostafrg/oximut/blob/v1.1.0/SUPPORT.md)
for reporting a reproducible problem.
