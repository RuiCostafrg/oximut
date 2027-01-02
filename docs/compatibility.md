# Compatibility and support boundary

Oximut 2.6.0 targets Ubuntu 24.04 Linux x86-64 with the pinned toolchain
and one Node Vitest project. The runtime matrix also names historical
developer and release-candidate environments. Linux arm64 and macOS arm64
(Apple Silicon) are supported runtimes with their own CI jobs; see
[Platform support](#platform-support).

## Runtime matrix

| Component | Required or pinned value | Evidence and boundary |
| --- | --- | --- |
| Host kernel/process model | Linux with readable `/proc`, `prctl(PR_SET_CHILD_SUBREAPER)`, process signaling, `waitpid`, and `pidfd_open` (Linux ≥ 5.3) plus `pidfd_send_signal` (Linux ≥ 5.1), neither blocked by seccomp | Required by the Rust resource/process-tree controller, the native coordinator's identity-verified signaling (persistent execution fails closed without pidfd), and the Python supervisor of the custom-adapter relay. Windows is unsupported; macOS arm64 uses the substitutions in [Platform support](#platform-support). |
| Demonstrated host | Android 12, aarch64, Ubuntu userspace under Termux PRoot; Linux kernel reported as `6.17.0-PRoot-Distro` in the M0 lifecycle record | M0/M2 and M6 fixtures and benchmarks ran here. This is one environment, not a claim for all Linux distributions, kernels, or containers. |
| Release-candidate host (1.0.0-rc.3) | Ubuntu 24.04 Linux x86_64 (glibc 2.39), GitHub-hosted runner | The R3 exact-artifact gate (install once, relocate, fresh and persistent smoke with `--require-zygote`) and the benchmark runs in the [rc.3 notes](release-notes-1.0.0-rc.3.md) used this host. Only this host is claimed for the prebuilt prefix; other Linux hosts need their own validation. |
| Zygote addon | Linux with glibc ≥ 2.34 or macOS arm64 (Xcode command-line tools: `clang` and the Node headers), and a C compiler at build time | Auto-on for persistent runs on Linux and macOS; musl, a missing compiler or a load failure falls back to normal workers with identical outcomes. See [zygote.md](zygote.md). |
| Node.js | `26.15.1`, or `24.24.0` from Oximut 2.6.0; native build for the host | `package.json` accepts both. `.node-version` pins `26.15.1`, which builds the releases and runs on every pull request; CI also runs the test suites and the outcome parity corpus on `24.24.0` on `main` and before a release. Releases up to 2.5.0 do not support Node 24. Recorded runs up to 2.4.1, including M0/M2, used `26.3.1`. Adapter code records `process.version` but does not reject other Node versions; other versions have no compatibility evidence. Android/Termux Node cannot replace the Linux binary when Linux native dependencies are loaded. |
| npm | `11.21.3` | Pinned in `package.json`; use `npm ci` with the committed lockfile. |
| Python | `3.13` in the pinned feasibility environment | Linux process supervision requires Python 3 and the standard library. The recorded supervisor executable is the Termux host Python 3.13.13. Other Python versions are not separately validated. |
| Rust / Cargo | `1.96.0`, minimal toolchain with `clippy` and `rustfmt` | Exact toolchain in `rust-toolchain.toml`; workspace declares Rust 1.96.0. |
| Oxc crates | `0.152.0` | Exact versions pinned in `Cargo.toml` and `Cargo.lock`. |
| Vitest | `5.1.2` exactly | All adapter entrypoints reject any other version at initialization. The lockfile pins this version. Historical M0/M2 lifecycle and benchmark records used `4.1.10`; those results are not current-version support evidence. |
| `@vitest/coverage-v8` | `5.1.2` | Lockfile-pinned with Vitest; used by the M0 lifecycle coverage oracle. M3 uses conservative runtime probes. |
| Stryker (benchmark dependency only) | Core and Vitest runner `10.3.0` | Pinned for the baseline benchmark harness; not required to run Oximut. |

The [Vitest 5 audit](vitest-5-audit.md) records internal contracts and migration fixes.
The adapter disables filesystem module caching because transformed mutations do
not change source bytes on disk.

Reproduce the current pinned setup and project checks with:

```sh
npm ci
cargo build --locked -p oximut-cli
python3 -m unittest discover -s tests -v
node --test packages/vitest-adapter/test/*.test.mjs
```

The integration checks are fixture acceptance evidence on the documented Linux
host and the CI jobs above, not a full cross-platform test matrix. The CLI uses
`/proc` Pss accounting on Linux and libproc RSS accounting on macOS; M5 resource
claims do not transfer between operating systems.
Memory control is sampled admission and cancellation, not a newly installed hard
limit. A container's visible cgroup limits may further constrain it.

## Platform support

| Platform | Status | CI job (not a required check) |
| --- | --- | --- |
| Linux x86-64, glibc | Reference platform: every feature, performance gate and release validation. | `Correctness and feasibility` |
| Linux arm64, glibc | Same code paths as x86-64 (no platform branches); the Rust tests, adapter tests, fixtures, M1-M5 acceptance and the zygote addon run on a native arm64 runner. | `Linux arm64 (ubuntu-24.04-arm)` |
| macOS arm64 (Apple Silicon) | Supported with the differences below. | `macOS arm64 (macos-15, ...)` |

macOS has no `/proc`, no `PR_SET_CHILD_SUBREAPER` and no pidfd. The Linux code
paths are unchanged; macOS substitutes:

- **Process discovery**: libproc (`proc_listallpids`, `proc_pidinfo` with
  `PROC_PIDTBSDINFO`) in place of `/proc`. The per-task `children` walk used for
  cheap periodic samples does not exist; every sample uses broad discovery.
- **Memory**: `proc_pidinfo(PROC_PIDTASKINFO)` resident size. macOS has no
  proportional set size (Linux Pss), so the reported figure is plain **RSS**: a
  page shared copy-on-write between forks is counted once per process, and the
  admission budget and `peakAggregateRssBytes` are therefore higher than the
  real footprint of a fork-heavy run. `MemTotal` is `hw.memsize`; the available
  figure is free plus inactive pages. The report's `measurement` text says which
  source was used.
- **Descendant ownership (no subreaper)**: every supervised child is started in
  its own process group, bound to the start time of its leader (a reused PID is
  never claimed), and a process orphaned inside a group Oximut owns is attributed
  to the group's leader while it lives, otherwise to the run, which reproduces what
  the subreaper adopts on Linux. Each run also exports a fresh `OXIMUT_OWNER_TAG`
  that descendants inherit, so a process that leaves the group (`setsid`/`setpgid`)
  is still attributed. A process that leaves its group after its parent exited
  **and** starts with an environment that drops `OXIMUT_OWNER_TAG` **escapes** this
  accounting and is neither reported as a leak nor killed; Linux's subreaper
  still reaches it.
- **Identity-bound signalling**: no pidfd, so cleanup re-reads a process's
  identity (PID plus start time) immediately before `kill(2)`. Only the window
  between the two calls can hit a reused PID.
- **Exit waits**: kqueue `EVFILT_PROC`/`NOTE_EXIT` in place of pidfd polling.
- **Liveness probes** (CPU time and process tree of a lane worker) ask libproc
  through the zygote addon instead of reading `/proc`; without a built addon they
  call `ps`, which is much slower.
- **Python supervisor** (legacy M0/M2 relay): libproc identities, a process group
  and a re-read before `kill`, as above.
- **Zygote**: see [zygote.md](zygote.md#macos).

The candidate sandbox (bubblewrap) and the performance gate are Linux-only.

## Project and execution scope

The adapter targets one Vitest project using the Node environment, one isolated
fork, one worker per execution slot, sequential test files/tests, and the pinned
Vitest lifecycle APIs. Resolved settings outside required isolation/resource
constraints, including non-Node environments, fail explicitly. The runner sets
sequential-file execution at the root and validates resolved project pool,
isolation, worker count, concurrency, environment, and single-project scope.
Persistent execution defaults to fresh forks per test file. `--isolation fresh-thread` opts into fresh Vitest worker threads; see [m2.md](m2.md) for its semantics. The real-project benchmark measures the default unless its dispatch input passes extra arguments.
Persistent mode falls back to a fresh controller for project features such as
custom Vite plugins, global setup, or symlinked project inputs. It still uses
fresh test forks. A controller fallback does not bypass M5
configuration validation: a multi-project configuration remains unsupported in
either execution mode.

Instrumentation supports a deliberately small JS/TS expression set: the operator
families listed under [Mutation operators](#mutation-operators). Type-only syntax, declaration files, ambient declarations, enums,
namespaces, and decorator expressions are excluded; unsupported contexts are
diagnosed. This is not TypeScript semantic checking. Source scope is JS/TS ESM
through the supported Vitest/Vite transform graph. Browser projects, Jest,
framework-specific formats, native/custom VM execution, and arbitrary plugin
graphs have no support claim.

## Mutation operators

Seventeen families are on by default; `--mutators` selects a subset (a report records
exactly which). Each mutant is one edit that Oxc locates in the syntax tree: an
operator token, a literal, a statement list or an expression, so text that merely looks
like code in a comment or a string is never touched. The operators and replacements
follow StrykerJS's operators of the same names (the source of each is the
`packages/instrument` mutators of StrykerJS 10), so the mutants are equivalent to
Stryker's wherever the tables overlap; the differences are listed below.

| Family | Rewrites | StrykerJS operator |
| --- | --- | --- |
| `boolean-literal` | `true` → `false`, `false` → `true` | BooleanLiteral (see `unary-operator` for `!x`) |
| `comparison-boundary` | `<` → `<=`, `<=` → `<`, `>` → `>=`, `>=` → `>` | EqualityOperator |
| `equality-operator` | `===` → `!==`, `!==` → `===`, `==` → `!=`, `!=` → `==`; and the other rewrite of each comparison: `<` → `>=`, `<=` → `>`, `>` → `<=`, `>=` → `<` | EqualityOperator |
| `arithmetic` | `+` → `-`, `-` → `+`, `*` → `/`, `/` → `*` | ArithmeticOperator (which also rewrites `%`; Oximut does not yet) |
| `logical-operator` | `&&` → `\|\|`, `\|\|` → `&&`, `??` → `&&` | LogicalOperator |
| `unary-operator` | `-x` → `+x`, `+x` → `-x`, `~x` → `x`, `!x` → `x` | UnaryOperator, plus BooleanLiteral's negation removal |
| `update-operator` | `x++` → `x--`, `x--` → `x++`, `++x` → `--x`, `--x` → `++x` | UpdateOperator |
| `assignment-operator` | `+=` ↔ `-=`, `*=` ↔ `/=`, `<<=` ↔ `>>=`, `&=` ↔ `\|=`, `&&=` ↔ `\|\|=`, `%=` → `*=`, `??=` → `&&=` | AssignmentOperator |
| `string-literal` | `"x"` → `""`; `""` → `"Oximut was here!"`; `` `a${b}` `` → ` `` `; `` `` `` → `` `Oximut was here!` `` | StringLiteral |
| `array-declaration` | `[a, b]` → `[]`; `[]` → `["Oximut was here"]`; `new Array(a, b)` / `Array(a, b)` → `new Array()` / `Array()`; `new Array()` / `Array()` → `new Array([])` / `Array([])` | ArrayDeclaration |
| `object-literal` | `{ a: 1 }` → `{}` (empty objects are left alone) | ObjectLiteral |
| `conditional-expression` | an `if` test → `true` and `false`; a loop test (`while`, `do`-`while`, `for`) → `false`; a comparison (`==`, `!=`, `===`, `!==`, `<`, `<=`, `>`, `>=`) or `&&`/`\|\|` anywhere → `true` and `false`, minus the constant its logical parent already applies (`false` under `\|\|`, `true` under `&&`); the statements of a `case` that does something → nothing (fall through) | ConditionalExpression |
| `block-statement` | the statements of a non-empty block or function body → nothing | BlockStatement |
| `optional-chaining` | `a?.b` → `a.b`, `a?.[x]` → `a[x]`, `a?.()` → `a()`, one `?.` at a time | OptionalChaining |
| `regex` | `^` and `$` removed; `[abc]` ↔ `[^abc]`; `\d` ↔ `\D`, `\w` ↔ `\W`, `\s` ↔ `\S`, `\v` → `\V`; `\p{L}` ↔ `\P{L}` with `u`/`v`; quantifiers removed (`a*`, `a{2,4}`, including a lazy `?`); `(?=` ↔ `(?!`, `(?<=` ↔ `(?<!`; regex literals and `new RegExp("...")` pattern strings; a mutant that would not be valid syntax is excluded (for a constructor, when its flags are absent or a string literal and the original pattern is itself valid), and so is a string with a lone surrogate | Regex (weapon-regex level 1) |
| `method-expression` | Stryker's table: `endsWith` ↔ `startsWith`, `every` ↔ `some`, `min` ↔ `max`, `toLowerCase` ↔ `toUpperCase`, `toLocaleLowerCase` ↔ `toLocaleUpperCase`, `trimEnd` ↔ `trimStart`, `setDate`/`setUTCDate` → `setTime` (and `setTime` → `setDate`), `setFullYear` ↔ `setMonth`, `setHours` ↔ `setMinutes`, `setSeconds` ↔ `setMilliseconds` and the same four `setUTC*` pairs; `charAt`, `filter`, `reverse`, `slice`, `sort`, `substr`, `substring` and `trim` calls are removed, leaving the receiver (`s.trim()` → `s`) | MethodExpression |
| `arrow-function` | `() => x` → `() => undefined` (body only; an arrow already returning `undefined` is left alone) | ArrowFunction |

Where a switch or replacement would be unsafe the family is conservative, and each
omission is diagnosed:

* **Strings and templates** are not mutated in import/export declarations, `require()`,
  `import()` and `Symbol()` arguments, directives and string-valued expression statements,
  JSX attribute values, `export default "x"`, property keys (quoted, computed or
  class), TypeScript type positions, enums or namespaces. A template literal that is the
  quasi of a tagged template is not mutated either: a tag receives the template's parts,
  and Oximut's mutation switch would hand it a plain value.
* **Vite's `import.meta.glob()` and `import.meta.hot.accept()`** calls have no mutants
  inside: Vite reads their arguments from the source text and accepts only literals.
* **Blocks** keep directives (`"use strict"`); static blocks and empty bodies have no
  mutant; the body of a constructor that calls `super(...)` is not emptied (a derived
  class that never calls `super` only throws when built). StrykerJS only protects
  such constructors in TypeScript classes with parameter properties or initialized fields.
  A function body that declares a function's name twice (`var g; function g() {}`) is not
  emptied either: the switch puts the body in a block, where that is a syntax error.
* **`case` clauses** that declare names (`let`, `const`, `class`, `function`) are not
  emptied: the names belong to the whole `switch`.
* **Optional chains** are mutated one `?.` at a time and switched as a whole chain, never
  as one element. A chain that is the operand of `delete` or the callee of a call or tagged
  template (`delete a?.b`, `(a?.b)()`, `(a?.b as F)()`) is not mutated: parenthesizing it
  would turn a reference into a value.
* `arrow-function` replaces the arrow's body, so parameters, defaults and patterns still
  run (StrykerJS replaces the whole arrow with `() => undefined`).
* `conditional-expression` follows StrykerJS in not mutating the test of a ternary unless it
  is itself a comparison or `&&`/`\|\|`; it does not mutate a missing `for (;;)` test.
* `new Array` without parentheses is not mutated.

Not supported:

* Stryker's `ArithmeticOperator` `%` rewrite and the `for (;;)` test above.

Notes:

* Each StrykerJS comparison rewrite appears once: `comparison-boundary` has the
  boundary change and `equality-operator` the others, so selecting both gives
  StrykerJS's EqualityOperator mutants and no duplicates.
* `!x` → `x` is grouped under `unary-operator` (it is a prefix-operator edit), not
  `boolean-literal`; `boolean-literal` generates exactly what it always has.
  The replacement is empty and the reported original is the `!` token.
* A mutant is dropped, with a diagnostic, when its operator token cannot be located
  between its operands, when a prefix replacement would fuse with the preceding
  token (`a-+b` would become `a--b`; `typeof!x` would lose its keyword), when the
  replacement leaves the file unchanged, or when the edited file no longer parses
  (`1?.b` would become `1.b`).
* Regex replacements on the same span keep the parser's insertion order, not
  Stryker's order; the set of replacements is the same.
* Edits that yield exactly the same file produce one mutant, except for the first three
  families, whose mutants are never merged; when a newer family would repeat an older
  family's mutant (`if (true)` → `if (false)`), the older mutant is the one kept.
* Mutant identities hash file identity, content, span, family and replacement, so
  adding families never changes the identity of a mutant that an older family
  produced; the unit tests record identities from before the operator families and
  from each wave of families added since.
* Selecting families shapes instrumentation too: unselected families add no mutation
  switches or coverage probes, and the instrumentation cache keys on the selection.
* The shared (switched) module keeps every mutant's meaning: a family that removes or
  replaces whole subtrees (arrays, objects, blocks, strings) leaves one copy of what it
  encloses, and a block is guarded with `if (active) {} else { .. }` because a statement
  cannot sit in a conditional expression.

Test selection is on by default (`--no-test-selection` opts out) and runs the covering tests of each hit file when
attribution is sound (`--test-selection-granularity file` keeps whole test files, the conservative reference);
uncertain attribution falls back to broader execution. External files, services,
time, randomness, and other undeclared behavior remain outside outcome-cache
correctness guarantees. Outcome caching requires the user assertion
`--cache-inputs-complete`; do not use it when relevant inputs are uncontrolled.
Concurrent workers require tests with isolated external inputs and outputs.
`--workers` defaults to `auto` (StrykerJS's rule on the usable CPUs, see
[M5](m5.md#worker-count)); pass `--workers 1` for a project whose tests share
ports, files or databases.

For milestone behavior and known limitations, see [M1](m1.md), [M2](m2.md),
[M3](m3.md), [M4](m4.md), and [M5](m5.md). The schema and command-line outcomes
are described in [the report reference](report-schema.md).

The [R1 contract audit](contract-audit.md) maps the supported behavior, rejected
settings, and conservative fallbacks to repository acceptance checks.
