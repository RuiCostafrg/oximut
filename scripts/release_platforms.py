"""Release platforms and the asset names derived from them (shared by release tooling)."""
import platform

# Keys follow npm's `${process.platform}-${process.arch}`, so the npm launcher
# can resolve its platform package from them without a lookup table.
PLATFORMS = {
    "linux-x64": {
        "os": "linux", "cpu": "x64", "libc": "glibc", "runner": "ubuntu-24.04",
        "system": "Linux", "machine": "x86_64", "elf_machine": 62,
        "isolation": "bubblewrap-pid-mount-v1",
        "label": "Linux x86-64 (glibc)",
    },
    "linux-arm64": {
        "os": "linux", "cpu": "arm64", "libc": "glibc", "runner": "ubuntu-24.04-arm",
        "system": "Linux", "machine": "aarch64", "elf_machine": 183,
        "isolation": "bubblewrap-pid-mount-v1",
        "label": "Linux arm64 (glibc)",
    },
    # macOS has no bubblewrap or equivalent unprivileged namespace sandbox, so
    # its validation runs unsandboxed on a disposable CI runner.
    "darwin-arm64": {
        "os": "darwin", "cpu": "arm64", "libc": None, "runner": "macos-15",
        "system": "Darwin", "machine": "arm64", "macho_cputype": 0x0100000C,
        "isolation": "unsandboxed-darwin-v1",
        "label": "macOS arm64 (Apple silicon)",
    },
}
MAIN_PACKAGE = "@lotinha/oximut"
GLIBC_VERSION = "2.39"  # Ubuntu 24.04, the Linux validation host.


def require(condition, message):
    if not condition:
        raise ValueError(message)


def spec(key):
    require(key in PLATFORMS, f"unsupported platform {key!r}; expected one of {sorted(PLATFORMS)}")
    return PLATFORMS[key]


def host_platform():
    system, machine = platform.system(), platform.machine()
    for key, value in PLATFORMS.items():
        if (value["system"], value["machine"]) == (system, machine):
            return key
    raise ValueError(f"unsupported host {system}-{machine}")


def platform_package(key):
    return f"{MAIN_PACKAGE}-{spec(key)['os']}-{spec(key)['cpu']}"


def prefix_archive(version, key):
    spec(key)
    return f"oximut-{version}-{key}-prefix.tar.gz"


def evidence_name(version, key):
    spec(key)
    return f"oximut-{version}-{key}-r3-validation.evidence.json"


def platform_tarball(version, key):
    spec(key)
    return f"oximut-{key}-{version}.tgz"


def main_tarball(version):
    return f"oximut-{version}.tgz"


def check_host(key, host):
    """Check R3 evidence's recorded host against the platform it claims."""
    value = spec(key)
    require(host["system"] == value["system"] and host["machine"] == value["machine"],
            f"expected {value['label']} R3 evidence")
    if value["os"] == "linux":
        require(host["platform"].endswith(f"-{value['machine']}-with-glibc{GLIBC_VERSION}"),
                f"expected {value['label']} R3 evidence with glibc {GLIBC_VERSION}")


if __name__ == "__main__":
    import argparse
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("command", choices=("list",), help="print the release platform keys")
    parser.parse_args()
    print(" ".join(PLATFORMS))
