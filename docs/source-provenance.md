# Source and release provenance

The [Stable release workflow](../.github/workflows/release.yml) builds, validates and
signs everything in a release. It replaced a separate manual workflow
(`source-candidate.yml`) that only accepted `1.0.0-rc.3` and never published anything.
[Stable release](stable-release.md) lists the release steps; this page explains what the
signatures cover and how to check them.

A pull request or manual run of the workflow stops after validation. Only a pushed
`vX.Y.Z` tag signs and publishes.

## What is built

The `source` job builds the source archive once, from the Git objects of the tagged
commit. `scripts/source-release-metadata.py` builds it again in the same environment,
compares the SHA-256 of the two, and writes these files beside the archive:

- `oximut-VERSION-source.tar.gz.spdx.json`: SPDX 2.3 package inventory from the full root
  npm and Cargo locks, with no registry requests or license guesses;
- `oximut-VERSION-source.tar.gz.evidence.json`: commits, digests of the scripts, archive,
  inventory and lockfiles, and the source-format result.

The SPDX inventory retains every npm lock location, including nested duplicate
versions, development, optional, and platform entries, plus every workspace Cargo
lock entry. It supplies npm/Cargo package URLs where supported, raw npm integrity
and license evidence in package comments, and Cargo SHA-256 checksums. License
fields remain `NOASSERTION`; missing data stays missing. It does not assert a
resolved dependency-edge graph, installed-platform completeness, dependency
license clearance, or vendored third-party notices. See [NOTICE.md](../NOTICE.md).

## Validation before signing

Each platform job downloads that same archive by its immutable artifact ID; a digest
mismatch is an error. The job runs `scripts/validate-source.py`, which compiles and
installs once, removes the extracted source, checks fresh and persistent execution and
cache behavior, and repeats the checks after moving the installation.
`scripts/check-source-evidence.py` then verifies the archive SHA-256, commit, version,
single build, source removal, binary digest, and both successful phases. These jobs have
read-only repository permission and no signing credentials.

The result is `oximut-VERSION-PLATFORM-r3-validation.evidence.json`. The earlier
`.evidence.json` file says `NOT_RUN` for this validation, because it is written before it.

The `publish` job checks the bytes against `SHA256SUMS` and signs every release file with
`actions/attest-build-provenance`, including the compiled prefixes and npm packages. It
runs no candidate code. The signed bundle is attached as `provenance.sigstore.json`.

## Verify a release

Set `REVIEWED_COMMIT` to the full SHA of the release commit, from a source other than the
download. Pinning the tag and the commit matters: the workflow path alone does not
distinguish an unreviewed version of the workflow run from another ref.

```sh
: "${REVIEWED_COMMIT:?Set the full reviewed release commit SHA}"
version=2.4.0
gh release download "v$version" --repo RuiCostafrg/oximut --dir oximut-release
cd oximut-release
sha256sum --strict --check SHA256SUMS
gh attestation verify SHA256SUMS --repo RuiCostafrg/oximut \
  --signer-workflow RuiCostafrg/oximut/.github/workflows/release.yml \
  --source-ref "refs/tags/v$version" --signer-digest "$REVIEWED_COMMIT"
```

Every command must succeed. `SHA256SUMS` lists all other release files except the
provenance bundle, so verifying it covers them too. Each file is also signed on its own.

## Local format check

Use a clean checkout and an output path outside it. This signs nothing.

```sh
revision=$(git rev-parse HEAD)
version=$(node -p 'require("./package.json").version')
python3 scripts/build-source.py --revision "$revision" --version "$version" \
  --output-dir /tmp/oximut-source-provenance
python3 scripts/source-release-metadata.py --revision "$revision" \
  --workflow-commit "$revision" --version "$version" \
  --archive "/tmp/oximut-source-provenance/oximut-$version-source.tar.gz"
python3 -m unittest discover -s tests -p 'test_source_release_metadata.py' -v
```

## Candidate execution boundary

This section describes the Linux jobs. macOS has no equivalent sandbox: that job runs
directly on the disposable runner and records `isolation: unsandboxed-darwin-v1`.

