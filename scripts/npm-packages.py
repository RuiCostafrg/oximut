#!/usr/bin/env python3
"""Repackage checksummed R3 prefixes as the per-platform and main npm tarballs."""
import argparse
import gzip
import hashlib
import importlib.util
import io
import json
from pathlib import Path, PurePosixPath
import platform
import re
import struct
import subprocess
import tarfile
import tempfile


def load_script(name):
    spec = importlib.util.spec_from_file_location(name, Path(__file__).with_name(f"{name}.py"))
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


RELEASE = load_script("release_platforms")
VALIDATOR = load_script("validate-source")
BUILDER = VALIDATOR.BUILDER
require = VALIDATOR.require
read_regular = VALIDATOR.SANDBOX.read_regular
ROOT = Path(__file__).resolve().parents[1]
PREFIX = "relocated prefix with spaces"
BUNDLE = "lib/oximut"
LAUNCHER = "bin/oximut"
NPM_LAUNCHER = "bin/oximut-npm"
# npm rejects the unscoped name; the command stays "oximut". The main package
# only launches the platform package that holds the runtime.
NPM_NAME = RELEASE.MAIN_PACKAGE
MAIN_LAUNCHER = "bin/oximut.js"
TS_PRELOAD = f"{BUNDLE}/packages/vitest-adapter/npm-typescript.mjs"
BINARY = f"{BUNDLE}/oximut"
ADDON = f"{BUNDLE}/packages/vitest-adapter/native/build/zygote-fork.node"
LICENSE = f"{BUNDLE}/LICENSE"
MAX_COMPRESSED = 96 * 1024 * 1024
MAX_EXPANDED = 256 * 1024 * 1024
MAX_FILE = 128 * 1024 * 1024
MAX_ENTRIES = 20_000
MTIME = 499162500
REPOSITORY = {"type": "git", "url": "git+https://github.com/RuiCostafrg/oximut.git"}


def check_evidence(evidence, version, revision, tree, key):
    spec = RELEASE.spec(key)
    require(BUILDER.VERSION.fullmatch(version) and "+" not in version, "invalid npm version")
    for value in (revision, tree):
        require(re.fullmatch(r"[0-9a-f]{40}", value), "full source commit and tree IDs required")
    data = VALIDATOR.decode_json(read_regular(evidence, limit=1024 * 1024))
    require(
        data["gate"] == "R3" and data["status"] == "passed" and data["version"] == version
        and data["source"]["commit"] == revision and data["source"]["tree"] == tree
        and data["buildCount"] == 1 and data["extractedSourceRemoved"] is True
        and data["isolation"] == spec["isolation"]
        and re.fullmatch(r"[0-9a-f]{64}", data["binarySha256"])
        and re.fullmatch(r"[0-9a-f]{64}", data["archiveSha256"]),
        "expected successful R3 evidence for the requested version, commit and tree",
    )
    tests = data["tests"]
    require(sorted(test["phase"] for test in tests) == ["installed", "relocated"]
            and all(test["passed"] is True for test in tests),
            "expected passing installed and relocated smoke")
    RELEASE.check_host(key, data["host"])
    return data


def expand_prefix(assets, expanded, archive_name):
    # Check and parse the same bytes, with independent limits on compressed and
    # expanded sizes. Store the uncompressed tar on disk, without extracting it.
    compressed = read_regular(assets / archive_name, limit=MAX_COMPRESSED)
    checksum = read_regular(assets / f"{archive_name}.sha256", limit=4096)
    digest = BUILDER.sha(compressed)
    require(checksum == f"{digest}  {archive_name}\n".encode(), "prefix checksum mismatch")
    with gzip.GzipFile(fileobj=io.BytesIO(compressed)) as source:
        while chunk := source.read(1024 * 1024):
            require(expanded.tell() + len(chunk) <= MAX_EXPANDED, "expanded prefix limit exceeded")
            expanded.write(chunk)
    expanded.seek(0)
    return digest


