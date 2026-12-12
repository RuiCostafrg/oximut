![Oximut — Rust + Oxc mutation testing](assets/readme-banner.svg)

# Oximut

Mutation testing for JavaScript and TypeScript, designed around a Rust + Oxc
instrumentation engine and a thin Vitest adapter.

The [1.2.0 release notes](docs/release-notes-1.2.0.md) describe the current
Linux x86-64, Linux arm64 and macOS arm64 distribution; the
[1.1.1 notes](docs/release-notes-1.1.1.md) describe the previous one, and the
[1.1.0 notes](docs/release-notes-1.1.0.md),
[1.0.1 notes](docs/release-notes-1.0.1.md) and
[1.0.0 notes](docs/release-notes-1.0.0.md) the earlier ones.
The repository generates JS/TS mutants with Oxc and executes them with bounded worker concurrency, with text and JSON reports. Persistent
execution is the default: it shares transformed code and one Vitest controller across mutants while
every mutant still runs in a fresh test process (StrykerJS likewise reuses its test-runner process).
`--execution fresh` opts out and remains the correctness reference used in CI.

When switched modules need validation, Oximut runs the suite with instrumentation
enabled and no active mutant. If validation fails, Oximut skips all mutants and
keeps that failure in the report. It reruns the original suite for context only.
The first run may have changed files or databases. Use `--original-baseline` to
run the original suite first and compare test counts. The default can miss a
failure or test count change that only appears when comparing both suites.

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

## Performance

Oximut with default flags against StrykerJS 10.1.1 (`perTest`), Vitest 5.1.2, on hosted GitHub
runners, 2026-12-10, `main` at `938562b`. Stryker runs in the matched scope: limited to the operators
that match Oximut's families, which excludes its `CallExpression` mutants. The tools still generate
slightly different mutant sets (counts within 3%). Ratios are Oximut / Stryker (below 1 is better). Targets: wall
<= 0.50, CPU <= 0.80, memory (peak summed RSS) <= 0.80. **Bold** misses its target, `?` has a 95% interval straddling it.
`2w`/`4w` are matched worker counts. Intervals, mutant counts, CPU models, run links and caveats are in the
[evidence page](benchmarks/results/2026-12-10-three-platforms/README.md).

### Highlights

- **Half of Stryker's wall time or less on 7 of 7 projects on Linux** (each tool runs its own, slightly
  different mutant set; see above): hookable, ufo, pathe, tslog, std-env and both es-toolkit scopes run in
  0.24x–0.48x of Stryker's wall time at 2 and 4 workers (es-toolkit, 4,300 mutants: 0.27x–0.33x). On macOS
  every project is at or below 0.46x; std-env's 0.45x interval still reaches 0.57x. colord-scale, unchanged
  since 2026-12-08, runs in 0.29x (2 workers) and 0.24x (4 workers).
- **Much less CPU work:** 0.21x–0.43x of Stryker's CPU time in all 35 measured cells (Stryker uses 2.3x–4.7x
  more CPU); the 0.80x target is met in 34 of 35, the exception being ufo at 4 workers on arm64, whose
  0.29x interval one outlier round widened to 1.00x.
- **Less memory:** peak summed RSS meets the 0.80x target in 34 of 35 cells: 7 of 7 on macOS (0.38x–0.74x),
  14 of 14 on Linux x64 and 13 of 14 on Linux arm64, down to 0.12x (es-toolkit-no-globalthis, 4 workers).
- **Not there yet:** ufo on Linux arm64 at 2 workers has a summed RSS interval that just crosses 0.80x
  (0.779 [0.723, 0.803]), and at 4 workers its wall and CPU intervals reach 0.95x and 1.00x because one
  outlier round widened them (point estimates 0.31x and 0.29x). std-env's macOS wall interval (0.453
  [0.371, 0.573]) still straddles 0.50x on the noisy 3-CPU VM. std-env now meets every goal on Linux
  (x64 wall 0.400x/0.367x, summed RSS 0.547x/0.437x), down from 0.569x/0.643x wall and 0.877x/1.068x RSS.
