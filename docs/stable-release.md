# Stable release

The stable distribution targets Ubuntu 24.04 on x86-64 (1.0.0 and later) and,
starting with 1.1.0, the first release that ships per-platform assets, also
Ubuntu 24.04 on arm64 and macOS 15 on Apple silicon (arm64); macOS on Intel and
Windows are not released. The [compatibility contract](compatibility.md)
defines the pinned prerequisites.
Review the [release checklist](maintenance.md) against the final revision.

1. Merge the release changes through reviewed PRs. Prepare the annotated tag
   message with the stable release notes and use the same version in Cargo,
   the npm workspace manifests, and both lockfiles.
2. Run correctness CI on the exact `main` commit. `outcome-parity.yml` runs on
   `pull_request` only, so dispatch it on `main` after the final merge
   (`gh workflow run outcome-parity.yml --ref main`, which covers both supported
   Node versions) and wait for it to succeed
   before tagging. Run the Stable release workflow manually on that commit to
   validate the candidate archive and installed prefix. Record the run URLs and
   results before tagging; the tag workflow requires a successful `ci.yml` and
   `outcome-parity.yml` run on the tagged commit. Also read the `perf-gate-macos`
   result of every push to `main` since the last release: it runs after the merge
   and does not block it. Fix or explicitly accept each failure before tagging, and rerun a
   job that was cancelled or never finished.
3. Push the annotated `vX.Y.Z` tag (for 2.5.0, `v2.5.0`) for the reviewed commit. The tag workflow
   confirms the matching green `ci.yml` and `outcome-parity.yml` runs on `main`
   and builds the source archive once. A matrix of native runners then validates
   that same archive: `ubuntu-24.04` (linux-x64), `ubuntu-24.04-arm`
   (linux-arm64) and `macos-15` (darwin-arm64). Each installs and relocates the
   source once on its native runner, checks the binary digest against its
   relocation evidence, packs the validated prefix, and builds and smoke-tests
   its npm runtime package. A final job runs once
   after every platform passed. It cross-checks each platform's evidence
   against the source archive, builds the main npm package and the Homebrew
   formula, and writes `SHA256SUMS` over the qualified assets, excluding
   `SHA256SUMS` itself and the provenance bundle the publish job adds. Any
   failed platform fails the release; there is no partial release. The Linux
   legs validate inside bubblewrap. macOS has no bubblewrap or equivalent
   unprivileged sandbox, so its leg runs the same install and smoke directly on
   the disposable runner, and its evidence records the isolation as
   `unsandboxed-darwin-v1` instead of `bubblewrap-pid-mount-v1`.
4. The publish job checks the uploaded bytes (and that no unlisted file is
   present), attests every asset, and publishes them to the existing tag. The
   GitHub Release contains the checksum manifest, dependency inventory,
   per-platform validation evidence, and provenance bundle. Branch, PR and
   manual (`workflow_dispatch`) runs perform qualification only, for all three
   platforms.
5. Verify the attached `oximut.rb` against the same release workflow, tag, and
   commit, then open its update PR in the Homebrew tap. The formula has
   `on_linux` (Intel and ARM) and `on_macos` (ARM) blocks that install the
   matching prefix and Node runtime; on macOS Intel it stops with an
   explanation. Run the formula's fresh and persistent installation smoke on a
   machine of each platform before merging.
6. Publish the attested tarballs to npm: the three runtime packages
   `@lotinha/oximut-linux-x64`, `@lotinha/oximut-linux-arm64` and
   `@lotinha/oximut-darwin-arm64`, then the main `@lotinha/oximut`
   (npm blocks the unscoped `oximut`; the command is unchanged). Dispatch
   the workflow from the release tag with the same tag as its input, for
   example `gh workflow run npm-publish.yml --ref vX.Y.Z -f tag=vX.Y.Z`.
   It checks that the tag is a stable semver tag with a published release,
   verifies each tarball's release attestation and manifest (the main
   package must pin exactly the three runtime packages at this version), and
   stages the platform packages first and the main package last. A package
   already published with identical integrity is skipped. The workflow signs
   in to npm through npm trusted publishing (GitHub OIDC, no token) and can
   only stage; the maintainer approves each staged package on npmjs.com with
   2FA, the three runtime packages before the main package. See
   [trusted publishers](npm-packaging.md#trusted-publishers). npm provenance identifies the tag and
   commit used for the staging run. The first release that uses these names
   needs a one-time manual first publish of each new runtime package; see
   [npm packaging](npm-packaging.md#first-publish-of-the-platform-packages).
   Version 1.0.0 was published once by hand from a repack of the
   release asset with only the manifest name and README install line changed,
   so its `oximut-1.0.0.tgz` asset (which keeps the unscoped name) is not
   re-staged by this workflow; it applies to later releases.

Each platform's prefix is `oximut-VERSION-PLATFORM-prefix.tar.gz` with a
`.sha256` sidecar (`PLATFORM` is `linux-x64`, `linux-arm64` or `darwin-arm64`).
It uses the same layout as the RC prefix and carries the launcher, executable,
adapter, locked dependencies, and native zygote addon. Each release also holds
the source archive and its metadata, the per-platform
`oximut-VERSION-PLATFORM-r3-validation.evidence.json`, the npm tarballs
`oximut-PLATFORM-VERSION.tgz` and `oximut-VERSION.tgz`, `oximut.rb` and
`SHA256SUMS`. Their build provenance is signed by
`.github/workflows/release.yml` at the exact release tag.
The [npm packages](npm-packaging.md) are smoke-tested from the same prefixes.

`validated-prefix.tar.gz` is the legacy single-prefix name used up to 1.0.1.
The GitHub Action (`action/install.py`) installs that asset for releases up to
1.0.1 and `oximut-VERSION-linux-x64-prefix.tar.gz` for later ones; it still
supports Linux x86-64 only.
