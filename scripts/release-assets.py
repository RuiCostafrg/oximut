#!/usr/bin/env python3
"""Portable release-asset helpers: pack a validated prefix and write or check SHA-256 sums.

The release matrix includes macOS, where `tar` is bsdtar (it adds PAX headers
and AppleDouble files that the npm repackager rejects) and `sha256sum` may be
missing. These commands behave the same on every runner.
"""
import argparse
import hashlib
from pathlib import Path
import re
import sys
import tarfile

PREFIX = "relocated prefix with spaces"


def pack_prefix(validation, output):
    """Write `<validation>/<PREFIX>` as a GNU tar.gz without owner names or extended headers."""
    root = validation / PREFIX
    if not root.is_dir() or root.is_symlink():
        raise ValueError(f"missing validated prefix directory: {root}")

    def anonymous(entry):
        entry.uid = entry.gid = 0
        entry.uname = entry.gname = ""
        return entry

    with tarfile.open(output, mode="x:gz", format=tarfile.GNU_FORMAT) as archive:
        archive.add(root, arcname=PREFIX, filter=anonymous)


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def write_sums(files):
    # Same format as `sha256sum`: "<hex>  <name>", names relative to the sums file.
    # Reject symlinks like check_sums does: a release asset must be the bytes on disk.
    for path in files:
        if path.is_symlink():
            raise ValueError(f"checksum input is a symlink: {path.name}")
    return "".join(f"{digest(path)}  {path.name}\n" for path in files)


def check_sums(sums_file):
    """Strictly verify every listed file, relative to the sums file's directory."""
    lines = sums_file.read_text().splitlines()
    if not lines:
        raise ValueError(f"no checksums in {sums_file}")
    for line in lines:
        match = re.fullmatch(r"([0-9a-f]{64})  ([^/\0]+)", line)
        if not match:
            raise ValueError(f"malformed checksum line: {line!r}")
        target = sums_file.parent / match[2]
        if target.is_symlink() or not target.is_file() or digest(target) != match[1]:
            raise ValueError(f"checksum mismatch: {match[2]}")
        print(f"{match[2]}: OK")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    pack = commands.add_parser("pack-prefix")
    pack.add_argument("--validation", type=Path, required=True,
                      help="validation output directory holding the relocated prefix")
    pack.add_argument("--output", type=Path, required=True, help="new .tar.gz to write")
    write = commands.add_parser("sums", help="print sha256sum-style lines for files")
    write.add_argument("files", type=Path, nargs="+")
    check = commands.add_parser("check", help="strictly verify the files a sums file lists")
    check.add_argument("sums", type=Path)
    args = parser.parse_args()
    try:
        if args.command == "pack-prefix":
            pack_prefix(args.validation, args.output)
        elif args.command == "sums":
            sys.stdout.write(write_sums(args.files))
        else:
            check_sums(args.sums)
    except (ValueError, OSError, tarfile.TarError) as error:
        parser.exit(1, f"release asset command failed: {error}\n")
