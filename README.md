<img alt="Workshop dog illustration for oximut" src="docs/workshop-mascot.webp" width="640">

# Oximut

**Would a test fail if `>` became `>=`?** Oximut makes small, temporary changes to
JavaScript or TypeScript and runs your Vitest tests against them. A surviving change
points to a missing assertion, an untested branch, or a change that doesn't affect behavior.

[Install](#install) · [First run](#first-run) · [Oximut or StrykerJS?](#choosing-a-tool) · [Benchmarks](#performance) · [Guides](#start-here)

## Install

Use a Node-based **Vitest** project with ES modules. The tested toolchain is
Node **26.15.1** (or **24.24.0** from Oximut 2.6.0), Vitest and `@vitest/coverage-v8` **5.1.2**, and Python 3 on
`PATH` (3.11+ for the npm install). Prebuilt packages target glibc Linux x64 and
arm64, and Apple silicon macOS. Intel Macs, Windows and musl Linux aren't supported.

```sh
npm install --save-dev @lotinha/oximut
npx oximut --help
```

Keep npm's optional dependencies enabled: one contains the platform runtime.
The package name is scoped but the command is `oximut`. See the
[installation guide](docs/install.md) for source builds and
[compatibility matrix](docs/compatibility.md) for runtime requirements.

## First run

From a trusted project with passing tests, substitute your Vitest config and
one source file. Start with one worker so tests don't compete for shared resources.

```sh
npx oximut --root . --config vitest.config.ts --source src/price.ts --workers 1 --report oximut.json
```

Read the terminal summary, then open `oximut.json` for the edits and locations.
You can repeat `--source`. To inspect the edits without running tests, use `--list`:
it prints them as JSON on stdout and writes no `--report` file.

| Result | Next step |
| --- | --- |
| Killed | A test caught the change. Check that the failure was meaningful. |
| Survived | Try a boundary assertion. For `price > 0`, test `price = 0`. |
| No coverage | Exercise the code before strengthening the assertion. |
| Timeout | Inspect the deadline or hang. This counts as detected, not killed. |

**Exit codes:** `0` means a complete run in which every mutant was killed or timed out,
`1` a complete run with survivors or uncovered mutants, and `2` a configuration,
baseline or execution error. `--list` and `--baseline-only` also exit `0`: they run
no mutants. There is no score threshold. [Outcomes and scoring](docs/m1.md#outcomes-and-exit-status).

> **Upgrading from 1.x?** By default, 2.x can validate the instrumented suite without
> first running the original. Add `--original-baseline` to compare both test counts
> and catch failures unique to the original. [Migration notes](docs/release-notes-2.0.0.md).

## Choosing a tool

| Your question | Start with |
| --- | --- |
| Which lines did tests run? | Your coverage report. Reaching a line doesn't prove an assertion caught a change. |
| Will my Vitest tests catch a wrong condition? | Oximut for the [supported mutations](docs/compatibility.md#mutation-operators) on a supported host. |
| Can I keep Jest? | [StrykerJS's Jest runner](https://stryker-mutator.io/docs/stryker-js/jest-runner/). Oximut doesn't run Jest. |

Oximut uses Rust and Oxc to instrument code and runs each mutant in a fresh test
process while reusing the Vitest controller. The trade-off is a deliberately
narrow [support boundary](#initial-scope), not drop-in parity with StrykerJS.

<details>
<summary>Meet the Workshop mascot 🐾</summary>

![Illustrated brindle Workshop dog, oximut mascot](docs/workshop-mascot.gif)

[View the still illustration](docs/workshop-mascot.webp).

[More project mascots at Rui’s Workshop](https://rui-dog-portfolio.joseruiacosta.chatgpt.site).

</details>

## Performance

**The cleanest direct comparison is a small one.** On Linux x64, both tools ran
the same 206 arithmetic mutants and returned the same outcomes. At two workers,
Oximut used **28.5% of StrykerJS's wall time** (95% interval: 27.8% to 29.3%).
This was [colord-scale on December 8](benchmarks/results/2026-12-08-three-platforms/README.md#colord-scale-linux-x64-only),
not the full colord project or the latest build.

### Highlights

The wider [December 13 campaign](benchmarks/results/2026-12-13-three-platforms/README.md)
measured the product code shipped in [2.1.0](docs/release-notes-2.1.0.md),
commit `4afecc9`, against StrykerJS 10.1.1 (`perTest`) on hosted GitHub runners.
Node 26.3.1, Vitest 5.1.2, no cache, one warmup and five paired rounds
(three for es-toolkit). Each cell is one scope, platform and worker count.

| Target, Oximut / StrykerJS | Entire 95% interval met target |
| --- | ---: |
| Wall time ≤ 0.50× | 34 of 35 |
| CPU time ≤ 0.80× | 35 of 35 |
| Peak summed RSS ≤ 0.80× | 35 of 35 |

The remaining wall-time result was **inconclusive**: std-env on macOS, 0.420×
[0.299, 0.515]. The two es-toolkit scopes overlap; some randomized tests vary
between rounds. Comparisons across dates and CPU models are not paired trials.

> **Matched operators, not identical work.** Stryker's `CallExpression` mutants
> were excluded. The tools ran their own sets, with counts differing by up to 3%.
> For example, on Linux x64 at two workers, es-toolkit took 200.2 s vs 963.1 s
> for 4,320 vs 4,287 mutants. Of 3,167 shared edits, 3,164 had matching verdicts.
> On std-env, Stryker classified 20 mutants as runtime errors without running tests.
> Don't read these times as proof of equivalent mutation coverage.

<details>
<summary>Timing, CPU and memory charts</summary>

Ratios below 1 favor Oximut. Each dot is the median paired ratio, the line
its 95% interval and the shaded region the target.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="benchmarks/results/2026-12-13-three-platforms/charts/wall-dark.svg">
  <img alt="Wall time, Oximut / Stryker, at 2 workers on Linux x64, Linux arm64 and macOS arm64" src="benchmarks/results/2026-12-13-three-platforms/charts/wall-light.svg" width="760">
</picture>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="benchmarks/results/2026-12-13-three-platforms/charts/cpu-dark.svg">
  <img alt="CPU time, Oximut / Stryker, at 2 workers on three platforms" src="benchmarks/results/2026-12-13-three-platforms/charts/cpu-light.svg" width="760">
</picture>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="benchmarks/results/2026-12-13-three-platforms/charts/rss-dark.svg">
  <img alt="Peak memory (summed RSS), Oximut / Stryker, at 2 workers on three platforms" src="benchmarks/results/2026-12-13-three-platforms/charts/rss-light.svg" width="760">
</picture>

Pss (Linux only) splits each shared page among the processes that map it. It is shown for reference;
the memory target is judged on summed RSS, which counts a page once per process that maps it.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="benchmarks/results/2026-12-13-three-platforms/charts/pss-dark.svg">
  <img alt="Peak memory (Pss), Oximut / Stryker, at 2 workers on Linux x64 and arm64" src="benchmarks/results/2026-12-13-three-platforms/charts/pss-light.svg" width="760">
</picture>

The charts are generated from the committed summaries by
[`charts.py`](benchmarks/results/2026-12-13-three-platforms/charts.py); the tables below have every cell,
including 4 workers.

</details>

The tables show ratios, not seconds. `2w` and `4w` are matched worker counts.
`?` marks an interval that crosses the target. Open the
[evidence page](benchmarks/results/2026-12-13-three-platforms/README.md)
for raw results, runner details and shared-edit counts.

### Linux x64 (`ubuntu-24.04`, 4 vCPUs)

| Project | Wall 2w | Wall 4w | CPU 2w | CPU 4w | Pss 2w | Pss 4w | RSS 2w | RSS 4w |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| es-toolkit | 0.206 | 0.250 | 0.163 | 0.210 | 0.162 | 0.109 | 0.187 | 0.142 |
| es-toolkit-no-globalthis | 0.191 | 0.210 | 0.151 | 0.168 | 0.144 | 0.102 | 0.155 | 0.116 |
| hookable | 0.233 | 0.224 | 0.213 | 0.208 | 0.489 | 0.421 | 0.644 | 0.539 |
| pathe | 0.301 | 0.282 | 0.257 | 0.277 | 0.474 | 0.441 | 0.551 | 0.515 |
| std-env | 0.355 | 0.322 | 0.305 | 0.304 | 0.453 | 0.342 | 0.546 | 0.433 |
| tslog | 0.380 | 0.379 | 0.340 | 0.336 | 0.596 | 0.561 | 0.667 | 0.601 |
| ufo | 0.243 | 0.222 | 0.209 | 0.202 | 0.590 | 0.412 | 0.729 | 0.523 |

- Wall <= 0.50x: met in 14 of 14 cells.
- CPU <= 0.80x: met in 14 of 14 cells.
- Memory (summed RSS) <= 0.80x: met in 14 of 14 cells.

### Linux arm64 (`ubuntu-24.04-arm`, 4 vCPUs)

| Project | Wall 2w | Wall 4w | CPU 2w | CPU 4w | Pss 2w | Pss 4w | RSS 2w | RSS 4w |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| es-toolkit | 0.218 | 0.248 | 0.168 | 0.203 | 0.170 | 0.143 | 0.193 | 0.174 |
| es-toolkit-no-globalthis | 0.200 | 0.208 | 0.169 | 0.162 | 0.128 | 0.136 | 0.139 | 0.146 |
| hookable | 0.253 | 0.239 | 0.225 | 0.209 | 0.525 | 0.417 | 0.652 | 0.536 |
| pathe | 0.370 | 0.373 | 0.332 | 0.369 | 0.479 | 0.421 | 0.566 | 0.518 |
| std-env | 0.388 | 0.365 | 0.349 | 0.352 | 0.450 | 0.361 | 0.531 | 0.444 |
| tslog | 0.425 | 0.433 | 0.374 | 0.387 | 0.591 | 0.582 | 0.645 | 0.620 |
| ufo | 0.284 | 0.269 | 0.248 | 0.249 | 0.601 | 0.409 | 0.728 | 0.540 |

- Wall <= 0.50x: met in 14 of 14 cells.
- CPU <= 0.80x: met in 14 of 14 cells.
- Memory (summed RSS) <= 0.80x: met in 14 of 14 cells.

### macOS arm64 (`macos-15`, 3 CPUs)

| Project | Wall 2w | CPU 2w | RSS 2w |
| --- | --- | --- | --- |
| es-toolkit | 0.230 | 0.186 | 0.482 |
| es-toolkit-no-globalthis | 0.221 | 0.183 | 0.431 |
| hookable | 0.244 | 0.208 | 0.600 |
| pathe | 0.341 | 0.295 | 0.538 |
| std-env | 0.420 ? | 0.380 | 0.483 |
| tslog | 0.452 | 0.383 | 0.693 |
| ufo | 0.269 | 0.223 | 0.716 |

- Wall <= 0.50x: met in 6 of 7 cells; inconclusive: std-env 2w.
- CPU <= 0.80x: met in 7 of 7 cells.
- Memory (summed RSS) <= 0.80x: met in 7 of 7 cells.

### Linux x64, `colord-scale` (206 identical mutants, 2026-12-08)

| Workers | Wall | CPU | RSS |
| --- | --- | --- | --- |
| 2 | 0.285 | 0.256 | 0.700 |
| 4 | 0.244 | 0.211 | 0.548 |

This earlier run used `16156bc` and StrykerJS 10.1.1: 20 selected production
files, 102 upstream tests available, five measured rounds after one warmup.
It was not rerun in the [December 10 campaign](benchmarks/results/2026-12-10-three-platforms/README.md)
or on December 13.

## How execution works

### Validation and fallback

Persistent execution shares transformed code and a controller, not test processes.
Use `--execution fresh` to disable reuse and compare with the CI correctness reference.
When validation of switched modules fails, Oximut skips every mutant, records the
failure, and reruns the original suite only for context. The first run may already
have changed external state such as files or databases.

### Selection and caching

- **Test selection:** By default, baseline hits select covering tests within each
  hit file. Oximut falls back to the full suite when attribution is uncertain.
  Use `--test-selection-granularity file` for every test in a hit file or
  `--no-test-selection` to disable selection.
- **Linux workers:** The zygote, precollected templates and rolling lanes activate
  when their [prerequisites](docs/zygote.md#defaults-and-opt-outs) hold. Opt out
  with `--no-zygote`, `--no-zygote-precollect` or `--no-rolling-lanes`.
- **Cache:** Opt-in caches keep instrumentation and outcomes separate and validate
  the baseline every run. Only declare outcome inputs when complete. The automatic
  policy can choose fresh execution when validation is more expensive. Use
  `--cache-policy always` to request full validation and reuse.
  [Cache trade-offs](docs/cache-performance.md).
- **Resources:** The scheduler budgets the whole owned process tree and reserves
  memory headroom. Exhaustion is not a mutation kill.

### Mutation families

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

## Releases

Read the [2.6.0 notes](docs/release-notes-2.6.0.md) and
[2.0.0 baseline changes](docs/release-notes-2.0.0.md). Earlier releases:
[2.5.0](docs/release-notes-2.5.0.md), [2.4.1](docs/release-notes-2.4.1.md), [2.4.0](docs/release-notes-2.4.0.md), [2.3.1](docs/release-notes-2.3.1.md), [2.3.0](docs/release-notes-2.3.0.md), [2.2.0](docs/release-notes-2.2.0.md), [2.1.0](docs/release-notes-2.1.0.md), [1.2.0](docs/release-notes-1.2.0.md), [1.1.1](docs/release-notes-1.1.1.md),
[1.1.0](docs/release-notes-1.1.0.md), [1.0.1](docs/release-notes-1.0.1.md) and
[1.0.0](docs/release-notes-1.0.0.md). [Downloads](https://github.com/RuiCostafrg/oximut/releases).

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

Use Linux, Node **24.24.0** or **26.15.1**, npm **11.21.3**, Python **3.13**, and Rust **1.96.0**.
Oxc is pinned to **0.152.0**, compatible with the pinned Rust toolchain. The
JavaScript lockfile pins Vitest/coverage-v8 **5.1.2** and Stryker **10.3.0**.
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

Licensed under [MIT](LICENSE). Oximut remains a working name. See the
[M6 decision](docs/m6.md) for the historical feasibility assessment.