def prefix_files(archive):
    entries = {}
    for entry in archive:
        require(len(entries) < MAX_ENTRIES, "prefix entry limit exceeded")
        path = BUILDER.safe_path(entry.name)
        require(path.parts[0] == PREFIX and not entry.pax_headers and entry.sparse is None,
                f"unexpected root or tar metadata: {entry.name}")
        name = str(PurePosixPath(*path.parts[1:]))
        require(name in (".", "bin", "lib", BUNDLE, LAUNCHER) or name.startswith(f"{BUNDLE}/"),
                f"unexpected prefix member: {entry.name}")
        require(name not in entries, f"duplicate prefix member: {name}")
        require(entry.type in (tarfile.REGTYPE, tarfile.AREGTYPE, tarfile.DIRTYPE, tarfile.SYMTYPE),
                f"unsupported prefix member type: {name}")
        require(0 <= entry.size <= MAX_FILE and (entry.isfile() or entry.size == 0),
                f"invalid prefix member size: {name}")
        require(not entry.mode & ~0o777, f"unsafe prefix mode: {name}")
        entries[name] = entry
    archive.fileobj.seek(archive.offset)
    while chunk := archive.fileobj.read(1024 * 1024):
        require(not any(chunk), "nonzero trailing prefix data")

    files = {}
    for name, entry in entries.items():
        path = PurePosixPath(name)
        if name == ".":
            require(entry.isdir(), "prefix root must be a directory")
        else:
            parent = entries.get(str(path.parent))
            require(parent is not None and parent.isdir(), f"prefix parent is not a directory: {name}")
        if entry.issym():
            # npm does not extract links. Permit only npm-generated command
            # aliases that point to regular files in the same dependency tree.
            require(path.parent.name == ".bin" and path.parent.parent.name == "node_modules"
                    and name.startswith(f"{BUNDLE}/node_modules/"),
                    f"unexpected prefix symlink: {name}")
            require(entry.linkname.startswith("../"), f"invalid dependency command alias: {name}")
            target = str(path.parent.parent / BUILDER.safe_path(entry.linkname[3:]))
            require(target in entries and entries[target].isfile(),
                    f"invalid dependency command alias: {name}")
        elif entry.isfile():
            require(not entry.linkname and path.name != ".gitignore",
                    f"npm would rewrite or discard prefix member: {name}")
            files[name] = entry
    return files


def member_digest(archive, entry):
    with archive.extractfile(entry) as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def check_native(spec, header, name):
    """Require a native file built for the platform: ELF machine or 64-bit Mach-O CPU type."""
    if spec["os"] == "linux":
        ok = (len(header) == 20 and header[:7] == b"\x7fELF\x02\x01\x01"
              and struct.unpack_from("<H", header, 18)[0] == spec["elf_machine"])
        kind = f"little-endian ELF machine {spec['elf_machine']}"
    else:
        ok = (len(header) >= 8 and header[:4] == b"\xcf\xfa\xed\xfe"
              and struct.unpack_from("<I", header, 4)[0] == spec["macho_cputype"])
        kind = f"64-bit Mach-O CPU type {spec['macho_cputype']:#x}"
    require(ok, f"expected {kind} for {spec['label']}: {name}")


