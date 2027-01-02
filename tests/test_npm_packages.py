import gzip
import hashlib
import importlib.util
import io
import json
import os
from pathlib import Path
import re
import shutil
import signal
import subprocess
import tarfile
import tempfile
import unittest
from unittest.mock import patch


ROOT = Path(__file__).resolve().parents[1]
SCRIPT = ROOT / "scripts/npm-packages.py"
SPEC = importlib.util.spec_from_file_location("npm_packages", SCRIPT)
NPM = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(NPM)
RELEASE = NPM.RELEASE
VERSION = "1.0.0"
REVISION = "a" * 40
TREE = "b" * 40
ELF_X64 = b"\x7fELF\x02\x01\x01" + bytes(11) + b"\x3e\x00"
ELF_ARM64 = b"\x7fELF\x02\x01\x01" + bytes(11) + b"\xb7\x00"
MACHO_ARM64 = b"\xcf\xfa\xed\xfe\x0c\x00\x00\x01" + bytes(12)
LINUX = "linux-x64"
HOSTS = {
    "linux-x64": ("Linux", "x86_64", "Linux-azure-x86_64-with-glibc2.39", ELF_X64, "bubblewrap-pid-mount-v1"),
    "linux-arm64": ("Linux", "aarch64", "Linux-azure-aarch64-with-glibc2.39", ELF_ARM64, "bubblewrap-pid-mount-v1"),
    "darwin-arm64": ("Darwin", "arm64", "macOS-15.1-arm64-arm-64bit", MACHO_ARM64, "unsandboxed-darwin-v1"),
}
ARCHIVE = f"oximut-{VERSION}-{LINUX}-prefix.tar.gz"


