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

Oximut with default flags against StrykerJS 10.1.1 (`perTest`), Vitest 5.1.2, on hosted GitHub
runners, 2026-12-06, `main` at `8eb2958`. Stryker runs in the matched scope: limited to the operators
that match Oximut's families, which excludes its `CallExpression` mutants. The tools still generate
slightly different mutant sets (counts within 3%). Ratios are Oximut / Stryker (below 1 is better). Targets: wall
<= 0.50, CPU <= 0.80, memory (peak summed RSS) <= 0.80. **Bold** misses its target, `?` has a 95% interval straddling it.
`2w`/`4w` are matched worker counts. Intervals, mutant counts, CPU models, run links and caveats are in the
[evidence page](benchmarks/results/2026-12-06-three-platforms/README.md).

### Highlights

- **Half of Stryker's wall time or less on 6 of 7 projects** (each tool runs its own, slightly different
  mutant set; see above): on Linux, hookable, ufo, pathe, tslog and both
  es-toolkit scopes run in 0.22x–0.46x of Stryker's wall time at 2 and 4 workers (es-toolkit, 4,300 mutants:
  0.26x–0.31x). On macOS the same projects run in 0.30x–0.36x, except tslog at 0.44x, whose interval reaches
  0.51x. colord-scale, with identical outcomes for all 206 mutants, runs in 0.28x (2 workers) and 0.25x (4 workers).
- **Much less CPU work:** 0.19x–0.57x of Stryker's CPU time in all 35 measured cells (Stryker uses 1.8x–5.4x
  more CPU), meeting the 0.80x target everywhere.
- **Less memory on Linux:** peak summed RSS meets the 0.80x target in 22 of 28 Linux cells, down to 0.16x
  (es-toolkit, 4 workers).
- **Not there yet:** std-env misses summed RSS everywhere (0.92x–1.15x) and wall on Linux arm64 and Linux x64
  at 4 workers (0.56x–0.58x); its Linux x64 and macOS 2-worker wall intervals straddle 0.50x. It has one test
  file, most of its mutants run at module load and need the whole suite, and Stryker runs no test for 20 of its
  100 mutants. On macOS, summed RSS misses on ufo (0.88x) and es-toolkit-no-globalthis (0.88x), and tslog and
  es-toolkit straddle 0.80x. ufo at 2 workers misses it on Linux arm64 (0.83x) and straddles it on Linux x64 (0.81x).

Since the [2026-12-03 campaign](benchmarks/results/2026-12-03-three-platforms/README.md), cells meeting the wall
target went from 4/14 to 12/14 on each Linux platform and from 0/5 to 5/7 on macOS; summed RSS from 8/14 and 7/14
to 11/14 on Linux and from 0/5 to 2/7 on macOS.

All numbers are Oximut divided by Stryker, so lower is better everywhere. Each dot is the median of paired rounds; the line is its 95% interval; the shaded area meets the target.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="benchmarks/results/2026-12-06-three-platforms/charts/wall-dark.svg">
  <img alt="Wall time, Oximut / Stryker, at 2 workers on Linux x64, Linux arm64 and macOS arm64" src="benchmarks/results/2026-12-06-three-platforms/charts/wall-light.svg" width="760">
</picture>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="benchmarks/results/2026-12-06-three-platforms/charts/cpu-dark.svg">
  <img alt="CPU time, Oximut / Stryker, at 2 workers on three platforms" src="benchmarks/results/2026-12-06-three-platforms/charts/cpu-light.svg" width="760">
</picture>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="benchmarks/results/2026-12-06-three-platforms/charts/rss-dark.svg">
  <img alt="Peak memory (summed RSS), Oximut / Stryker, at 2 workers on three platforms" src="benchmarks/results/2026-12-06-three-platforms/charts/rss-light.svg" width="760">
</picture>

Pss (Linux only) splits each shared page among the processes that map it. It is shown for reference;
the memory target is judged on summed RSS, which counts a page once per process that maps it.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="benchmarks/results/2026-12-06-three-platforms/charts/pss-dark.svg">
  <img alt="Peak memory (Pss), Oximut / Stryker, at 2 workers on Linux x64 and arm64" src="benchmarks/results/2026-12-06-three-platforms/charts/pss-light.svg" width="760">
</picture>

The charts are generated from the committed summaries by
[`charts.py`](benchmarks/results/2026-12-06-three-platforms/charts.py); the tables below have every cell,
including 4 workers.

