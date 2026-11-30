#!/usr/bin/env python3
"""Render the Homebrew formula for the qualified release prefixes of every platform."""
import argparse
import hashlib
import importlib.util
import json
from pathlib import Path
import re

_spec = importlib.util.spec_from_file_location("release_platforms", Path(__file__).with_name("release_platforms.py"))
RELEASE = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(RELEASE)


def render(assets, version):
    """Fill the template from `assets`, which holds each platform's prefix and evidence."""
    if not re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+(?:-rc\.[0-9]+)?", version):
        raise ValueError("invalid release version")
    text = (Path(__file__).resolve().parents[1] / "packaging/homebrew/oximut.rb.in").read_text()
    text = text.replace("@VERSION@", version)
    for key in RELEASE.PLATFORMS:
        tag = key.upper().replace("-", "_")
        validation = json.loads((assets / RELEASE.evidence_name(version, key)).read_text())
        binary_sha = validation.get("binarySha256", "")
        if (validation.get("version") != version or validation.get("status") != "passed"
                or not re.fullmatch(r"[0-9a-f]{64}", binary_sha)):
            raise ValueError(f"{key}: release version or binary digest does not match validation evidence")
        RELEASE.check_host(key, validation["host"])
        with (assets / RELEASE.prefix_archive(version, key)).open("rb") as stream:
            prefix_sha = hashlib.file_digest(stream, "sha256").hexdigest()
        text = text.replace(f"@{tag}_PREFIX_SHA256@", prefix_sha).replace(f"@{tag}_BINARY_SHA256@", binary_sha)
    if re.search(r"@[A-Z0-9_]+@", text):
        raise ValueError("unfilled formula placeholder")
    return text


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--assets", required=True, type=Path,
                        help="directory with each platform's prefix and r3-validation evidence")
    parser.add_argument("--version", required=True)
    args = parser.parse_args()
    try:
        print(render(args.assets, args.version), end="")
    except (ValueError, TypeError, KeyError, OSError) as error:
        parser.exit(1, f"formula generation failed: {error}\n")
