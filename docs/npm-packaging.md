# Build the Oximut npm packages

Oximut is published to npm as four packages, in the layout esbuild uses:

| Package | Contents |
| --- | --- |
| `@lotinha/oximut` | README, LICENSE and `bin/oximut.js`; no install scripts. `bin` is `{"oximut": "bin/oximut.js"}` and `optionalDependencies` pin the three runtime packages to the exact same version. |
| `@lotinha/oximut-linux-x64` | The validated Linux x86-64 (glibc) prefix: runtime under `lib/oximut`, the `bin/oximut-npm` wrapper, and `BUILD-PROVENANCE.json`. `os`/`cpu`/`libc` restrict it to that platform. No scripts or dependencies. |
| `@lotinha/oximut-linux-arm64` | The same for Linux arm64 (glibc). |
| `@lotinha/oximut-darwin-arm64` | The same for macOS on Apple silicon. |

macOS on Intel and Windows are not supported. npm rejects the unscoped name
`oximut` as too similar to an existing package, so the main package is scoped;
the installed command is still `oximut`.

`bin/oximut.js` is the only command. It resolves
`@lotinha/oximut-${process.platform}-${process.arch}/package.json` with
`require.resolve`, then runs that package's `bin/oximut-npm` wrapper with the
same arguments and stdio. It exits with the wrapper's exit code, or with the
wrapper's fatal signal, and forwards `SIGINT`, `SIGTERM` and `SIGHUP` to it. On an
unsupported platform it prints the supported platforms. If the runtime package
is missing (an install with `--omit=optional`, or `node_modules` copied from
another platform) it names the package and says to reinstall. The wrapper
preloads a Node hook for the bundled adapter's TypeScript files under
`node_modules`, then executes the original prefix launcher, so it needs Python
3.11 or newer on PATH.

## Build a platform package

Use a platform's `oximut-VERSION-PLATFORM-prefix.tar.gz`, its `.sha256`
sidecar, and the passing `evidence.json` from the same trusted R3 binary
validation run on that platform (`PLATFORM` is `linux-x64`, `linux-arm64` or
`darwin-arm64`). Use the expected revision and tree of that run. The release
workflow produces these on native runners; to do it by hand, use a native host
of the platform, set up the Node and npm versions recorded in the R3 evidence,
and on Linux the same bubblewrap setup as the source gate.

```sh
bash scripts/setup-candidate-sandbox.sh   # Linux only
python3 scripts/npm-packages.py platform \
  --assets "$prefix_assets" --evidence "$binary_evidence" \
  --version "$version" --revision "$binary_revision" --tree "$tree" \
  --output "$output" --smoke
```

`--platform` names the prefix's platform (default: this host); `--smoke`
needs a native host. The script writes `oximut-PLATFORM-VERSION.tgz` in a new
output directory. It verifies the prefix checksum, version, evidence (host,
isolation record, source commit and tree) and binary hash against the input
records, checks that the native binary and zygote addon are ELF files of the
platform's machine (or arm64 Mach-O files), and compares the tarball's file
inventory, bytes, and normalized modes with the prefix.
`BUILD-PROVENANCE.json` records the platform, source archive, prefix, and
binary digests.

The tarball retains the runtime under `lib/oximut`, including the full locked
dependency tree and native addon. It omits the internal npm-generated
`node_modules/.bin` symlinks, which npm drops during extraction and the Oximut
runtime does not use. The manifest has no `bin`, dependencies, or lifecycle
hooks. Use the generated tarball directly to preserve its verified inventory
and modes.

With `--smoke`, the script installs the platform tarball together with the main
package built from it, offline, in a fresh directory outside the checkout. It
passes `--omit=optional` because the main package's pinned optional
dependencies name registry versions. It verifies the installed inventory and
executable bits, checks that npm linked `oximut` to `bin/oximut.js` and that the
command reports the right version through the platform package, and runs the
existing mutation smoke on the packaged fresh and persistent adapters,
including actual zygote forks. On Linux the npm install and command run inside
bubblewrap. macOS has no bubblewrap or equivalent unprivileged sandbox, so
there they run directly on the disposable runner; this is why the macOS
evidence records `unsandboxed-darwin-v1`.

## Build the main package

Run this once, after every platform package exists in one directory:

```sh
python3 scripts/npm-packages.py main \
  --packages "$platform_tarballs" --version "$version" --output "$output"
```

It writes `oximut-VERSION.tgz`. It reads `engines.node` and the LICENSE from the
platform tarballs, requires that they agree and that each platform package's
manifest has the expected name, version, `os` and `cpu`, and takes the README
and `bin/oximut.js` from `packaging/npm`. The release workflow's `assemble` job
does this after all platform jobs pass.

## Publish

`.github/workflows/npm-publish.yml` is dispatched from a release tag with that
tag as its `tag` input. It downloads the four tarballs from the release,
verifies each attestation and manifest (the main package must pin exactly the
three runtime packages at this version), and runs `npm stage publish` for the
platform packages first and the main package last. A package whose version is
already published with the same integrity is skipped; one published with
different bytes fails the run. The workflow has no npm token: it signs in to
npm through GitHub's OIDC identity (npm trusted publishing), so it can only
stage, never publish directly. The maintainer then approves each staged package
on npmjs.com with 2FA, the platform packages before `@lotinha/oximut`.

### First publish of the platform packages

npm trusted publishing can only be configured for a package that already
exists, so the three runtime packages need a first publish by the owner before
anything else can be automated:

1. Download `oximut-linux-x64-VERSION.tgz`, `oximut-linux-arm64-VERSION.tgz` and
   `oximut-darwin-arm64-VERSION.tgz` from the release and verify them with
   `gh attestation verify`, as the workflow does.
2. Publish each once by hand with `npm publish FILE --access public`, signed in
   as the maintainer. Either do this for the first release that has them, and
   let the workflow skip them (identical integrity), or publish a placeholder
   version first. Then stage `@lotinha/oximut` as usual, or let the workflow do
   all four.
3. Only then open each package's settings on npmjs.com.

### Trusted publishers

Each of the four packages has a trusted publisher on npmjs.com (package
settings, Trusted publishing, GitHub Actions) for user `RuiCostafrg`,
repository `oximut`, workflow file `npm-publish.yml` and environment `release`.
`npm stage publish` is always allowed for a trusted publisher; leave "Allow npm
publish" and "Allow npm dist-tag" off so every version still needs the
maintainer's approval. From the CLI (npm 12), signed in as the maintainer,
add the entry to all four packages:

```sh
for package in oximut oximut-linux-x64 oximut-linux-arm64 oximut-darwin-arm64; do
  npm trust github "@lotinha/$package" --repo RuiCostafrg/oximut \
    --file npm-publish.yml --env release --allow-stage-publish
done
```

A new package needs the same entry before the workflow can stage it. Without
one, the run fails to authenticate and stages nothing for that package.
Version 1.1.1 was the first release staged this way.
