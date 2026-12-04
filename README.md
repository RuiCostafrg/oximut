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

## Performance

Oximut with default flags against StrykerJS 10.1.1 (`perTest`), Vitest 5.1.1, on hosted GitHub
runners, 2026-12-03, `main` at `96afdef`. Stryker runs in the matched scope: limited to the operators
that match Oximut's families, which excludes its `CallExpression` mutants. The tools still generate
slightly different mutant sets (counts within 3%). Ratios are Oximut / Stryker (below 1 is better). Targets: wall
<= 0.50, CPU <= 0.80, memory (peak summed RSS) <= 0.80. **Bold** misses its target, `?` has a 95% interval straddling it.
`2w`/`4w` are matched worker counts. Intervals, mutant counts, CPU models, run links and caveats are in the
[evidence page](benchmarks/results/2026-12-03-three-platforms/README.md).

### Highlights

- **Much less CPU work on every platform:** Oximut needs 0.21x–0.62x of Stryker's CPU time for the same
  mutation run (Stryker uses 1.6x–4.8x more CPU). All 33 measured cells meet the 0.80x target, on Linux x64,
  Linux arm64 and macOS arm64.
- **Up to 4x faster (wall-clock time) on small and mid-size suites:** Oximut finishes in 0.25x (hookable)
  and 0.33x (ufo) of Stryker's time on Linux, and colord-scale in 0.33x with identical outcomes for all 206 mutants.
- **Less memory on larger suites:** peak summed RSS meets the 0.80x target in 15 of 28 Linux cells, down to
  0.25x (es-toolkit-no-globalthis, Linux arm64, 4 workers), and in every es-toolkit cell.
- **Not there yet:** wall time misses 2x on larger suites (es-toolkit 0.50x–0.59x, pathe, std-env) and on
  macOS (0.42x–0.75x). Summed RSS misses 0.80x on most small suites (worst 1.04x on ufo at 2 workers and
  1.13x on std-env at 4) and on every measured macOS cell.

All numbers are Oximut divided by Stryker, so lower is better everywhere. Each dot is the median of paired rounds; the line is its 95% interval; the shaded area meets the target.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="benchmarks/results/2026-12-03-three-platforms/charts/wall-dark.svg">
  <img alt="Wall time, Oximut / Stryker, at 2 workers on Linux x64, Linux arm64 and macOS arm64" src="benchmarks/results/2026-12-03-three-platforms/charts/wall-light.svg" width="760">
</picture>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="benchmarks/results/2026-12-03-three-platforms/charts/cpu-dark.svg">
  <img alt="CPU time, Oximut / Stryker, at 2 workers on three platforms" src="benchmarks/results/2026-12-03-three-platforms/charts/cpu-light.svg" width="760">
</picture>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="benchmarks/results/2026-12-03-three-platforms/charts/rss-dark.svg">
  <img alt="Peak memory (summed RSS), Oximut / Stryker, at 2 workers on three platforms" src="benchmarks/results/2026-12-03-three-platforms/charts/rss-light.svg" width="760">
</picture>

Pss (Linux only) splits each shared page among the processes that map it. It is shown for reference;
the memory target is judged on summed RSS, which counts a page once per process that maps it.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="benchmarks/results/2026-12-03-three-platforms/charts/pss-dark.svg">
  <img alt="Peak memory (Pss), Oximut / Stryker, at 2 workers on Linux x64 and arm64" src="benchmarks/results/2026-12-03-three-platforms/charts/pss-light.svg" width="760">
</picture>

The charts are generated from the committed summaries by
[`charts.py`](benchmarks/results/2026-12-03-three-platforms/charts.py); the tables below have every cell,
including 4 workers.

### Linux x64 (`ubuntu-24.04`, 4 vCPUs)

| Project | Wall 2w | Wall 4w | CPU 2w | CPU 4w | Pss 2w | Pss 4w | RSS 2w | RSS 4w |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| es-toolkit | 0.500 ? | **0.578** | 0.394 | 0.495 | 0.444 | 0.280 | 0.468 | 0.316 |
| es-toolkit-no-globalthis | 0.496 ? | **0.551** | 0.404 | 0.448 | 0.413 | 0.250 | 0.438 | 0.284 |
| hookable | 0.256 | 0.252 | 0.219 | 0.207 | 0.698 | 0.501 | **0.964** | 0.687 |
| pathe | **0.525** | 0.501 ? | 0.458 | 0.498 | 0.641 | 0.450 | 0.780 | 0.568 |
| std-env | 0.515 ? | 0.521 ? | 0.456 | 0.506 | 0.690 | 0.786 ? | **0.931** | **1.122** |
| tslog | 0.487 ? | **0.544** | 0.431 | 0.474 | 0.718 | 0.704 | **0.916** | **0.830** |
| ufo | 0.328 | 0.326 | 0.292 | 0.304 | 0.759 | 0.556 | **1.041** | 0.760 |