class NpmPackageTest(unittest.TestCase):
    platform = LINUX

    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        system, machine, description, native, isolation = HOSTS[self.platform]
        self.archive_name = f"oximut-{VERSION}-{self.platform}-prefix.tar.gz"
        self.files = {
            NPM.LAUNCHER: b"#!/usr/bin/env python3\n",
            NPM.BINARY: native,
            NPM.ADDON: native,
            NPM.LICENSE: b"license text\n",
            f"{NPM.BUNDLE}/package.json": json.dumps({
                "name": "oximut", "version": VERSION, "engines": {"node": "24.24.0 || 26.15.1"},
            }).encode(),
            f"{NPM.BUNDLE}/package-lock.json": b"{}\n",
            f"{NPM.BUNDLE}/node_modules/vitest/package.json": b"{}\n",
            f"{NPM.BUNDLE}/node_modules/vitest/vitest.mjs": b"export {};\n",
            f"{NPM.BUNDLE}/packages/vitest-adapter/m1-runner.mjs": b"export {};\n",
            f"{NPM.BUNDLE}/packages/vitest-adapter/m2-worker.ts": b"export {};\n",
            f"{NPM.BUNDLE}/packages/vitest-adapter/prestrip.mjs": b"export {};\n",
            f"{NPM.BUNDLE}/packages/vitest-adapter/strip-adapter.mjs": b"export {};\n",
        }
        self.alias = f"{NPM.BUNDLE}/node_modules/.bin/vitest"
        self.evidence = {
            "gate": "R3", "status": "passed", "version": VERSION,
            "source": {"commit": REVISION, "tree": TREE}, "buildCount": 1,
            "isolation": isolation, "extractedSourceRemoved": True,
            "tests": [{"phase": phase, "passed": True} for phase in ("installed", "relocated")],
            "binarySha256": hashlib.sha256(native).hexdigest(),
            "archiveSha256": "d" * 64,
            "host": {"system": system, "machine": machine, "platform": description},
            "toolVersions": {"node": "v26.15.1", "npm": "11.21.3"},
        }

    def write_inputs(self, *, alias_target="../vitest/vitest.mjs", extra=None, trailing=b""):
        aliases = {self.alias: alias_target}
        with tarfile.open(self.root / self.archive_name, mode="w:gz", format=tarfile.GNU_FORMAT) as archive:
            names = {Path(NPM.PREFIX) / name for name in self.files.keys() | aliases.keys()}
            for directory in sorted({p for name in names for p in name.parents} - {Path(".")}):
                entry = tarfile.TarInfo(directory.as_posix())
                entry.type, entry.mode = tarfile.DIRTYPE, 0o755
                archive.addfile(entry)
            for name, contents in self.files.items():
                entry = tarfile.TarInfo(f"{NPM.PREFIX}/{name}")
                entry.mode = 0o755 if name in (NPM.LAUNCHER, NPM.BINARY) else 0o644
                entry.size = len(contents)
                archive.addfile(entry, io.BytesIO(contents))
            for name, target in aliases.items():
                entry = tarfile.TarInfo(f"{NPM.PREFIX}/{name}")
                entry.type, entry.linkname = tarfile.SYMTYPE, target
                archive.addfile(entry)
            if extra:
                archive.addfile(extra)
        if trailing:
            with (self.root / self.archive_name).open("ab") as stream:
                stream.write(gzip.compress(trailing))
        digest = hashlib.sha256((self.root / self.archive_name).read_bytes()).hexdigest()
        (self.root / f"{self.archive_name}.sha256").write_text(f"{digest}  {self.archive_name}\n")
        (self.root / "evidence.json").write_text(json.dumps(self.evidence))
        return digest

    def build(self, directory="package"):
        return NPM.build(self.root, self.root / "evidence.json", VERSION, REVISION, TREE,
                         self.root / directory, platform_key=self.platform)

    def test_package_retains_all_regular_files_and_has_no_command_of_its_own(self):
        prefix_digest = self.write_inputs()
        first = self.build()
        self.assertEqual(first.name, f"oximut-{self.platform}-{VERSION}.tgz")
        self.assertEqual(first.read_bytes(), self.build("second").read_bytes())
        spec = RELEASE.PLATFORMS[self.platform]
        with tarfile.open(first) as archive:
            self.assertEqual(set(archive.getnames()), {
                f"package/{name}" for name in self.files.keys()
                | {"package.json", "BUILD-PROVENANCE.json", "README.md", "LICENSE",
                   NPM.NPM_LAUNCHER, NPM.TS_PRELOAD}
            })
            for name, contents in self.files.items():
                self.assertEqual(archive.extractfile(f"package/{name}").read(), contents)
            manifest = json.load(archive.extractfile("package/package.json"))
            self.assertEqual((manifest["name"], manifest["version"]),
                             (f"@lotinha/oximut-{self.platform}", VERSION))
            self.assertEqual((manifest["os"], manifest["cpu"], manifest.get("libc")),
                             ([spec["os"]], [spec["cpu"]], [spec["libc"]] if spec["libc"] else None))
            self.assertTrue({"bin", "scripts", "dependencies", "optionalDependencies", "devDependencies",
                             "bundleDependencies"}.isdisjoint(manifest))
            provenance = json.load(archive.extractfile("package/BUILD-PROVENANCE.json"))
            self.assertEqual(provenance["prefixSha256"], prefix_digest)
            self.assertEqual(provenance["binarySha256"], self.evidence["binarySha256"])
            self.assertEqual(provenance["platform"], self.platform)
            readme = archive.extractfile("package/README.md").read().decode()
            self.assertIn(self.platform, readme)
            self.assertNotIn("@PLATFORM@", readme + manifest["description"])
        with self.assertRaisesRegex(ValueError, "output already exists"):
            self.build()

    def build_main(self, directory="main", platforms=None):
        return NPM.build_main(self.root / "package", VERSION, self.root / directory,
                              platforms=[self.platform] if platforms is None else platforms)

    @unittest.skipUnless(shutil.which("node") and shutil.which("npm"), "requires Node and npm")
    def test_main_command_runs_this_platforms_wrapper_with_bundled_typescript_only(self):
        node = subprocess.check_output(["node", "--version"], text=True).strip()
        if node != self.evidence["toolVersions"]["node"]:
            self.skipTest("requires the npm package's pinned Node version")
        worker = f"{NPM.BUNDLE}/packages/vitest-adapter/m2-worker.ts"
        dependency = f"{NPM.BUNDLE}/node_modules/vitest/example.ts"
        module = b"const value: number = globalThis.base + 2; console.log(value);\n"
        self.files[worker] = self.files[dependency] = module
        self.files[NPM.LAUNCHER] = (
            b"#!/usr/bin/env python3\n"
            b"import os, sys\nfrom pathlib import Path\n"
            b"prefix = Path(__file__).resolve().parent.parent\n"
            b"os.execvp('node', ['node', str(prefix / sys.argv[1])])\n"
        )
        self.write_inputs()
        runtime = self.build()
        main = self.build_main()
        self.assertEqual(main.name, f"oximut-{VERSION}.tgz")
        project = self.root / "npm consumer"
        project.mkdir()
        (project / "package.json").write_text('{"private": true}')
        # The runtime is passed explicitly: the main package's optional
        # dependencies name registry versions that do not exist offline.
        install = subprocess.run([
            "npm", "install", "--offline", "--ignore-scripts", "--no-audit", "--no-fund",
            "--force", "--omit=optional", "--cache", str(self.root / "cache"), str(main), str(runtime),
        ], cwd=project, capture_output=True, text=True, timeout=60)
        self.assertEqual(install.returncode, 0, install.stderr)

        commands = project / "node_modules"
        # Make the launcher see the platform under test instead of this host's.
        spec = RELEASE.PLATFORMS[self.platform]
        fake = self.root / "platform.cjs"
        fake.write_text(f"Object.defineProperty(process,'platform',{{value:{spec['os']!r}}});"
                        f"Object.defineProperty(process,'arch',{{value:{spec['cpu']!r}}});")
        env = {**os.environ,
               "NODE_OPTIONS": f"--require={fake} --import=data:text/javascript,globalThis.base%3D40"}
        original = subprocess.run([commands / "@lotinha" / f"oximut-{self.platform}" / NPM.LAUNCHER, worker],
                                  cwd=project, env=env, capture_output=True, text=True, timeout=15)
        self.assertNotEqual(original.returncode, 0)
        self.assertIn("ERR_UNSUPPORTED_NODE_MODULES_TYPE_STRIPPING", original.stderr)

        linked = commands / ".bin/oximut"
        self.assertEqual(linked.resolve(), (commands / "@lotinha/oximut" / NPM.MAIN_LAUNCHER).resolve())
        bundled = subprocess.run([linked, worker], cwd=project, env=env, capture_output=True,
                                 text=True, timeout=15)
        self.assertEqual(bundled.returncode, 0, bundled.stderr)
        self.assertEqual(bundled.stdout.strip(), "42")

        unrelated = subprocess.run([linked, dependency], cwd=project, env=env, capture_output=True,
                                   text=True, timeout=15)
        self.assertNotEqual(unrelated.returncode, 0)
        self.assertIn("ERR_UNSUPPORTED_NODE_MODULES_TYPE_STRIPPING", unrelated.stderr)

    def test_main_package_is_small_and_pins_every_platform_exactly(self):
        self.write_inputs()
        self.build()
        main = self.build_main()
        self.assertEqual(main.read_bytes(), self.build_main("again").read_bytes())
        with tarfile.open(main) as archive:
            self.assertEqual(sorted(archive.getnames()), [
                "package/LICENSE", "package/README.md", f"package/{NPM.MAIN_LAUNCHER}", "package/package.json"])
            manifest = json.load(archive.extractfile("package/package.json"))
            self.assertEqual(archive.getmember(f"package/{NPM.MAIN_LAUNCHER}").mode, 0o755)
            self.assertEqual(archive.extractfile("package/LICENSE").read(), self.files[NPM.LICENSE])
            self.assertEqual(archive.extractfile(f"package/{NPM.MAIN_LAUNCHER}").read(),
                             (ROOT / "packaging/npm/oximut.js").read_bytes())
        self.assertEqual((manifest["name"], manifest["version"], manifest["bin"]),
                         ("@lotinha/oximut", VERSION, {"oximut": NPM.MAIN_LAUNCHER}))
        self.assertEqual(manifest["optionalDependencies"], {
            "@lotinha/oximut-linux-x64": VERSION, "@lotinha/oximut-linux-arm64": VERSION,
            "@lotinha/oximut-darwin-arm64": VERSION})
        self.assertEqual(manifest["engines"], {"node": "24.24.0 || 26.15.1"})
        self.assertTrue({"scripts", "dependencies", "os", "cpu", "libc"}.isdisjoint(manifest))

    def test_main_package_requires_every_platform_tarball_and_matching_manifests(self):
        self.write_inputs()
        self.build()
        missing = next(key for key in RELEASE.PLATFORMS if key != self.platform)
        expected = re.escape(f"oximut-{missing}-{VERSION}.tgz")
        with self.assertRaisesRegex(OSError, expected):  # the other platforms' tarballs are absent
            NPM.build_main(self.root / "package", VERSION, self.root / "all")
        self.assertFalse((self.root / "all").exists())
        with self.assertRaisesRegex(ValueError, "invalid npm version"):
            NPM.build_main(self.root / "package", "1.0.0+local", self.root / "bad")

    def rewrite_manifest(self, package, **changes):
        with tarfile.open(package) as archive:
            entries = [(entry, archive.extractfile(entry).read() if entry.isfile() else None)
                       for entry in archive]
        with tarfile.open(package, mode="w:gz", format=tarfile.GNU_FORMAT) as archive:
            for entry, data in entries:
                if entry.name == "package/package.json":
                    manifest = json.loads(data)
                    manifest.update(changes)
                    data = json.dumps(manifest).encode()
                    entry.size = len(data)
                archive.addfile(entry, io.BytesIO(data) if data is not None else None)

    def test_main_package_rejects_a_mismatched_platform_manifest(self):
        self.write_inputs()
        package = self.build()
        for changes in ({"cpu": ["mips"]}, {"version": "9.9.9"}):
            with self.subTest(changes=changes):
                self.rewrite_manifest(package, **changes)
                with self.assertRaisesRegex(ValueError, "unexpected platform package manifest"):
                    NPM.build_main(self.root / "package", VERSION, self.root / "mismatch",
                                   platforms=[self.platform])
                self.assertFalse((self.root / "mismatch").exists())

    def test_rejects_wrong_asset_checksum_and_binary_hash(self):
        self.evidence["binarySha256"] = "0" * 64
        self.write_inputs()
        with self.assertRaisesRegex(ValueError, "binary does not match"):
            self.build()
        (self.root / f"{self.archive_name}.sha256").write_text("wrong\n")
        with self.assertRaisesRegex(ValueError, "prefix checksum mismatch"):
            self.build()
        self.assertFalse((self.root / "package").exists())

    def test_rejects_unqualified_evidence(self):
        machine = self.evidence["host"]["machine"]
        self.evidence["host"]["machine"] = "riscv64"
        self.write_inputs()
        with self.assertRaisesRegex(ValueError, "R3 evidence"):
            self.build()
        self.evidence["host"]["machine"] = machine
        self.evidence["isolation"] = "same-uid"
        self.write_inputs()
        with self.assertRaisesRegex(ValueError, "requested version, commit and tree"):
            self.build()
        self.evidence["isolation"] = HOSTS[self.platform][4]
        self.evidence["source"]["tree"] = "c" * 40
        self.write_inputs()
        with self.assertRaisesRegex(ValueError, "requested version, commit and tree"):
            self.build()

    def test_rejects_native_files_built_for_another_platform(self):
        foreign = {"linux-x64": ELF_ARM64, "linux-arm64": ELF_X64, "darwin-arm64": ELF_X64}[self.platform]
        self.files[NPM.ADDON] = foreign
        self.write_inputs()
        with self.assertRaisesRegex(ValueError, "expected .* for .*zygote-fork.node"):
            self.build()

    def test_rejects_unsafe_paths_and_links(self):
        self.write_inputs(alias_target="../../oximut")
        with self.assertRaisesRegex(ValueError, "unsafe archive path"):
            self.build()
        for name, kind, error in (
            (f"{NPM.PREFIX}/../package.json", tarfile.REGTYPE, "unsafe archive path"),
            (f"{NPM.PREFIX}/{NPM.BINARY}", tarfile.REGTYPE, "duplicate prefix member"),
            (f"{NPM.PREFIX}/{NPM.BUNDLE}/fifo", tarfile.FIFOTYPE, "unsupported prefix member"),
            (f"{NPM.PREFIX}/{NPM.BUNDLE}/hardlink", tarfile.LNKTYPE, "unsupported prefix member"),
        ):
            with self.subTest(name=name):
                entry = tarfile.TarInfo(name)
                entry.type = kind
                self.write_inputs(extra=entry)
                with self.assertRaisesRegex(ValueError, error):
                    self.build()

    def test_rejects_excess_expansion_and_trailing_tar_data(self):
        self.write_inputs(trailing=b"trailing payload")
        with self.assertRaisesRegex(ValueError, "nonzero trailing prefix data"):
            self.build()
        with patch.object(NPM, "MAX_EXPANDED", 1024):
            with self.assertRaisesRegex(ValueError, "expanded prefix limit exceeded"):
                self.build()


