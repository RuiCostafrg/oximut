# Install

## npm

Prebuilt packages exist for Linux x86-64 (glibc), Linux arm64 (glibc) and
macOS on Apple silicon (arm64). With Node 26.15.1 (or 24.24.0 from Oximut 2.6.0) and Python 3.11 or newer on
PATH, install into the project you want to mutation-test:

```sh
npm install --save-dev @lotinha/oximut
npx oximut --help
```

npm does not accept the unscoped name `oximut` (it is too similar to an
existing package), so the package is published as `@lotinha/oximut`. The
command is still `oximut`. `@lotinha/oximut` is a small launcher. npm also
installs the one runtime package for your platform from its optional
dependencies (`@lotinha/oximut-linux-x64`, `@lotinha/oximut-linux-arm64` or
`@lotinha/oximut-darwin-arm64`); each carries the validated release prefix
described in [npm packaging](npm-packaging.md). Do not install with
`--omit=optional`: without the runtime package `oximut` exits with an error
that names the missing package. macOS on Intel, Windows and musl-based Linux
are not supported; on musl Linux the install fails with a missing platform
package error.

The Linux packages are validated on Ubuntu 24.04 inside a bubblewrap sandbox.
macOS has no equivalent sandbox, so the macOS package is validated by running
the same install and smoke directly on a disposable CI runner.

## From source

Oximut supports source checkout installation. See the
[2.5.0 release notes](release-notes-2.5.0.md) for the release channels and
[source distribution](distribution.md) for the archive format and prerequisites.

Source builds also work on Linux arm64 and on macOS arm64, the same platforms
as the prebuilt packages (Xcode command-line tools provide the C compiler for
the optional addon). The stable source validation host is
Ubuntu 24.04 x86-64 with Rust **1.96.0**, Node **26.15.1**, npm
**11.21.3**, and Python 3. Use the checkout's `rust-toolchain.toml`, `.node-version`,
and `package.json` pins. From Oximut 2.6.0, Node **24.24.0** works in place of the
version in `.node-version`. Node and Python must also be on PATH when running the
installed command. A source build needs network access to the Cargo and npm
registries, unless their caches already contain every locked dependency.

From the checkout:

```sh
python3 scripts/install-source.py --prefix "$HOME/.local"
export PATH="$HOME/.local/bin:$PATH"
oximut --help
```

The installer runs a release Cargo build with `--locked`, then installs the
committed npm lockfile into a temporary staging directory using `npm ci
--include=dev --ignore-scripts`. It copies the native executable, adapter sources,
and npm dependencies into `PREFIX/lib/oximut`, then installs a Python launcher
at `PREFIX/bin/oximut`. The launcher supplies the installed fresh or persistent
adapter, while preserving an explicit `--adapter` argument. The complete prefix
can be moved together; the original checkout is not required at runtime. The native
executable comes from Cargo’s artifact report, including when `CARGO_BUILD_TARGET`
or Cargo’s `build.target` configuration selects a target-specific output directory.

The Cargo build has a 3600-second deadline and `npm ci` has a 900-second deadline.
Override them with `--build-timeout-seconds SECONDS` and
`--npm-timeout-seconds SECONDS`; both require positive finite numbers. If a phase
expires, the installer kills its process group (including foreground descendants),
reaps the command, removes staging, and exits with the phase and deadline. No
launcher or bundle is installed.

The npm bundle currently includes developer tools from the root lockfile as well
as Vitest. This deliberately uses the existing tested dependency graph; a smaller
standalone runtime package is future release work. Dependency lifecycle scripts
are disabled. Node, Python, Rust, and project dependencies are not bundled; Rust
is needed only during installation. Your target project must provide its own
resolvable test imports and a working Vitest configuration. Oximut does not
install or modify that project's dependencies.

`cargo install --path crates/cli` alone does **not** produce this installation:
the native executable's development default refers to the build checkout's
adapter. Use the launcher above, or pass an explicit adapter with its dependencies.

On Linux with glibc (or macOS) and a C compiler, the installer also compiles an optional
native "zygote" addon into the bundle; otherwise it prints a skip notice, the
install still succeeds, and Oximut uses normal workers. It is used by default on
Linux, because persistent execution is the default (opt out with `--no-zygote` or
`--execution fresh`); see [Zygote workers](zygote.md). `--workers` defaults to
`auto`, StrykerJS's rule on the CPUs the process may use ([M5](m5.md#worker-count));
pass `--workers 1` for tests that share ports or files.

The installer refuses to overwrite an existing `PREFIX/bin/oximut` or
`PREFIX/lib/oximut`. To update, install into a new prefix and switch your PATH.
To uninstall, remove those two paths. It does not edit shell startup files.

For a complete disposable installation and external-project smoke test:

```sh
prefix="$(mktemp -d)/oximut"
python3 scripts/install-source.py --prefix "$prefix"
python3 scripts/smoke-install.py --prefix "$prefix" --require-zygote   # glibc Linux with a C compiler
```

`--require-zygote` makes the smoke fail unless the prefix contains the addon, the
persistent report says `zygote=on`, and the pool's counters show mutant workers
forked from the zygote. Leave it off on hosts where the addon is expected to be
skipped (musl, no compiler); the smoke then checks the normal-worker fallback.

The smoke runs baseline and mutation testing in fresh and persistent modes from
a temporary directory outside the checkout. Its isolated example project links
to the bundle's Vitest dependency for test imports. It requires at least one
killed mutant and a complete report in each mode, and records the actual Node
runner entrypoints to verify they come from the installed prefix. Every case pins
`--workers 1`, except one extra persistent run without `--workers` that must report the
automatic default (`workers=N (auto: ...)`) and still kill a mutant. The prefix remains available
for inspection; remove its temporary parent directory when finished.

The repository uses the MIT license in [LICENSE](../LICENSE). Bundled dependencies
retain their own licenses in the installed dependency tree. Publishing packages,
GitHub release attachments, and binary provenance are not part of this source installer.
