![Oximut — Rust + Oxc mutation testing](assets/readme-banner.svg)

# Oximut

Mutation testing for JavaScript and TypeScript, designed around a Rust + Oxc
instrumentation engine and a thin Vitest adapter.

The [1.1.0 release notes](docs/release-notes-1.1.0.md) describe the current
Linux x86-64, Linux arm64 and macOS arm64 distribution; the
[1.0.1 notes](docs/release-notes-1.0.1.md) describe the previous one and the
[1.0.0 notes](docs/release-notes-1.0.0.md) the initial one.
The repository generates JS/TS mutants with Oxc and executes them with bounded worker concurrency, with text and JSON reports. Persistent
execution is the default: it shares transformed code and one Vitest controller across mutants while
every mutant still runs in a fresh test process (StrykerJS likewise reuses its test-runner process).
`--execution fresh` opts out and remains the correctness reference used in CI.
Test selection is on by default: it collects baseline mutant hits and runs only the covering
tests of each hit file, as StrykerJS `coverageAnalysis: perTest` does, with full-suite fallbacks
when attribution is uncertain (`--no-test-selection` opts out; `--test-selection-granularity file`
runs every test of each hit file instead, the conservative reference).
On Linux the zygote, precollected templates and rolling lanes turn on automatically when their
prerequisites hold (`--no-zygote`, `--no-zygote-precollect` and `--no-rolling-lanes` opt out).
See [Defaults and opt-outs](docs/zygote.md#defaults-and-opt-outs).
Opt-in caching separates instrumentation from outcomes and validates the baseline
on every run. Outcome reuse requires an explicit declaration of complete inputs.
The automatic cache policy learns when outcome validation costs more than fresh
mutation work and selects fresh execution; `--cache-policy always` requests full
validation/reuse. See the [cache decision](docs/cache-performance.md).
Resource admission accounts for the complete owned process tree, reserves memory
headroom, and reports resource exhaustion separately from mutation kills.
It also retains the M0 lifecycle experiments and baseline benchmarks.
See [GitHub Releases](https://github.com/RuiCostafrg/oximut/releases) for available versions and artifacts.
Oximut is a working name.

Use repeatable `--mutators` options to select a comma-separated union of declared
families (`arithmetic`, `array-declaration`, `arrow-function`, `assignment-operator`,
`block-statement`, `boolean-literal`, `comparison-boundary`, `conditional-expression`,
`equality-operator`, `logical-operator`, `method-expression`, `object-literal`,
`optional-chaining`, `regex`, `string-literal`, `unary-operator`, `update-operator`; the
operators of each, and what is not supported, are in
[compatibility.md](docs/compatibility.md#mutation-operators)).
With no filter, all families remain enabled. A filtered report describes only the requested subset;
excluded families are not reported as full-project mutation results. Family filters
are for matched tool comparisons and scoped analysis, not performance-target gaming.

## Goals

- Reuse test workers without changing test outcomes.
- Run the tests that cover each mutant, with conservative fallbacks.
- Cache results only when their inputs remain valid.
- Control total process-tree memory and avoid excessive concurrency.
- Explain every mutant result and every fallback in machine-readable reports.

## Install

On Linux x86-64, Linux arm64 or macOS on Apple silicon, install the prebuilt
package from npm and run it with the `oximut` command:

```sh
npm install --save-dev @lotinha/oximut
npx oximut --help
```

The package is scoped because npm does not accept the unscoped name `oximut`;
the command is unchanged. macOS on Intel and Windows are not supported. See the
[installation guide](docs/install.md) for other channels and requirements.

## Start here

- [Implementation plan](PLAN.md): milestones, dependencies, and acceptance gates.
- [Roadmap](docs/release-roadmap.md): what has shipped, what comes next, and what a support claim requires.
- [Maintenance and release checklist](docs/maintenance.md): pending candidate gates, versioning, and evidence policy.
- [Support policy](SUPPORT.md) and [security reporting](SECURITY.md).
- [M1 runner](docs/m1.md): commands, report semantics, exit codes, and limitations.
- [M2 execution](docs/m2.md): switching, persistent controllers, isolation, and validation.
- [M3 selection](docs/m3.md): baseline attribution, conservative selection, and fallbacks.
- [M4 cache](docs/m4.md): conservative fingerprints, input declarations, and forced execution.
- [M5 budgets](docs/m5.md): worker limits, memory units, admission, and enforcement limits.
- [M6 decision](docs/m6.md): measured scope, release gates, and remaining work.
- [Compatibility](docs/compatibility.md), [report schema](docs/report-schema.md), and [source installation](docs/install.md).
- [GitHub Action](docs/distribution.md#github-action) for installing a verified release on Ubuntu 24.04 x86-64.
- [Zygote workers](docs/zygote.md): Linux fast path, precollect and rolling lanes, on by default when their prerequisites hold (`--no-zygote`, `--no-zygote-precollect`, `--no-rolling-lanes` opt out).
- Concurrency: `--workers` defaults to `auto`, StrykerJS's rule on the CPUs the process may use ([M5](docs/m5.md#worker-count)); `--workers N` overrides it and `--workers 1` runs one job at a time.
- [Architecture](docs/architecture.md): ownership, execution protocol, and correctness rules.
- [Benchmark plan](docs/benchmarks.md): fair comparison with Stryker and success criteria.
- [Vitest lifecycle decision](docs/adr/0001-vitest-lifecycle.md): measured reuse boundaries.
- [Recorded M0 results](benchmarks/results/2026-10-23-m0-arm64/README.md): five-repeat baselines and lifecycle evidence.
- [Recorded M6 results](benchmarks/results/2026-10-26-m6-arm64/README.md): clean and incremental measurements, regressions, and release decision.
- [Benchmark harness](benchmarks/README.md): commands and measurement limitations.
- [Performance gate](docs/perf-gate.md): the CI check that fails a performance regression against the base commit.

## Run the feasibility checks

Use Linux, Node **26.3.1**, npm **11.16.0**, Python **3.13**, and Rust **1.96.0**.
Oxc is pinned to **0.152.0**, compatible with the pinned Rust toolchain. The
JavaScript lockfile pins Vitest/coverage-v8 **5.1.2** and Stryker **10.1.1**.
Historical M0/M2 benchmark results used Vitest **4.1.10**; this migration
does not update recorded measurements. See the [Vitest 5 audit](docs/vitest-5-audit.md).

```sh
npm ci
npm test
npm run experiment
cargo test --workspace --locked
cargo run --locked -p oximut-oxc-smoke -- fixtures/pure/src/logic.ts fixtures/stateful/src/service.ts
```

The experiment writes `.oximut/experiment.json`. It checks discovery, selection,
repeated execution, coverage, import-time environment changes, and cancellation.
The parser smoke check validates dependency compatibility and parsing only; it is
not semantic analysis or a mutation engine.

For baseline timings, choose a new output directory for every invocation:

```sh
python3 benchmarks/run.py --repetitions 5 --warmups 1 --output .oximut/baseline-01
```

This measures ordinary Vitest and Stryker on the same fixtures. It does not compare
an Oximut mutation engine with Stryker. Keep other builds/tests idle while measuring.
The process-tree checks and measurement harness require Linux `/proc`; the adapter
is deliberately restricted to the pinned Vitest version for this milestone.

When running Ubuntu through Android/Termux PRoot, put a Linux Node executable on
`PATH`. An inherited Android Node can fail to load native bindings from Ubuntu
paths. The recorded local measurements describe that environment explicitly.

CI runs on GitHub-hosted runners with a read-only repository token and checkout
credential persistence disabled. Actions are pinned to full commit SHAs;
Dependabot proposes weekly updates to those pins. Superseded runs are cancelled,
and artifact uploads are restricted to baseline measurement results with seven
day retention. CI audits npm dependencies for moderate or higher advisories;
Dependabot also proposes npm and Cargo dependency updates.

## Layout

The M1 components implement the correctness reference. M2 adds controller reuse
and mutation switching (now the default execution). M3 adds conservative test selection (now the default). M4 adds
opt-in instrumentation and outcome caching. M5 adds central worker scheduling
and best-effort memory admission.

- `crates/cli`: resource admission, isolated workers, configuration, and reporting.
- `crates/instrument`: Oxc parsing, mutation generation, source maps.
- `crates/core`: mutant identities, protocol types, and outcome semantics.
- `packages/vitest-adapter`: Node worker, Vitest lifecycle, and transform plugin.
- `fixtures`: semantic and isolation regression projects.
- `benchmarks`: pinned projects, runner scripts, raw measurements.

## Initial scope

Node execution with Vitest, JavaScript/TypeScript ESM, and a small
documented set of expression mutations. Expand compatibility from the pinned
combination only when supported by tests.

Browser mode, Jest, framework-specific source formats, and TypeScript semantic
checking are deferred. Unsupported constructs
must be reported, not silently treated as covered or successfully tested.
Concurrent workers require tests whose external inputs and outputs are isolated.
The default `--workers auto` runs as many workers as the usable CPUs allow
(StrykerJS's rule; see [M5](docs/m5.md#worker-count)); a project whose tests share
ports, files or databases should pass `--workers 1`.

## References

- [Oxc parser](https://oxc.rs/docs/guide/usage/parser)
- [Vitest advanced APIs](https://vitest.dev/guide/advanced/)
- [Vitest reporters](https://vitest.dev/guide/advanced/reporters.html)
- [Stryker architecture](https://stryker-mutator.io/docs/stryker-js/guides/create-a-plugin/)
- [Stryker configuration](https://stryker-mutator.io/docs/stryker-js/configuration/)

Licensed under [MIT](LICENSE). `oximut` remains a working name; see the
[M6 decision](docs/m6.md) before treating this prototype as a public alpha.