class LinuxArm64PackageTest(NpmPackageTest):
    platform = "linux-arm64"


class DarwinArm64PackageTest(NpmPackageTest):
    platform = "darwin-arm64"


class PlatformNamesTest(unittest.TestCase):
    def test_asset_names_carry_the_platform(self):
        self.assertEqual(RELEASE.prefix_archive("1.2.3", "darwin-arm64"), "oximut-1.2.3-darwin-arm64-prefix.tar.gz")
        self.assertEqual(RELEASE.platform_tarball("1.2.3", "linux-arm64"), "oximut-linux-arm64-1.2.3.tgz")
        self.assertEqual(RELEASE.main_tarball("1.2.3"), "oximut-1.2.3.tgz")
        self.assertEqual(RELEASE.platform_package("linux-x64"), "@lotinha/oximut-linux-x64")
        with self.assertRaisesRegex(ValueError, "unsupported platform"):
            RELEASE.prefix_archive("1.2.3", "darwin-x64")

    def test_platform_keys_are_node_platform_and_arch(self):
        for key, spec in RELEASE.PLATFORMS.items():
            self.assertEqual(key, f"{spec['os']}-{spec['cpu']}")


@unittest.skipUnless(shutil.which("node"), "requires Node")
class MainLauncherTest(unittest.TestCase):
    """packaging/npm/oximut.js, run from a node_modules tree with a fake runtime package."""

    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name).resolve()  # macOS: /var is a symlink to /private/var
        modules = self.root / "node_modules/@lotinha"
        self.launcher = modules / "oximut/bin/oximut.js"
        self.launcher.parent.mkdir(parents=True)
        shutil.copy(ROOT / "packaging/npm/oximut.js", self.launcher)
        (self.launcher.parent.parent / "package.json").write_text('{"name":"@lotinha/oximut"}')
        self.runtime = modules / "oximut-linux-x64"
        self.wrapper = self.runtime / NPM.NPM_LAUNCHER
        self.wrapper.parent.mkdir(parents=True)
        (self.runtime / "package.json").write_text('{"name":"@lotinha/oximut-linux-x64"}')
        self.fake = self.root / "fake-platform.cjs"

    def run_launcher(self, *args, platform="linux", arch="x64", stdin=None):
        self.fake.write_text(
            f"Object.defineProperty(process,'platform',{{value:{platform!r}}});"
            f"Object.defineProperty(process,'arch',{{value:{arch!r}}});")
        return subprocess.run(["node", "--require", str(self.fake), str(self.launcher), *args],
                              cwd=self.root, capture_output=True, text=True, timeout=30, input=stdin)

    def write_wrapper(self, body):
        self.wrapper.write_text(f"#!/bin/sh\n{body}\n")
        self.wrapper.chmod(0o755)

    def test_runs_the_platform_wrapper_with_arguments_stdio_and_exit_code(self):
        self.write_wrapper('echo "args:$#:$1:$2" ; cat ; echo oops >&2 ; exit 7')
        result = self.run_launcher("--source", "a file.ts", stdin="piped input")
        self.assertEqual(result.returncode, 7)
        self.assertEqual(result.stdout, "args:2:--source:a file.ts\npiped input")
        self.assertEqual(result.stderr, "oops\n")
        self.write_wrapper("exit 0")
        self.assertEqual(self.run_launcher().returncode, 0)

    def test_reports_the_wrappers_fatal_signal(self):
        self.write_wrapper("kill -TERM $$; sleep 5")
        self.assertEqual(self.run_launcher().returncode, -signal.SIGTERM)

    def test_forwards_termination_to_the_wrapper(self):
        marker = self.root / "terminated"
        self.write_wrapper(f"trap 'touch {marker}; exit 0' TERM\necho ready\nwhile :; do sleep 0.1; done")
        # Hold spawn open until we signal the launcher, even on a fast machine.
        self.fake.write_text("""
            Object.defineProperty(process, 'platform', {value: 'linux'});
            Object.defineProperty(process, 'arch', {value: 'x64'});
            const cp = require('node:child_process');
            const spawn = cp.spawn;
            cp.spawn = (...args) => {
              const child = spawn(...args);
              require('node:fs').readSync(0, Buffer.alloc(1), 0, 1, null);
              return child;
            };
        """)
        with subprocess.Popen(["node", "--require", str(self.fake), str(self.launcher)],
                              cwd=self.root, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                              text=True, start_new_session=True) as process:
            try:
                self.assertEqual(process.stdout.readline(), "ready\n")
                process.send_signal(signal.SIGTERM)
                process.stdin.close()
                self.assertEqual(process.wait(timeout=15), 0)
                self.assertTrue(marker.exists())
            finally:
                # A launcher killed before forwarding can leave the wrapper running.
                try:
                    os.killpg(process.pid, signal.SIGKILL)
                except ProcessLookupError:
                    pass

    def test_reports_a_missing_or_unusable_wrapper(self):
        result = self.run_launcher()
        self.assertEqual(result.returncode, 1)
        self.assertIn(f"the wrapper at {self.wrapper} is missing", result.stderr)

        self.wrapper.write_text("#!/bin/sh\nexit 0\n")
        result = self.run_launcher()
        self.assertEqual(result.returncode, 1)
        self.assertIn(f"the wrapper at {self.wrapper} is not executable", result.stderr)

        # The file exists, so a missing interpreter (Python) is the likely cause.
        self.wrapper.write_text("#!/nonexistent/python3\nexit 0\n")
        self.wrapper.chmod(0o755)
        result = self.run_launcher()
        self.assertEqual(result.returncode, 1)
        self.assertIn("cannot run", result.stderr)
        self.assertIn("Python 3.11 or newer on PATH", result.stderr)

    def test_missing_runtime_package_names_the_package_and_the_fix(self):
        shutil.rmtree(self.runtime)
        result = self.run_launcher()
        self.assertEqual(result.returncode, 1)
        self.assertIn("@lotinha/oximut-linux-x64 is not installed", result.stderr)
        self.assertIn("--omit=optional", result.stderr)
        self.assertEqual(result.stdout, "")

    def test_unsupported_platform_lists_the_supported_ones(self):
        for platform, arch in (("win32", "x64"), ("darwin", "x64"), ("linux", "ia32")):
            with self.subTest(platform=platform, arch=arch):
                result = self.run_launcher(platform=platform, arch=arch)
                self.assertEqual(result.returncode, 1)
                self.assertIn(f"unsupported platform {platform}-{arch}", result.stderr)
                for key in RELEASE.PLATFORMS:
                    self.assertIn(key, result.stderr)

    def test_resolves_each_supported_platforms_package(self):
        for key in RELEASE.PLATFORMS:
            with self.subTest(key=key):
                os_name, cpu = key.split("-")
                package = self.root / "node_modules/@lotinha" / f"oximut-{key}"
                (package / "bin").mkdir(parents=True, exist_ok=True)
                (package / "package.json").write_text("{}")
                wrapper = package / NPM.NPM_LAUNCHER
                wrapper.write_text(f"#!/bin/sh\necho {key}\n")
                wrapper.chmod(0o755)
                result = self.run_launcher(platform=os_name, arch=cpu)
                self.assertEqual((result.returncode, result.stdout), (0, f"{key}\n"), result.stderr)


if __name__ == "__main__":
    unittest.main()
