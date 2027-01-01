import hashlib
import importlib.util
import json
from pathlib import Path
import shutil
import subprocess
import tarfile
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]


def load(name):
    spec = importlib.util.spec_from_file_location(name.replace("-", "_"), ROOT / "scripts" / f"{name}.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


RELEASE = load("release_platforms")
HOMEBREW = load("release-homebrew")
ASSETS = load("release-assets")
VERSION = "1.2.3"
HOSTS = {
    "linux-x64": ("Linux", "x86_64", "Linux-azure-x86_64-with-glibc2.39"),
    "linux-arm64": ("Linux", "aarch64", "Linux-azure-aarch64-with-glibc2.39"),
    "darwin-arm64": ("Darwin", "arm64", "macOS-15.1-arm64-arm-64bit"),
}


class HomebrewFormulaTest(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.assets = Path(temporary.name)
        self.prefix_sha, self.binary_sha = {}, {}
        for key, (system, machine, description) in HOSTS.items():
            prefix = self.assets / RELEASE.prefix_archive(VERSION, key)
            prefix.write_bytes(f"prefix {key}".encode())
            self.prefix_sha[key] = hashlib.sha256(prefix.read_bytes()).hexdigest()
            self.binary_sha[key] = hashlib.sha256(f"binary {key}".encode()).hexdigest()
            self.write_evidence(key)

    def write_evidence(self, key, **changes):
        system, machine, description = HOSTS[key]
        evidence = {"version": VERSION, "status": "passed", "binarySha256": self.binary_sha[key],
                    "host": {"system": system, "machine": machine, "platform": description}, **changes}
        (self.assets / RELEASE.evidence_name(VERSION, key)).write_text(json.dumps(evidence))

    def test_formula_points_each_platform_at_its_own_prefix_and_binary(self):
        formula = HOMEBREW.render(self.assets, VERSION)
        for key in HOSTS:
            self.assertIn(f"/v{VERSION}/oximut-{VERSION}-{key}-prefix.tar.gz", formula)
            self.assertIn(self.prefix_sha[key], formula)
            self.assertIn(f'"{key}"', formula)
            self.assertIn(self.binary_sha[key], formula)
        for block in ("on_linux do", "on_intel do", "on_arm do", "on_macos do"):
            self.assertIn(block, formula)
        self.assertIn("node-v26.15.1-darwin-arm64.tar.xz", formula)
        self.assertIn("node-v26.15.1-linux-arm64.tar.xz", formula)
        self.assertNotIn("validated-prefix.tar.gz", formula)
        self.assertNotRegex(formula, r"@[A-Z0-9_]+@")

    def test_macos_intel_stops_the_install_with_an_explanation(self):
        formula = HOMEBREW.render(self.assets, VERSION)
        self.assertRegex(formula, r'odie "[^"]*macOS on Intel is not supported[^"]*" if OS\.mac\? && Hardware::CPU\.intel\?')
        # The check runs before anything is installed or staged.
        self.assertLess(formula.index("macOS on Intel is not supported"), formula.index("(libexec/"))

    def test_formula_has_valid_ruby_syntax(self):
        if not shutil.which("ruby"):
            self.skipTest("requires ruby")
        formula = self.assets / "oximut.rb"
        formula.write_text(HOMEBREW.render(self.assets, VERSION))
        subprocess.run(["ruby", "-c", str(formula)], check=True, capture_output=True)

    def test_rejects_missing_or_mismatched_platform_evidence(self):
        self.write_evidence("linux-arm64", version="9.9.9")
        with self.assertRaisesRegex(ValueError, "linux-arm64: release version or binary digest"):
            HOMEBREW.render(self.assets, VERSION)
        self.write_evidence("linux-arm64")
        self.write_evidence("darwin-arm64", host={"system": "Linux", "machine": "x86_64", "platform": "x"})
        with self.assertRaisesRegex(ValueError, "R3 evidence"):
            HOMEBREW.render(self.assets, VERSION)
        self.write_evidence("darwin-arm64")
        (self.assets / RELEASE.prefix_archive(VERSION, "darwin-arm64")).unlink()
        with self.assertRaises(OSError):
            HOMEBREW.render(self.assets, VERSION)
        with self.assertRaisesRegex(ValueError, "invalid release version"):
            HOMEBREW.render(self.assets, "1.2")


class ReleaseAssetsTest(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)

    def test_pack_prefix_writes_a_plain_gnu_tar_with_modes_links_and_no_owners(self):
        root = self.root / "validation" / ASSETS.PREFIX
        (root / "bin").mkdir(parents=True)
        (root / "lib/oximut/node_modules/.bin").mkdir(parents=True)
        (root / "bin/oximut").write_text("#!/bin/sh\n")
        (root / "bin/oximut").chmod(0o755)
        (root / "lib/oximut/node_modules/vitest.mjs").write_text("export {};\n")
        (root / "lib/oximut/node_modules/.bin/vitest").symlink_to("../vitest.mjs")
        output = self.root / "prefix.tar.gz"
        ASSETS.pack_prefix(self.root / "validation", output)
        with tarfile.open(output) as archive:
            members = {entry.name: entry for entry in archive}
            self.assertEqual(members[ASSETS.PREFIX].isdir(), True)
            self.assertEqual(members[f"{ASSETS.PREFIX}/bin/oximut"].mode, 0o755)
            self.assertTrue(members[f"{ASSETS.PREFIX}/lib/oximut/node_modules/.bin/vitest"].issym())
            self.assertTrue(all(not entry.pax_headers and (entry.uid, entry.gid, entry.uname, entry.gname)
                                == (0, 0, "", "") for entry in members.values()))
            self.assertFalse(any("/._" in name for name in members))
        with self.assertRaises(FileExistsError):
            ASSETS.pack_prefix(self.root / "validation", output)
        with self.assertRaisesRegex(ValueError, "missing validated prefix"):
            ASSETS.pack_prefix(self.root / "elsewhere", self.root / "other.tar.gz")

    def test_checksums_round_trip_and_reject_changes(self):
        files = [self.root / "a.bin", self.root / "b name.txt"]
        files[0].write_bytes(b"one")
        files[1].write_bytes(b"two")
        sums = self.root / "SHA256SUMS"
        sums.write_text(ASSETS.write_sums(files))
        self.assertEqual(sums.read_text().splitlines()[0], f"{hashlib.sha256(b'one').hexdigest()}  a.bin")
        ASSETS.check_sums(sums)
        files[1].write_bytes(b"changed")
        with self.assertRaisesRegex(ValueError, "checksum mismatch: b name.txt"):
            ASSETS.check_sums(sums)
        files[1].write_bytes(b"two")
        sums.write_text(sums.read_text() + "../../escape\n")
        with self.assertRaisesRegex(ValueError, "malformed"):
            ASSETS.check_sums(sums)
        sums.write_text("")
        with self.assertRaisesRegex(ValueError, "no checksums"):
            ASSETS.check_sums(sums)

    def test_checksum_inputs_reject_symlinks(self):
        target = self.root / "a.bin"
        target.write_bytes(b"one")
        link = self.root / "link.bin"
        link.symlink_to(target)
        with self.assertRaisesRegex(ValueError, "checksum input is a symlink: link.bin"):
            ASSETS.write_sums([target, link])


if __name__ == "__main__":
    unittest.main()