- **ufo on arm64, rerun on the same commit:** a 5-round rerun of both ufo cells on Linux arm64
  ([run 48503519351](https://github.com/RuiCostafrg/oximut/actions/runs/48503519351)) had no outlier round and
  met every target: wall 0.331x [0.326, 0.335] / 0.311x [0.305, 0.317], CPU 0.291x / 0.289x [0.283, 0.298] and
  summed RSS 0.740x [0.711, 0.765] / 0.581x at 2 / 4 workers. The 2-worker RSS margin stays small; the table
  below keeps the original run.

Since the [2026-12-08 campaign](benchmarks/results/2026-12-08-three-platforms/README.md), wall cells meeting
the target went from 12/14 to 14/14 on Linux x64, 12/14 to 13/14 on Linux arm64 and 5/7 to 6/7 on macOS;
summed RSS went from 12/14 to 14/14, 12/14 to 13/14 and 6/7 to 7/7. CPU stays met almost everywhere; the one
arm64 cell that left the count (ufo 4 workers, 0.293 [0.287, 1.003]) is an outlier interval, not a slower
point estimate. colord-scale was not rerun and stayed inside every target at its
[2026-12-08 numbers](benchmarks/results/2026-12-08-three-platforms/README.md#colord-scale-linux-x64-only):
0.285/0.244 wall, 0.256/0.211 CPU and 0.700/0.548 RSS at 2 and 4 workers.

All numbers are Oximut divided by Stryker, so lower is better everywhere. Each dot is the median of paired rounds; the line is its 95% interval; the shaded area meets the target.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="benchmarks/results/2026-12-10-three-platforms/charts/wall-dark.svg">
  <img alt="Wall time, Oximut / Stryker, at 2 workers on Linux x64, Linux arm64 and macOS arm64" src="benchmarks/results/2026-12-10-three-platforms/charts/wall-light.svg" width="760">
</picture>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="benchmarks/results/2026-12-10-three-platforms/charts/cpu-dark.svg">
  <img alt="CPU time, Oximut / Stryker, at 2 workers on three platforms" src="benchmarks/results/2026-12-10-three-platforms/charts/cpu-light.svg" width="760">
</picture>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="benchmarks/results/2026-12-10-three-platforms/charts/rss-dark.svg">
  <img alt="Peak memory (summed RSS), Oximut / Stryker, at 2 workers on three platforms" src="benchmarks/results/2026-12-10-three-platforms/charts/rss-light.svg" width="760">
</picture>

Pss (Linux only) splits each shared page among the processes that map it. It is shown for reference;
the memory target is judged on summed RSS, which counts a page once per process that maps it.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="benchmarks/results/2026-12-10-three-platforms/charts/pss-dark.svg">
  <img alt="Peak memory (Pss), Oximut / Stryker, at 2 workers on Linux x64 and arm64" src="benchmarks/results/2026-12-10-three-platforms/charts/pss-light.svg" width="760">
</picture>

The charts are generated from the committed summaries by
[`charts.py`](benchmarks/results/2026-12-10-three-platforms/charts.py); the tables below have every cell,
including 4 workers.

### Linux x64 (`ubuntu-24.04`, 4 vCPUs)

| Project | Wall 2w | Wall 4w | CPU 2w | CPU 4w | Pss 2w | Pss 4w | RSS 2w | RSS 4w |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| es-toolkit | 0.272 | 0.326 | 0.226 | 0.297 | 0.156 | 0.110 | 0.181 | 0.143 |
| es-toolkit-no-globalthis | 0.274 | 0.308 | 0.243 | 0.274 | 0.145 | 0.115 | 0.156 | 0.125 |
| hookable | 0.236 | 0.241 | 0.215 | 0.215 | 0.506 | 0.423 | 0.639 | 0.539 |
| pathe | 0.312 | 0.300 | 0.265 | 0.293 | 0.472 | 0.388 | 0.577 | 0.489 |
| std-env | 0.400 | 0.367 | 0.359 | 0.351 | 0.456 | 0.344 | 0.547 | 0.437 |
| tslog | 0.396 | 0.390 | 0.334 | 0.356 | 0.563 | 0.546 | 0.619 | 0.589 |
| ufo | 0.314 | 0.300 | 0.291 | 0.289 | 0.631 | 0.460 | 0.761 | 0.561 |

- Wall <= 0.50x: met in 14 of 14 cells.
- CPU <= 0.80x: met in 14 of 14 cells.
- Memory (summed RSS) <= 0.80x: met in 14 of 14 cells.

### Linux arm64 (`ubuntu-24.04-arm`, 4 vCPUs)

| Project | Wall 2w | Wall 4w | CPU 2w | CPU 4w | Pss 2w | Pss 4w | RSS 2w | RSS 4w |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| es-toolkit | 0.289 | 0.330 | 0.233 | 0.290 | 0.169 | 0.146 | 0.192 | 0.179 |
| es-toolkit-no-globalthis | 0.275 | 0.300 | 0.223 | 0.269 | 0.153 | 0.111 | 0.163 | 0.120 |
| hookable | 0.262 | 0.271 | 0.228 | 0.237 | 0.515 | 0.420 | 0.645 | 0.541 |
| pathe | 0.366 | 0.344 | 0.323 | 0.335 | 0.495 | 0.390 | 0.572 | 0.487 |
| std-env | 0.440 | 0.380 | 0.396 | 0.358 | 0.466 | 0.351 | 0.548 | 0.445 |
| tslog | 0.459 | 0.478 | 0.389 | 0.425 | 0.535 | 0.551 | 0.591 | 0.595 |
| ufo | 0.335 | 0.314 ? | 0.305 | 0.293 ? | 0.638 | 0.477 | 0.779 ? | 0.586 |

- Wall <= 0.50x: met in 13 of 14 cells; inconclusive: ufo 4w.
- CPU <= 0.80x: met in 13 of 14 cells; inconclusive: ufo 4w.
- Memory (summed RSS) <= 0.80x: met in 13 of 14 cells; inconclusive: ufo 2w.

### macOS arm64 (`macos-15`, 3 CPUs)

| Project | Wall 2w | CPU 2w | RSS 2w |
| --- | --- | --- | --- |
| es-toolkit | 0.348 | 0.307 | 0.426 |
| es-toolkit-no-globalthis | 0.336 | 0.297 | 0.382 |
| hookable | 0.270 | 0.225 | 0.594 |
| pathe | 0.336 | 0.293 | 0.533 |
| std-env | 0.453 ? | 0.401 | 0.492 |
| tslog | 0.457 | 0.378 | 0.638 |
| ufo | 0.308 | 0.265 | 0.741 |

- Wall <= 0.50x: met in 6 of 7 cells; inconclusive: std-env 2w.
- CPU <= 0.80x: met in 7 of 7 cells.
- Memory (summed RSS) <= 0.80x: met in 7 of 7 cells.

### Linux x64, `colord-scale` (206 identical mutants, 2026-12-08)

| Workers | Wall | CPU | RSS |
| --- | --- | --- | --- |
| 2 | 0.285 | 0.256 | 0.700 |
| 4 | 0.244 | 0.211 | 0.548 |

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
This baseline harness requires Linux `/proc` (the multi-project harness also measures on
macOS); the adapter is deliberately restricted to the pinned Vitest version for this milestone.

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