### Linux x64 (`ubuntu-24.04`, 4 vCPUs)

| Project | Wall 2w | Wall 4w | CPU 2w | CPU 4w | Pss 2w | Pss 4w | RSS 2w | RSS 4w |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| es-toolkit | 0.270 | 0.313 | 0.223 | 0.280 | 0.422 | 0.123 | 0.447 | 0.156 |
| es-toolkit-no-globalthis | 0.258 | 0.298 | 0.213 | 0.266 | 0.469 | 0.129 | 0.487 | 0.163 |
| hookable | 0.216 | 0.237 | 0.186 | 0.214 | 0.575 | 0.442 | 0.680 | 0.553 |
| pathe | 0.330 | 0.288 | 0.310 | 0.281 | 0.538 | 0.436 | 0.605 | 0.532 |
| std-env | 0.498 ? | **0.558** | 0.443 | 0.522 | 0.668 | 0.771 | **0.920** | **1.128** |
| tslog | 0.392 | 0.413 | 0.329 | 0.395 | 0.655 | 0.585 | 0.699 | 0.647 |
| ufo | 0.288 | 0.294 | 0.255 | 0.284 | 0.677 | 0.510 | 0.810 ? | 0.616 |

- Wall <= 0.50x: met in 12 of 14 cells; missed: std-env 4w; inconclusive: std-env 2w.
- CPU <= 0.80x: met in 14 of 14 cells.
- Memory (summed RSS) <= 0.80x: met in 11 of 14 cells; missed: std-env 2w, std-env 4w; inconclusive: ufo 2w.

### Linux arm64 (`ubuntu-24.04-arm`, 4 vCPUs)

| Project | Wall 2w | Wall 4w | CPU 2w | CPU 4w | Pss 2w | Pss 4w | RSS 2w | RSS 4w |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| es-toolkit | 0.286 | 0.293 | 0.250 | 0.237 | 0.457 | 0.168 | 0.471 | 0.201 |
| es-toolkit-no-globalthis | 0.278 | 0.286 | 0.241 | 0.249 | 0.454 | 0.136 | 0.469 | 0.169 |
| hookable | 0.261 | 0.253 | 0.234 | 0.216 | 0.560 | 0.463 | 0.686 | 0.572 |
| pathe | 0.378 | 0.341 | 0.338 | 0.333 | 0.547 | 0.439 | 0.633 | 0.539 |
| std-env | **0.567** | **0.577** | 0.548 | 0.571 | 0.689 | 0.792 | **0.921** | **1.146** |
| tslog | 0.445 | 0.456 | 0.392 | 0.403 | 0.657 | 0.627 | 0.714 | 0.655 |
| ufo | 0.318 | 0.291 | 0.289 | 0.271 | 0.688 | 0.488 | **0.825** | 0.623 |

- Wall <= 0.50x: met in 12 of 14 cells; missed: std-env 2w, std-env 4w.
- CPU <= 0.80x: met in 14 of 14 cells.
- Memory (summed RSS) <= 0.80x: met in 11 of 14 cells; missed: std-env 2w, std-env 4w, ufo 2w.

### macOS arm64 (`macos-15`, 3 CPUs)

| Project | Wall 2w | CPU 2w | RSS 2w |
| --- | --- | --- | --- |
| es-toolkit | 0.331 | 0.286 | 0.819 ? |
| es-toolkit-no-globalthis | 0.329 | 0.285 | **0.882** |
| hookable | 0.299 | 0.223 | 0.687 |
| pathe | 0.357 | 0.307 | 0.688 |
| std-env | 0.667 ? | 0.553 | **0.923** |
| tslog | 0.441 ? | 0.365 | 0.826 ? |
| ufo | 0.304 | 0.269 | **0.879** |

- Wall <= 0.50x: met in 5 of 7 cells; inconclusive: std-env 2w, tslog 2w.
- CPU <= 0.80x: met in 7 of 7 cells.
- Memory (summed RSS) <= 0.80x: met in 2 of 7 cells; missed: std-env 2w, ufo 2w, es-toolkit-no-globalthis 2w; inconclusive: tslog 2w, es-toolkit 2w.

### Linux x64, `colord-scale` (206 identical mutants)

| Workers | Wall | CPU | RSS |
| --- | --- | --- | --- |
| 2 | 0.277 | 0.251 | 0.709 |
| 4 | 0.246 | 0.214 | 0.612 |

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
