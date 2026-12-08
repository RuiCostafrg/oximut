# Oximut 1.1.1

Oximut 1.1.1 is a patch release that improves macOS execution and memory,
narrows test selection, adds a StrykerJS-style hit limit, and cuts helper and
controller memory. It carries forward the 1.1.0 distribution and behavior. The
supported contract is Linux x86-64 and Linux arm64 with glibc 2.39, and macOS 15
on Apple silicon (arm64), with Node 26.3.1 and Vitest 5.1.2. macOS on Intel and
Windows are not supported. See the
[compatibility contract](https://github.com/RuiCostafrg/oximut/blob/v1.1.1/docs/compatibility.md)
for prerequisites and limits.

## What you must know before upgrading

- **The npm main package ships for the first time since 1.0.1.** The npm main
  package `@lotinha/oximut` was not published for 1.1.0, so npm `latest` stayed
  1.0.1; 1.1.1 is the first npm release of the main package that uses the
  per-platform packages. Installing it selects `@lotinha/oximut-linux-x64`,
  `@lotinha/oximut-linux-arm64` or `@lotinha/oximut-darwin-arm64` for the host.
  Do not install with `--omit=optional`: without the platform package `oximut`
  exits with an error that names the missing package.
- **Vitest 5.1.2 is required.** The adapter accepts exactly one Vitest version,
  so upgrade `vitest` and `@vitest/coverage-v8` together to 5.1.2.
- **A rolling lane now has a hit limit.** A mutant lexically inside a loop
  (`for`, `while`, `do while` and similar) that takes its mutated branch more than `max(100 x baseline evaluations, 100000)` times exits at once and is
  reported as a `timeout` with `Hit limit reached`, as StrykerJS does with its
  hit limit. Before, an infinite-loop mutant held its lane for the 1 s CPU
  budget or the wall-clock deadline. The outcome class is unchanged.
- **Selection runs fewer tests, with the same fallbacks.** Mutants evaluated
  outside a test now run only the files whose baseline worker evaluated them,
  and a test that shares a covering test's full name runs with it. Paired runs
  kept every mutant outcome identical on pathe, std-env and tslog, and es-toolkit's
  final outcome maps were equal; the full-suite fallbacks are unchanged.
- **macOS lane forks and zygote exits have opt-outs.** On macOS arm64 a lane
  fork leaves V8's JIT code range out of the child and rebuilds it at the same
  address; `OXIMUT_JIT_FORK=0` turns it off, and Linux forks are unchanged. On
  every platform, a zygote worker on the one-controller-per-worker path (the
  mutants that need the whole suite) now exits at its result instead of running
  the stop handshake; `OXIMUT_ZYGOTE_FAST_EXIT=off` restores the stock stop
  there. Shared rolling-lane workers already exited at their result.

## Changes since 1.1.0

- **Vitest 5.1.2 (#139).** `vitest` and `@vitest/coverage-v8` move from 5.1.1
  to 5.1.2 together, because they pin each other as exact peers. The adapter's
  version guards, contract test, benchmark toolchain check, comments and current
  docs move to 5.1.2; historical records and release notes are untouched. The
  regenerated lockfile also moves Vite 8.3.8 to 8.4.1.
- **macOS large projects keep their time limit (#142).** The reported `es-toolkit`
  failures were not an exit hang: the mutation phase took 1718 s on macOS
  against 422 s on Linux x64, so the harness's 1800 s timeout fired. Rolling
  lanes were lost after about 200 s because memory admission counted the
  controller's own resident memory twice, and each lane CPU reading ran a
  synchronous `ps` on the controller's event loop. macOS now keeps a rolling
  batch at its admitted width while its controller is alive, and the zygote
  addon reads `cpuTicks` and `childPids` through libproc, with `ps` as the
  fallback. Linux behavior is unchanged. In the rerun cell, wall fell from the
  1800 s timeout to 668 s and the run completed with no infrastructure errors.
- **Cheaper macOS lane forks and lower resident memory (#143).** XNU does not
  copy-on-write `MAP_JIT` memory, so every fork walked V8's 256 MiB code range.
  The macOS arm64 lane fork now leaves that range out of the child and rebuilds
  it at the same address from the pages in use (20 to 46 per fork), falling back
  to a plain fork. The CLI returns freed memory to the system, macOS keeps no
  idle precollect templates (Linux kept two until #147 reduced it to one), and
  benchmarks report macOS `phys_footprint` (dirty and compressed anonymous memory,
  without shared clean file-backed pages) beside summed RSS as a reference
  figure; the memory target stays summed RSS. Paired on one runner, the JIT fork alone
  was 0.937 wall, 0.935 CPU and 0.757 system CPU of the plain fork; the whole
  change set was 0.996 wall and 0.979 CPU of `main` plus #142, with peak summed
  RSS at 0.78x to 0.89x. As a whole, it buys memory and system CPU, not
  measurable wall. Linux runtime behavior is unchanged.
- **Precise test selection (#145).** Tests that share a covering test's full
  name now run together instead of dragging in their whole file, and a mutant
  evaluated outside a test runs the whole of the files whose baseline worker
  evaluated it, not the whole suite. It falls back to the full suite when a file
  cannot be named. On pathe, planned test executions fell from 173k to 41k and
  executed tests from 95k to 10k, with identical outcomes for all 498 mutants.
  Paired runs made pathe and es-toolkit about 30% faster, left std-env and tslog
  flat and memory unchanged, and kept outcomes identical on pathe, std-env and
  tslog. es-toolkit's final outcome maps were equal despite the three
  `Math.random`-based mutants that flip between rounds on base and head alike.
- **Hit limit for looping lanes (#146).** The instrumented baseline counts
  mutant evaluations, and only a switch lexically inside a loop counts its hits.
  A rolling lane that exceeds the limit exits and reports `timeout`, as
  StrykerJS reports its hit limit. Outcome hashes stayed identical between base
  and head, and timeout counts were equal. Paired results include tslog at 0.937
  wall / 0.923 CPU and es-toolkit-no-globalthis at 0.772 wall / 0.784 CPU; ufo
  and colord-scale were flat on wall and CPU.
- **Fewer resident helper processes (#147).** Summed RSS counts every helper in
  full, and on `main` up to five idle templates (70 to 95 MiB each) plus the
  67 MiB general zygote were 40 to 55% of the peak on hookable, pathe, tslog and
  ufo. The scheduler orders lanes across the queue by the helper that serves
  them, keeps one template instead of two, and retires the general zygote when
  no remaining lane needs it, starting it again for a later mutant. Paired
  against `main`, summed RSS ran 0.73 to 0.88 across the Linux and macOS
  two-worker cells with wall flat or better.
- **Lower lane latency (#148).** A zygote worker is killed once every run and
  collect sent to it is answered, and Oximut answers Vitest's stop locally
  instead of running the teardown handshake. This covers the
  one-controller-per-worker path that runs every mutant needing the whole suite;
  shared lane workers already exited at their result. Paired runs put std-env
  wall at 0.867 on macOS and 0.946 on Linux, with tslog, pathe and ufo neutral.
  `OXIMUT_ZYGOTE_FAST_EXIT=off` restores the stock stop.
- **Lower peak memory on macOS (#151, #155).** The CLI now unmaps its freed
  blocks of 32 KiB or more on macOS instead of leaving them resident, and a
  controller started for a lane batch no longer receives every lane spelled out.
  The adapter also loads pre-stripped, avoiding the resident WebAssembly parser
  that Node uses for TypeScript stripping (25 to 30 MiB), and reclaims heap
  pages between rolling lanes with a last-resort collection, at most every 2 s
  and 1% of the time. The stripped adapter and the collection apply on Linux
  too. Paired macOS summed RSS was 0.913
  for colord-scale, 0.910 for ufo, 0.832 for tslog and 0.919 for
  es-toolkit-no-globalthis of the preceding `main`; Linux was 0.978, 0.959,
  0.934 and 0.983. The collections cost es-toolkit-no-globalthis 1 to 2.5%
  wall, inside the gate's tolerances.
- **Benchmarks (#156).** The README [Performance](https://github.com/RuiCostafrg/oximut/blob/v1.1.1/README.md#performance)
  section now reports the 2026-12-08 three-platform results. Peak summed RSS
  meets the 0.80x target in 6 of 7 macOS cells and 12 of 14 cells on each Linux
  platform, up from 2 of 7 and 11 of 14; CPU is met in all 35 cells; wall is met
  in 12 of 14 cells on each Linux platform and 5 of 7 on macOS. `std-env` is the
  only project that misses summed RSS on every platform. `colord-scale`, with
  identical outcomes for all 206 mutants, runs at 0.285/0.244 wall, 0.256/0.211
  CPU and 0.700/0.548 summed RSS at 2 and 4 workers.

CI and benchmark-only work (#137, #140, #141, #144, #149, #150, #157 and the
dependency updates) is not described here.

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

- Follow the [source install guide](https://github.com/RuiCostafrg/oximut/blob/v1.1.1/docs/install.md)
  with the curated archive attached to this release.
- Once npm publication is complete, install `@lotinha/oximut@1.1.1` and run
  `npx oximut --version`. The command is `oximut`; the package name is scoped
  because npm blocks the unscoped `oximut` as too similar to an existing
  package. npm selects `@lotinha/oximut-linux-x64`,
  `@lotinha/oximut-linux-arm64` or `@lotinha/oximut-darwin-arm64` for the host.
- Once the tap formula is published, install with `brew install RuiCostafrg/tap/oximut`.
  The formula supports Linux Intel, Linux ARM and macOS on Apple silicon; on
  macOS Intel it stops with an explanation.
- The [GitHub Action](https://github.com/RuiCostafrg/oximut/blob/v1.1.1/docs/distribution.md#github-action)
  installs an explicitly pinned release on Linux x86-64 and verifies its
  provenance.

Resource admission uses periodic process-memory samples; macOS reports resident
size rather than Linux Pss. See the
[resource contract](https://github.com/RuiCostafrg/oximut/blob/v1.1.1/docs/m5.md)
for its limits and the
[support policy](https://github.com/RuiCostafrg/oximut/blob/v1.1.1/SUPPORT.md)
for reporting a reproducible problem.
