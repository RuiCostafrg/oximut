# Oximut roadmap

Oximut 2.6.0 supports Linux x86-64 (glibc), Linux arm64 (glibc) and macOS 15 on
Apple silicon (arm64), with Node 26.15.1 or 24.24.0 and Vitest 5.1.2. The
[compatibility contract](compatibility.md) is the source of truth for
prerequisites and limits.

## Shipped

- **1.0.0** — the first stable release, for Ubuntu 24.04 x86-64. It added the
  equality, logical, unary, update and assignment operator families, counted
  timed-out mutants as detected with a separate `timeout` verdict, and improved
  selection on large suites. See the
  [1.0.0 release notes](release-notes-1.0.0.md).
- **1.0.1** — per-test selection by default, eight structural mutator families
  (string, array, object, conditional, block, optional chaining, method and
  arrow), CPU-budget timeouts for shared lanes, a precollect threshold, and
  lower peak memory. See the [1.0.1 release notes](release-notes-1.0.1.md).
- **1.1.0** — prebuilt Linux arm64 and macOS arm64 packages alongside Linux
  x86-64. npm ships the `@lotinha/oximut` launcher plus
  `@lotinha/oximut-linux-x64`, `@lotinha/oximut-linux-arm64` and
  `@lotinha/oximut-darwin-arm64`, and the Homebrew formula covers all three.
  It also adds the regex mutator family, lowers controller memory, and gives
  macOS a four-second controller close budget. See the
  [1.1.0 release notes](release-notes-1.1.0.md).
- **1.1.1** — lower macOS memory, Vitest 5.1.2 and other fixes; see the
  [1.1.1 release notes](release-notes-1.1.1.md). It is the first release staged
  on npm through trusted publishing (GitHub OIDC, no token); the maintainer
  still approves each staged package with 2FA.
- **1.2.0** — mutation switching for source files that bind their own `process`
  (an import, a parameter or a declaration), which used to fall back to
  individual static mutants; std-env now meets every Linux target. See the
  [1.2.0 release notes](release-notes-1.2.0.md).
- **2.0.0** — the instrumented suite runs first and the original suite no longer
  runs by default; `--original-baseline` restores the 1.x order and test-count
  check. See the [2.0.0 release notes](release-notes-2.0.0.md).
- **2.1.0** — a killed mutant no longer imports its remaining test files, and
  large projects need fewer baseline runs. See the
  [2.1.0 release notes](release-notes-2.1.0.md).
- **2.2.0** — instrumented modules are much smaller, and mutants that recurse
  without end or hang a test are stopped sooner. See the
  [2.2.0 release notes](release-notes-2.2.0.md).
- **2.3.0** — mutants that leave a loop running in unmutated code are stopped
  early, which lowers peak memory on large projects. See the
  [2.3.0 release notes](release-notes-2.3.0.md).
- **2.3.1** — bug fixes: some mutants that were wrongly counted as detected no
  longer are, and more source files can be mutated safely. See the
  [2.3.1 release notes](release-notes-2.3.1.md).
- **2.4.0** — more regex mutants, source maps in the coverage run of large
  projects, and no temporary folders left after Ctrl-C. See the
  [2.4.0 release notes](release-notes-2.4.0.md).
- **2.4.1** — bug fixes: large files and long regexes no longer stop a run,
  mutants mix up generated files less often, and warm caches load faster. See the [2.4.1 release notes](release-notes-2.4.1.md).
- **2.5.0** — moves the required Node to 26.15.1. See the
  [2.5.0 release notes](release-notes-2.5.0.md).
- **2.6.0** — also supports Node 24.24.0, so projects on Node 24 can use Oximut.
  See the [2.6.0 release notes](release-notes-2.6.0.md).

## Next

- **Keep Vitest current.** Oximut requires Vitest 5.1.2; check each new Vitest
  release against the outcome parity corpus before moving the pin.
- **Investigate the macOS adapter hang.** A macOS adapter hang has not been
  reproduced. The adapter test run now has an explicit per-test timeout so a
  hanging test fails by name; find and fix the underlying cause.

## Not planned unless requested

- Windows.
- macOS x64 (Intel).
- Linux on musl, including Alpine.

These platforms have no prebuilt package. The npm launcher exits with an
explanation, and a missing platform package is named in the error. Supporting
one requires its own correctness, installer, process and resource evidence
before it is added to the compatibility matrix.

## Support claims

A support claim requires recorded evidence on the exact release revision and
artifact: the relevant correctness, installer, process-cleanup and
resource-accounting checks on that host, archived with the revision, versions,
commands and results. CI on one host, a checked-in document, or an earlier
milestone result does not establish support for another host. Add a host or
version to the compatibility matrix only after that evidence exists.