On native Ubuntu 24.04, `candidate-sandbox.py` requires bubblewrap user, mount,
PID, IPC, network and UTS namespaces. CI provisions Ubuntu's archive bubblewrap (0.9.0 on Noble) using
`scripts/setup-candidate-sandbox.sh`. Ubuntu 24.04's default AppArmor userns
policy denies namespace capabilities, which can fail loopback setup with
`Failed RTM_NEWADDR: Operation not permitted`. Following the
[Ubuntu release notes](https://documentation.ubuntu.com/release-notes/24.04/#unprivileged-user-namespace-restrictions),
the setup loads an executable-scoped `/usr/bin/bwrap` profile with `userns`
permission and `flags=(unconfined)`. This profile permits bubblewrap's own
sandbox construction; it is not an additional candidate confinement policy.
The global AppArmor/userns restrictions remain enabled. Only provisioning uses
sudo; the harness rejects host UID 0 and never launches candidates through sudo.
Explicit `--unshare-user --disable-userns` requires a user namespace and prevents
candidates creating nested user namespaces to regain namespace capabilities.
Missing profile support or namespace permissions fail the required native tests.

Installation can write only extracted source and
its new prefix. Each installed/relocated invocation gets a writable disposable
project and a read-only prefix; trusted harness, schema, validator dependencies,
archived reports and evidence are not mounted. Writable private tmpfs scratch
can contain shadow files at those pathnames; it does not expose or modify the
host originals. Host-side regression assertions check original bytes after
namespace teardown. The validator uses the trusted
checkout's locked npm dependencies, never candidate-installed JavaScript.
Only system tools, CA certificates and standalone Node/Rust toolchains are
mounted read-only. The environment is cleared; host homes, checkout credentials,
runner tokens, `/run`, and Docker sockets are absent. Capabilities are dropped
and bubblewrap sets no-new-privileges, including for setuid tools.

Installation retains network access for locked Cargo/npm downloads. Runtime
smokes use a separate network namespace. This is a filesystem/process isolation
boundary, not an installation egress firewall or protection against kernel
vulnerabilities. Run only on the dedicated, disposable GitHub-hosted validation
runner, never a credential-bearing development machine or shared host service.

Bubblewrap's PID namespace init exits before successful command return, killing
and reaping remaining descendants, including detached sessions. Timeouts kill
the process group and fail validation; output is never accepted on timeout.
Only after successful teardown does trusted code inspect prefix links/types,
read bounded regular report files without following links, copy reports, validate
schemas, or hash the exact binary. Prefix files remain read-only for both smoke
phases. File size, descriptor and process-count limits supplement command and
job timeouts; they are not a total disk or memory quota. Failed evidence remains
failed, and signing rejects evidence without the new isolation identity.

CI requires real hostile installer/runtime tests, read-only asset enforcement,
detached-process cleanup, failure/timeout checks, and the ordinary installed and
relocated smoke using the built CLI. A missing/unusable sandbox fails CI rather
than skipping. PRoot cannot enforce these mounts and is explicitly rejected.
Local work in PRoot validates format/lifecycle unit tests only; **native Ubuntu
CI must pass before this boundary is considered validated**. No attestation or
release dispatch is needed for the PR regression job.

## Action pin evidence

Checked against official upstream Git refs and action definitions on 2026-10-27:

- [checkout v7.0.1](https://github.com/actions/checkout/tree/3d3c42e5aac5ba805825da76410c181273ba90b1):
  `3d3c42e5aac5ba805825da76410c181273ba90b1`.
- [download-artifact v8.0.2](https://github.com/actions/download-artifact/tree/9000827ccba6bdab643e8b6fd33ac0654aef8333):
  `9000827ccba6bdab643e8b6fd33ac0654aef8333`; digest mismatch fails the download.
- [upload-artifact v7.0.2](https://github.com/actions/upload-artifact/tree/cf430e030ddbb5b0abf93d22962f4752f3646cd9):
  `cf430e030ddbb5b0abf93d22962f4752f3646cd9`.
- [attest-build-provenance v4.2.2](https://github.com/actions/attest-build-provenance/tree/4d101475d8b20a2381f78447822ac1eab6504dd8):
  `4d101475d8b20a2381f78447822ac1eab6504dd8`. Its composite action pins
  `actions/attest` at `508db95dd578ae2727ebd6217d5ba78e4fbda05d` (v4.2.1).

The current [official provenance action documentation](https://github.com/actions/attest-build-provenance)
recommends `actions/attest` for new workflows; the requested named
`attest-build-provenance` action is retained here as its pinned wrapper.
[Official attestation usage](https://github.com/actions/attest/blob/508db95dd578ae2727ebd6217d5ba78e4fbda05d/README.md)
documents permission scopes and provenance subjects.