def package_files(archive, files, evidence, prefix_digest, version, key):
    spec = RELEASE.spec(key)
    required = {LAUNCHER, BINARY, ADDON, LICENSE, f"{BUNDLE}/package.json",
                f"{BUNDLE}/package-lock.json", f"{BUNDLE}/node_modules/vitest/package.json",
                f"{BUNDLE}/packages/vitest-adapter/m1-runner.mjs",
                f"{BUNDLE}/packages/vitest-adapter/m2-worker.ts",
                f"{BUNDLE}/packages/vitest-adapter/prestrip.mjs",
                f"{BUNDLE}/packages/vitest-adapter/strip-adapter.mjs"}
    require(required <= files.keys(), f"missing prefix members: {sorted(required - files.keys())}")
    require(all(files[name].mode & 0o100 for name in (LAUNCHER, BINARY)), "prefix CLI is not executable")
    for name in (BINARY, ADDON):
        with archive.extractfile(files[name]) as stream:
            header = stream.read(20)
        check_native(spec, header, name)
    require(member_digest(archive, files[BINARY]) == evidence["binarySha256"],
            "prefix binary does not match R3 evidence")

    manifest = files[f"{BUNDLE}/package.json"]
    require(manifest.size <= 1024 * 1024, "oversized prefix package manifest")
    with archive.extractfile(manifest) as stream:
        source = VALIDATOR.decode_json(stream.read())
    node = source["engines"]["node"]
    # Every supported Node, such as "24.24.0 || 26.15.1". The prefix is built with one of them.
    supported = node.split(" || ")
    require(source["name"] == "oximut" and source["version"] == version
            and all(re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+", item) for item in supported)
            and evidence["toolVersions"]["node"].removeprefix("v") in supported, "prefix package metadata mismatch")
    # The runtime package has no `bin`: the main package's launcher runs the
    # wrapper by path, and a second `oximut` command could only conflict.
    manifest = {
        "name": RELEASE.platform_package(key),
        "version": version,
        "description": f"Oximut runtime for {spec['label']}; install @lotinha/oximut instead",
        "license": "MIT",
        "repository": REPOSITORY,
        "engines": {"node": node},
        "os": [spec["os"]],
        "cpu": [spec["cpu"]],
    }
    if spec["libc"]:
        manifest["libc"] = [spec["libc"]]
    provenance = {
        "platform": key,
        "source": evidence["source"],
        "sourceArchiveSha256": evidence["archiveSha256"],
        "prefixSha256": prefix_digest,
        "binarySha256": evidence["binarySha256"],
        "host": evidence["host"],
    }
    with archive.extractfile(files[LICENSE]) as stream:
        license_text = stream.read(1024 * 1024 + 1)
    require(len(license_text) <= 1024 * 1024, "oversized prefix license")
    packaging = ROOT / "packaging/npm"
    generated = {
        "package.json": BUILDER.json_bytes(manifest),
        "BUILD-PROVENANCE.json": BUILDER.json_bytes(provenance),
        "LICENSE": license_text,
        "README.md": (packaging / "platform-README.md").read_text()
        .replace("@PLATFORM@", key).replace("@LABEL@", spec["label"]).encode(),
        NPM_LAUNCHER: (packaging / "launch.py").read_bytes(),
        TS_PRELOAD: (packaging / "typescript.mjs").read_bytes(),
    }
    require(not (generated.keys() & files.keys()), "npm package files collide with the prefix")
    return generated


def executable_mode(entry):
    return 0o755 if entry.mode & 0o111 else 0o644


def generated_mode(name):
    return 0o755 if name in (NPM_LAUNCHER, MAIN_LAUNCHER) else 0o644


def write_package(destination, archive, files, generated):
    # Write the npm tarball directly to preserve the prefix's inventory and
    # executable bits. The nested runtime stays outside npm's dependency root.
    with destination.open("xb") as stream, gzip.GzipFile(
        fileobj=stream, mode="wb", mtime=0, filename=""
    ) as zipped:
        with tarfile.open(fileobj=zipped, mode="w|", format=tarfile.GNU_FORMAT) as package:
            for name in sorted(files.keys() | generated.keys()):
                entry = tarfile.TarInfo(f"package/{name}")
                entry.mtime = MTIME
                if name in generated:
                    data = generated[name]
                    entry.size, entry.mode = len(data), generated_mode(name)
                    package.addfile(entry, io.BytesIO(data))
                else:
                    source = files[name]
                    entry.size, entry.mode = source.size, executable_mode(source)
                    with archive.extractfile(source) as payload:
                        package.addfile(entry, payload)


def verify_package(destination, archive, files, generated):
    expected = {name: (executable_mode(entry), member_digest(archive, entry))
                for name, entry in files.items()}
    expected.update({name: (generated_mode(name), BUILDER.sha(data)) for name, data in generated.items()})
    observed = set()
    with tarfile.open(destination, mode="r|gz") as package:
        for entry in package:
            name = entry.name.removeprefix("package/")
            require(entry.name == f"package/{name}" and name in expected
                    and name not in observed and entry.isfile(),
                    f"unexpected npm tarball member: {entry.name}")
            require((entry.mode, member_digest(package, entry)) == expected[name],
                    f"npm tarball bytes or mode differ: {name}")
            observed.add(name)
    require(observed == expected.keys(), "npm tarball omitted expected prefix files")
    return expected


def verify_install(prefix, expected):
    VALIDATOR.SANDBOX.safe_tree(prefix)
    installed = {path.relative_to(prefix).as_posix() for path in prefix.rglob("*") if path.is_file()}
    require(installed == expected.keys(),
            f"npm install changed file inventory: missing {sorted(expected.keys() - installed)}, "
            f"extra {sorted(installed - expected.keys())}")
    for name, (mode, digest) in expected.items():
        path = prefix / name
        require(not path.is_symlink(), f"npm install linked a regular file: {name}")
        with path.open("rb") as stream:
            require(hashlib.file_digest(stream, "sha256").hexdigest() == digest,
                    f"npm install changed file bytes: {name}")
        require(bool(path.stat().st_mode & 0o100) == bool(mode & 0o100),
                f"npm install changed executable bit: {name}")


def check_smoke_host(key):
    spec = RELEASE.spec(key)
    require(platform.system() == spec["system"] and platform.machine() == spec["machine"],
            f"npm runtime smoke for {key} requires a native {spec['label']} host")
    if spec["os"] == "linux":
        distro = platform.freedesktop_os_release()
        require(distro.get("ID") == "ubuntu" and distro.get("VERSION_ID") == "24.04"
                and platform.libc_ver() == ("glibc", RELEASE.GLIBC_VERSION),
                f"npm runtime smoke for {key} requires native Ubuntu 24.04")


def sandboxed(key):
    return RELEASE.spec(key)["isolation"] == "bubblewrap-pid-mount-v1"


def run_contained(key, command, *, cwd, writable, readonly=()):
    """Run inside the Linux bubblewrap boundary; macOS has none, so it runs directly."""
    if not sandboxed(key):
        return VALIDATOR.run(command, cwd)
    return VALIDATOR.SANDBOX.run(command, cwd=cwd, writable=writable, readonly=readonly)


def smoke_install(tarballs, key, expected, versions, version):
    """Install the platform tarball and the main package offline, then run the linked command.

    The platform package is passed explicitly with --omit=optional, so the main
    package's pinned optionalDependencies (its other two platforms, and this one
    from the registry) are never fetched and the command resolves the tarball
    under test through its real node_modules lookup.
    """
    check_smoke_host(key)
    platform_tarball, main_tarball = tarballs
    with tempfile.TemporaryDirectory(prefix="oximut npm smoke ", dir="/tmp") as temporary:
        project = Path(temporary).resolve()  # macOS /tmp is a symlink
        for tool, wanted in versions.items():
            require(VALIDATOR.run([tool, "--version"], project) == wanted,
                    f"npm smoke requires the validated prefix's {tool} version")
        (project / "package.json").write_text('{"private":true}\n')
        run_contained(key, [
            "npm", "install", "--offline", "--ignore-scripts", "--no-audit", "--no-fund",
            "--no-update-notifier", "--omit=optional",
            "--userconfig", project / "user.npmrc", "--globalconfig", project / "global.npmrc",
            "--cache", project / "cache",
            main_tarball, platform_tarball,
        ], cwd=project, writable=[project], readonly=[main_tarball, platform_tarball])
        modules = project / "node_modules"
        prefix = modules / RELEASE.platform_package(key)
        verify_install(prefix, expected)
        main = modules / NPM_NAME
        command = modules / ".bin/oximut"
        require(command.is_symlink() and command.resolve() == main / MAIN_LAUNCHER,
                "npm did not correctly link the oximut command")
        reported = run_contained(key, [command, "--version"], cwd=project, writable=[project])
        require(reported.strip() == f"oximut {version}", "unexpected installed CLI version")
        # The mutation smoke runs the runtime's own npm wrapper: the sandbox
        # shows it only the platform package, which holds everything it needs.
        load_script("smoke-install").smoke(
            prefix, launcher=prefix / NPM_LAUNCHER,
            isolated=sandboxed(key), require_zygote=True)


def publish_staged(staged, destination, output):
    output.mkdir()
    try:
        staged.rename(destination)
    except OSError:
        output.rmdir()
        raise
    return destination


def build(assets, evidence_path, version, revision, tree, output, *, platform_key, smoke=False):
    """Build the runtime tarball for one platform from its R3 prefix."""
    evidence = check_evidence(evidence_path, version, revision, tree, platform_key)
    destination = output / RELEASE.platform_tarball(version, platform_key)
    require(not output.exists() and not output.is_symlink(), f"output already exists: {output}")
    output.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix=".npm-package-", dir=output.parent) as temporary:
        staged = Path(temporary) / destination.name
        with tempfile.TemporaryFile(dir=temporary) as expanded:
            digest = expand_prefix(assets, expanded, RELEASE.prefix_archive(version, platform_key))
            with tarfile.open(fileobj=expanded, mode="r:") as archive:
                files = prefix_files(archive)
                generated = package_files(archive, files, evidence, digest, version, platform_key)
                write_package(staged, archive, files, generated)
                expected = verify_package(staged, archive, files, generated)
        if smoke:
            # The main package pins all platforms but only needs this one's engine and license.
            smoke_main = build_main(staged.parent, version, Path(temporary) / "main", platforms=[platform_key])
            smoke_install([staged.resolve(), smoke_main.resolve()], platform_key, expected,
                          {tool: evidence["toolVersions"][tool] for tool in ("node", "npm")}, evidence["version"])
        return publish_staged(staged, destination, output)


