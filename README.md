![Oximut — Rust + Oxc mutation testing](assets/readme-banner.svg)

# Oximut

Mutation testing for JavaScript and TypeScript, designed around a Rust + Oxc
instrumentation engine and a thin Vitest adapter.

The [1.1.1 release notes](docs/release-notes-1.1.1.md) describe the current
Linux x86-64, Linux arm64 and macOS arm64 distribution; the
[1.1.0 notes](docs/release-notes-1.1.0.md) describe the previous one, and the
[1.0.1 notes](docs/release-notes-1.0.1.md) and
[1.0.0 notes](docs/release-notes-1.0.0.md) the earlier ones.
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

## Performance

Oximut with default flags against StrykerJS 10.1.1 (`perTest`), Vitest 5.1.2, on hosted GitHub
runners, 2026-12-08, `main` at `16156bc`. Stryker runs in the matched scope: limited to the operators
that match Oximut's families, which excludes its `CallExpression` mutants. The tools still generate
slightly different mutant sets (counts within 3%). Ratios are Oximut / Stryker (below 1 is better). Targets: wall
<= 0.50, CPU <= 0.80, memory (peak summed RSS) <= 0.80. **Bold** misses its target, `?` has a 95% interval straddling it.
`2w`/`4w` are matched worker counts. Intervals, mutant counts, CPU models, run links and caveats are in the
[evidence page](benchmarks/results/2026-12-08-three-platforms/README.md).

### Highlights

- **Half of Stryker's wall time or less on 6 of 7 projects** (each tool runs its own, slightly different
  mutant set; see above): on Linux, hookable, ufo, pathe, tslog and both
  es-toolkit scopes run in 0.21x–0.46x of Stryker's wall time at 2 and 4 workers (es-toolkit, 4,300 mutants:
  0.27x–0.32x). On macOS the same projects run in 0.27x–0.35x, except tslog at 0.49x, whose interval reaches
  0.51x. colord-scale, with identical outcomes for all 206 mutants, runs in 0.29x (2 workers) and 0.24x (4 workers).
- **Much less CPU work:** 0.18x–0.58x of Stryker's CPU time in all 35 measured cells (Stryker uses 1.7x–5.5x
  more CPU), meeting the 0.80x target everywhere.
- **Less memory:** peak summed RSS meets the 0.80x target in 30 of 35 cells: 6 of 7 on macOS (0.43x–0.72x)
  and 24 of 28 on Linux, down to 0.14x (es-toolkit-no-globalthis, 4 workers). Only std-env misses.
- **Not there yet:** std-env misses summed RSS everywhere (0.84x–1.07x) and wall on Linux x64 at 2 and 4
  workers (0.57x–0.64x); its Linux arm64 and macOS 2-worker wall intervals straddle 0.50x, as does tslog's
  on macOS. It has one test file, most of its mutants run at module load and need the whole suite, and
  Stryker runs no test for 20 of its 100 mutants. ufo at 2 workers now meets summed RSS on Linux x64 (0.74x)
  and Linux arm64 (0.77x).

Since the [2026-12-06 campaign](benchmarks/results/2026-12-06-three-platforms/README.md), summed RSS cells
meeting the target went from 11/14 to 12/14 on each Linux platform and from 2/7 to 6/7 on macOS; CPU is met in
every cell as before, and the wall cell counts are unchanged. Three std-env wall verdicts moved within them: on Linux x64 at 2
workers from inconclusive to a miss (0.569 [0.560, 0.615]), and on Linux arm64 at 2 and 4 workers from misses
to inconclusive. colord-scale stayed inside every target: 0.285/0.244 wall, 0.256/0.211 CPU and
0.700/0.548 RSS at 2 and 4 workers (2026-12-06: 0.277/0.246, 0.251/0.214, 0.709/0.612).

All numbers are Oximut divided by Stryker, so lower is better everywhere. Each dot is the median of paired rounds; the line is its 95% interval; the shaded area meets the target.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="benchmarks/results/2026-12-08-three-platforms/charts/wall-dark.svg">
  <img alt="Wall time, Oximut / Stryker, at 2 workers on Linux x64, Linux arm64 and macOS arm64" src="benchmarks/results/2026-12-08-three-platforms/charts/wall-light.svg" width="760">
</picture>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="benchmarks/results/2026-12-08-three-platforms/charts/cpu-dark.svg">
  <img alt="CPU time, Oximut / Stryker, at 2 workers on three platforms" src="benchmarks/results/2026-12-08-three-platforms/charts/cpu-light.svg" width="760">
</picture>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="benchmarks/results/2026-12-08-three-platforms/charts/rss-dark.svg">
  <img alt="Peak memory (summed RSS), Oximut / Stryker, at 2 workers on three platforms" src="benchmarks/results/2026-12-08-three-platforms/charts/rss-light.svg" width="760">
