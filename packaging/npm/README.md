# Oximut

Oximut mutation-tests JavaScript and TypeScript with Vitest.

```sh
npm install --save-dev @lotinha/oximut
npx oximut --help
```

The package contains only a small launcher. The prebuilt Oximut CLI, Vitest
adapter, native zygote addon, and locked dependencies are in a per-platform
package that npm installs as an optional dependency of the one that matches
your machine:

| Platform | Package | Validated on |
| --- | --- | --- |
| Linux x86-64 (glibc) | `@lotinha/oximut-linux-x64` | Ubuntu 24.04 (glibc 2.39) |
| Linux arm64 (glibc) | `@lotinha/oximut-linux-arm64` | Ubuntu 24.04 (glibc 2.39) |
| macOS arm64 (Apple silicon) | `@lotinha/oximut-darwin-arm64` | macOS 15 on Apple silicon |

Other platforms (macOS on Intel, Windows, musl-based Linux) are not supported.
Do not install with `--omit=optional` or `--no-optional`: the runtime would be
missing and `oximut` would say so. Use the Node version declared in this
package's `engines` field and Python 3.11 or newer on PATH.

The npm package is scoped as `@lotinha/oximut` because npm does not accept the
unscoped name `oximut`. The command it installs is still `oximut`.

Install and configure Vitest in the project you want to mutation-test. See
[Oximut's installation guide](https://github.com/RuiCostafrg/oximut/blob/main/docs/install.md)
for project setup and CLI usage.