def read_platform_manifest(path, version, key):
    with tarfile.open(path, mode="r:gz") as package:
        manifest = VALIDATOR.decode_json(read_member(package, "package/package.json", 1024 * 1024))
        license_text = read_member(package, "package/LICENSE", 1024 * 1024)
    spec = RELEASE.spec(key)
    require(manifest.get("name") == RELEASE.platform_package(key) and manifest.get("version") == version
            and manifest.get("os") == [spec["os"]] and manifest.get("cpu") == [spec["cpu"]]
            and not {"scripts", "dependencies", "optionalDependencies", "bin"} & manifest.keys(),
            f"unexpected platform package manifest: {path.name}")
    return manifest["engines"]["node"], license_text


def read_member(package, name, limit):
    entry = package.getmember(name)
    require(entry.isfile() and entry.size <= limit, f"invalid npm tarball member: {name}")
    with package.extractfile(entry) as stream:
        return stream.read()


def build_main(packages, version, output, *, platforms=None):
    """Build the small main package from the platform tarballs it will pin."""
    require(BUILDER.VERSION.fullmatch(version) and "+" not in version, "invalid npm version")
    wanted = list(RELEASE.PLATFORMS)
    platforms = wanted if platforms is None else platforms
    nodes, licenses = set(), set()
    for key in platforms:
        node, license_text = read_platform_manifest(packages / RELEASE.platform_tarball(version, key),
                                                    version, key)
        nodes.add(node)
        licenses.add(license_text)
    require(len(nodes) == 1 and len(licenses) == 1, "platform packages disagree on engines or license")
    manifest = {
        "name": NPM_NAME,
        "version": version,
        "description": "Mutation testing for JavaScript and TypeScript with Vitest",
        "license": "MIT",
        "repository": REPOSITORY,
        "bin": {"oximut": MAIN_LAUNCHER},
        "engines": {"node": nodes.pop()},
        "optionalDependencies": {RELEASE.platform_package(key): version for key in wanted},
    }
    packaging = ROOT / "packaging/npm"
    generated = {
        "package.json": BUILDER.json_bytes(manifest),
        "LICENSE": licenses.pop(),
        "README.md": (packaging / "README.md").read_bytes(),
        MAIN_LAUNCHER: (packaging / "oximut.js").read_bytes(),
    }
    destination = output / RELEASE.main_tarball(version)
    require(not output.exists() and not output.is_symlink(), f"output already exists: {output}")
    output.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix=".npm-package-", dir=output.parent) as temporary:
        staged = Path(temporary) / destination.name
        write_package(staged, None, {}, generated)
        verify_package(staged, None, {}, generated)
        return publish_staged(staged, destination, output)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    runtime = commands.add_parser("platform", help="build one platform's runtime package from its R3 prefix")
    runtime.add_argument("--assets", type=Path, required=True,
                         help="directory with the platform's R3 prefix and its SHA-256 sidecar")
    runtime.add_argument("--evidence", type=Path, required=True, help="passing evidence.json from the binary validation run")
    runtime.add_argument("--version", required=True, help="version recorded by the binary validation run")
    runtime.add_argument("--revision", required=True, help="expected full Git commit ID from binary validation")
    runtime.add_argument("--tree", required=True, help="expected full Git tree ID from binary validation")
    runtime.add_argument("--platform", choices=sorted(RELEASE.PLATFORMS),
                         help="platform of the prefix (default: this host)")
    runtime.add_argument("--output", type=Path, required=True, help="new directory for the npm tarball")
    runtime.add_argument("--smoke", action="store_true",
                         help="require offline npm installation and mutation smoke on the native host")
    main = commands.add_parser("main", help="build the main package from the platform tarballs")
    main.add_argument("--packages", type=Path, required=True, help="directory with every platform tarball")
    main.add_argument("--version", required=True)
    main.add_argument("--output", type=Path, required=True, help="new directory for the npm tarball")
    args = parser.parse_args()
    try:
        if args.command == "platform":
            result = build(args.assets, args.evidence, args.version, args.revision, args.tree, args.output,
                           platform_key=args.platform or RELEASE.host_platform(), smoke=args.smoke)
        else:
            result = build_main(args.packages, args.version, args.output)
        print(result)
    except (AttributeError, KeyError, TypeError, ValueError, OSError, EOFError, tarfile.TarError,
            RuntimeError, subprocess.SubprocessError) as error:
        parser.exit(1, f"npm package failed: {error}\n")