</picture>

Pss (Linux only) splits each shared page among the processes that map it. It is shown for reference;
the memory target is judged on summed RSS, which counts a page once per process that maps it.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="benchmarks/results/2026-12-08-three-platforms/charts/pss-dark.svg">
  <img alt="Peak memory (Pss), Oximut / Stryker, at 2 workers on Linux x64 and arm64" src="benchmarks/results/2026-12-08-three-platforms/charts/pss-light.svg" width="760">
</picture>

The charts are generated from the committed summaries by
[`charts.py`](benchmarks/results/2026-12-08-three-platforms/charts.py); the tables below have every cell,
including 4 workers.

### Linux x64 (`ubuntu-24.04`, 4 vCPUs)

| Project | Wall 2w | Wall 4w | CPU 2w | CPU 4w | Pss 2w | Pss 4w | RSS 2w | RSS 4w |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| es-toolkit | 0.267 | 0.321 | 0.247 | 0.291 | 0.125 | 0.114 | 0.151 | 0.148 |
| es-toolkit-no-globalthis | 0.248 | 0.299 | 0.206 | 0.274 | 0.149 | 0.101 | 0.174 | 0.138 |
| hookable | 0.248 | 0.211 | 0.225 | 0.182 | 0.471 | 0.414 | 0.625 | 0.534 |
| pathe | 0.315 | 0.293 | 0.270 | 0.286 | 0.474 | 0.397 | 0.598 | 0.493 |
| std-env | **0.569** | **0.643** | 0.527 | 0.578 | 0.632 | 0.698 | **0.877** | **1.068** |
| tslog | 0.401 | 0.391 | 0.358 | 0.355 | 0.582 | 0.541 | 0.645 | 0.592 |
| ufo | 0.308 | 0.296 | 0.287 | 0.285 | 0.616 | 0.464 | 0.738 | 0.574 |

- Wall <= 0.50x: met in 12 of 14 cells; missed: std-env 2w, std-env 4w.
- CPU <= 0.80x: met in 14 of 14 cells.
- Memory (summed RSS) <= 0.80x: met in 12 of 14 cells; missed: std-env 2w, std-env 4w.

### Linux arm64 (`ubuntu-24.04-arm`, 4 vCPUs)

| Project | Wall 2w | Wall 4w | CPU 2w | CPU 4w | Pss 2w | Pss 4w | RSS 2w | RSS 4w |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| es-toolkit | 0.270 | 0.313 | 0.218 | 0.270 | 0.170 | 0.144 | 0.193 | 0.175 |
| es-toolkit-no-globalthis | 0.263 | 0.270 | 0.212 | 0.224 | 0.162 | 0.155 | 0.185 | 0.187 |
| hookable | 0.260 | 0.259 | 0.235 | 0.221 | 0.532 | 0.427 | 0.658 | 0.547 |
| pathe | 0.388 | 0.334 | 0.347 | 0.325 | 0.484 | 0.394 | 0.588 | 0.485 |
| std-env | 0.528 ? | 0.543 ? | 0.462 | 0.533 | 0.626 | 0.695 | **0.867** | **1.060** |
| tslog | 0.462 | 0.454 | 0.410 | 0.417 | 0.562 | 0.557 | 0.621 | 0.599 |
| ufo | 0.334 | 0.296 | 0.306 | 0.276 | 0.626 | 0.475 | 0.773 | 0.580 |

- Wall <= 0.50x: met in 12 of 14 cells; inconclusive: std-env 2w, std-env 4w.
- CPU <= 0.80x: met in 14 of 14 cells.
- Memory (summed RSS) <= 0.80x: met in 12 of 14 cells; missed: std-env 2w, std-env 4w.

### macOS arm64 (`macos-15`, 3 CPUs)

| Project | Wall 2w | CPU 2w | RSS 2w |
| --- | --- | --- | --- |
| es-toolkit | 0.290 | 0.248 | 0.465 |
| es-toolkit-no-globalthis | 0.275 | 0.238 | 0.430 |
| hookable | 0.266 | 0.226 | 0.600 |
| pathe | 0.346 | 0.313 | 0.538 |
| std-env | 0.507 ? | 0.438 | **0.839** |
| tslog | 0.490 ? | 0.407 | 0.642 |
| ufo | 0.308 | 0.264 | 0.716 |

- Wall <= 0.50x: met in 5 of 7 cells; inconclusive: std-env 2w, tslog 2w.
- CPU <= 0.80x: met in 7 of 7 cells.
- Memory (summed RSS) <= 0.80x: met in 6 of 7 cells; missed: std-env 2w.

### Linux x64, `colord-scale` (206 identical mutants)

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