- Wall <= 0.50x: met in 4 of 14 cells; missed: pathe 2w, tslog 4w, es-toolkit 4w, es-toolkit-no-globalthis 4w; inconclusive: pathe 4w, std-env 2w, std-env 4w, tslog 2w, es-toolkit 2w, es-toolkit-no-globalthis 2w.
- CPU <= 0.80x: met in 14 of 14 cells.
- Memory (Pss) <= 0.80x: met in 13 of 14 cells; inconclusive: std-env 4w.
- Memory (summed RSS) <= 0.80x: met in 8 of 14 cells; missed: hookable 2w, std-env 2w, std-env 4w, tslog 2w, tslog 4w, ufo 2w.

### Linux arm64 (`ubuntu-24.04-arm`, 4 vCPUs)

| Project | Wall 2w | Wall 4w | CPU 2w | CPU 4w | Pss 2w | Pss 4w | RSS 2w | RSS 4w |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| es-toolkit | **0.528** | **0.590** | 0.434 | 0.491 | 0.511 | 0.230 | 0.536 | 0.261 |
| es-toolkit-no-globalthis | **0.510** | **0.577** | 0.423 | 0.480 | 0.406 | 0.212 | 0.431 | 0.252 |
| hookable | 0.278 | 0.292 | 0.251 | 0.252 | 0.666 | 0.509 | **0.943** | 0.697 |
| pathe | **0.623** | **0.561** | 0.562 | 0.559 | 0.666 | 0.447 | **0.815** | 0.562 |
| std-env | **0.628** | **0.670** | 0.569 | 0.617 | 0.710 | 0.801 ? | **0.946** | **1.131** |
| tslog | 0.506 ? | **0.533** | 0.444 | 0.465 | 0.755 | 0.731 | **0.960** | 0.848 ? |
| ufo | 0.366 | 0.341 | 0.335 | 0.314 | 0.813 ? | 0.562 | **1.041** | 0.753 |

- Wall <= 0.50x: met in 4 of 14 cells; missed: pathe 2w, pathe 4w, std-env 2w, std-env 4w, tslog 4w, es-toolkit 2w, es-toolkit 4w, es-toolkit-no-globalthis 2w, es-toolkit-no-globalthis 4w; inconclusive: tslog 2w.
- CPU <= 0.80x: met in 14 of 14 cells.
- Memory (Pss) <= 0.80x: met in 12 of 14 cells; inconclusive: std-env 4w, ufo 2w.
- Memory (summed RSS) <= 0.80x: met in 7 of 14 cells; missed: hookable 2w, pathe 2w, std-env 2w, std-env 4w, tslog 2w, ufo 2w; inconclusive: tslog 4w.

### macOS arm64 (`macos-15`, 3 CPUs)

| Project | Wall 2w | CPU 2w | RSS 2w |
| --- | --- | --- | --- |
| hookable | 0.423 ? | 0.314 | **0.953** |
| pathe | **0.747** | 0.580 | **0.845** |
| std-env | **0.691** | 0.577 | **0.943** |
| tslog | **0.634** | 0.506 | **1.237** |
| ufo | **0.541** | 0.372 | **1.148** |

- Wall <= 0.50x: met in 0 of 5 cells; missed: pathe 2w, std-env 2w, tslog 2w, ufo 2w; inconclusive: hookable 2w.
- CPU <= 0.80x: met in 5 of 5 cells.
- Memory (summed RSS) <= 0.80x: met in 0 of 5 cells; missed: hookable 2w, pathe 2w, std-env 2w, tslog 2w, ufo 2w.
- macOS has no Pss: its memory figure is summed RSS and is not comparable with Linux Pss.
- Not measured: es-toolkit 2w and es-toolkit-no-globalthis 2w. Oximut hit the 30-minute tool limit in both
  (in one it had finished all mutants but did not exit); this is under investigation.

### Linux x64, `colord-scale` (206 identical mutants)

| Workers | Wall | CPU | RSS |
| --- | --- | --- | --- |
| 2 | 0.325 | 0.290 | 0.812 ? |
| 4 | 0.326 | 0.283 | 0.639 |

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
