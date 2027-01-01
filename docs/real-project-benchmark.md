# Real production workload: colord

This benchmark vendors MIT-licensed colord commit
[`1404cfe80cf8fe6df1a876ea3b12aa8eccc7feff`](https://github.com/omgovich/colord/tree/1404cfe80cf8fe6df1a876ea3b12aa8eccc7feff)
(package version 2.10.0). All 41 production TypeScript files and four upstream
test suites plus fixtures are unmodified. The license, original package metadata,
file hashes and adaptation details are in
[the corpus provenance](../benchmarks/real-project/colord/PROVENANCE.md).
That document also records known upstream mixed-case angle-unit behavior. The
benchmark preserves upstream implementation and test limitations; matching tool
outcomes do not certify the third-party library's correctness.

The workload declares five mutation source files: `extend.ts` and
`manipulate/{invert,lighten,mix,saturate}.ts`. All 102 upstream tests remain
available, including the scientific reference tests unrelated to those source
files. This default workload (`colord`) has only 10 mutants, so it mostly measures each
tool's fixed start-up cost. A second manifest, `colord-scale` (see
[Scale workload](#scale-workload)), runs 206 mutants on the same corpus to expose
per-mutant cost. This is a bounded real-project experiment, not a claim about the
complete colord mutation scope or general JavaScript performance. The plugin tests exercise
registration state and the real import graph. Upstream has no async tests.

## Scale workload

`--workload NAME` (on `real_project.py` and `compare_candidates.py`, and the
`workload` input of the benchmark workflow) selects the mutation scope. The default,
`colord`, is exactly the five-file workload described above. `colord-scale` uses the
same vendored corpus, tests and expected-test lists (it extends `workload.json` and
overrides only the scope), so only the mutated files and families change:

| | `colord` | `colord-scale` |
|---|---|---|
| Mutated files | 5 | 20 |
| Families | arithmetic, boolean-literal | arithmetic |
| Mutants (identical in both tools) | 10 | 206 |
| Tests | 102 | 102 |

Each manifest also names its **sentinel**: an exact production edit the upstream
tests assert, which both tools must kill. Both manifests keep the `invert`
`255 - rgba.r` to `255 + rgba.r` edit.

The two tools must produce identical mutant sets, keyed on the SHA of the exact
edited file, and the equality gate is not relaxed for the larger workload. That
constrains the choice of files:

- Stryker's `BooleanLiteral` also rewrites `!x` to `x`, which Oximut does not
  generate. Most colord files guard with `!isPresent(..)` or `!match`, so any of them
  breaks equality while that family is compared. `colord-scale` therefore declares the
  arithmetic family alone for both tools (`--mutators arithmetic` for Oximut,
  `BooleanLiteral` added to Stryker's excluded operators). The family declaration is
  part of the equality gate, so a run that disagreed would still be rejected.
- Stryker reprints a mutated binary expression, dropping redundant parentheses and line
  breaks, while Oximut edits only the operator token. Files containing such
  expressions yield textually different edits and are left out: `getPerceivedDifference.ts`
  (13 of 90), `hsl.ts`, `hsv.ts`, `hwb.ts`, `lch.ts` and `hex.ts`.
- Stryker's `ArithmeticOperator` also mutates `%` (`helpers.ts`), and Oximut also mutates
  string concatenation (`plugins/minify.ts`); both files are left out.
- `random.ts` (`Math.random`) and `constants.ts` (module-level edits) are left out as
  not stable cross-tool comparisons.

Both manifests pin their families for both tools (`families` is passed to Oximut as
`--mutators` and every Stryker operator outside it is excluded). That keeps these
workloads, their mutant sets and their numbers unchanged now that Oximut's
equality, logical, unary, update, assignment and structural families are on by default:
a workload only gains one by declaring it, and `real_project.py` maps each family to
its Stryker operator (`STRYKER_FAMILIES`).

The manifest's `scopeNotes` repeats this. The sets were compared offline by hashing each
edited file from `oximut --list --mutators arithmetic` and from Stryker 10.1.1's
instrumenter; only a native run confirms outcomes. A workload name outside the
declared set is rejected before anything runs. The chosen manifest and the one it
extends are hashed into the run metadata, and the manifest digest is recorded in every
row, so a campaign can never be mixed with rows from another workload.

The workflow gives each tool command 600 seconds on `colord` and 1200 seconds on
`colord-scale`.

## Reproduce

Install from the root lockfile before timing. Required versions are Node 26.15.1,
Vitest 5.1.2, and Stryker core/vitest-runner 10.3.0. The runner checks them.
Use a release Oximut binary and the adapter from the same candidate checkout.
`--adapter` explicitly overrides the runner entrypoint; its parent package is
hashed recursively. Without an override, provide `--adapter-source-dir` for the
binary's matching default adapter package. The binary then keeps its own compiled
default; the caller asserts that the supplied source directory matches it.
For before/after comparisons, pass each candidate's matching directory, never a
shared adapter accidentally taken from the benchmark checkout. Every raw row
records the binary hash, full adapter package file hashes and chosen override.
Sources and binary must remain unchanged during each timed command. These hashes
are provenance of observed files, not proof of how an arbitrary binary was built.

```sh
NODE_BIN=/absolute/path/to/node-v26.15.1/bin
export PATH="$NODE_BIN:$PATH"
npm ci
# Build separately, outside measurement; serialize builds and benchmarks.
cargo build --release -p oximut-cli
python3 benchmarks/real_project.py \
  --binary target/release/oximut \
  --adapter packages/vitest-adapter/m2-runner.mjs \
  --warmups 1 --repetitions 5 \
  --output benchmarks/results/colord-matched
```

The strict command passes `--mutators arithmetic,boolean-literal` to Oximut.
It requires a binary with that additive CLI filter; candidate 10ef255 does not
provide it. This benchmark branch does not modify the product CLI. To diagnose
that candidate without pretending the family scopes match:

```sh
python3 benchmarks/real_project.py \
  --binary /path/to/current/oximut \
  --adapter-source-dir /matching/checkout/packages/vitest-adapter \
  --diagnostic-unrestricted --warmups 0 --repetitions 1 \
  --output benchmarks/results/colord-diagnostic
```

This diagnostic intentionally uses unrestricted Oximut against explicitly
configured Stryker arithmetic/boolean-literal families and rejects comparative
ratios. A qualification-only ordinary test command is available with
`--tools vitest --warmups 0 --repetitions 1`; its per-run test gate can pass while
the overall cross-tool gate remains false because there is no comparison.

Persistent execution defaults to fresh forks per test file. `--isolation fresh-thread` opts into fresh Vitest worker threads; see [m2.md](m2.md) for semantics. The harness still passes `--execution persistent --test-selection` explicitly, because the pinned before candidate predates those defaults; the after candidate also gets the automatic zygote, precollect and rolling lanes (for at least two workers) with no extra arguments. The benchmark measures that unless its dispatch input passes extra arguments such as the opt-outs `--no-zygote`, `--no-zygote-precollect`, `--no-rolling-lanes` or `--no-test-selection` (which replaces the pinned `--test-selection`).

Each run uses a new private copy, `--concurrency` workers (one by default;
Stryker gets the same value, and it must not exceed the usable CPUs; the harness
always passes `--workers` to Oximut explicitly, because the default is `auto`
and a comparison needs matched concurrency), file isolation and disabled
outcome caches. The two tools do not run the same pool. Oximut runs one fresh Vitest fork
per mutant. Stryker's configuration sets no pool, so its Vitest runner uses its default,
`vitest.pool: threads`, and forces `maxWorkers: 1` per Stryker worker process, overriding the
`pool: 'forks'` in the corpus's `vitest.config.ts` (read from the 10.1.1 runner source). Stryker's
defaults are benchmarked as they are; its configuration is not changed to match. Stryker `vitest.related: false` keeps all upstream tests in its
baseline. Both tools can conservatively select covered tests for mutants.
No test assertion, parser complexity budget, isolation setting or cache validation
is relaxed. This clean-run harness makes no cache invalidation claim; M6's
incremental/cache validation remains unchanged.

The runner serializes tools and alternates order across rounds. `run.py` supplies
process-tree `wait4` CPU accounting and sampled aggregate live `smaps_rollup` RSS.
These are raw process measurements, including startup and tool overhead; memory
is sampled rather than a continuously observed peak. No Tokio/dial9 profiling is
used to measure external Stryker processes.

All rows, report JSON, bounded logs (up to 16MiB, with truncation evidence), input
hashes/configurations, metadata and failures survive. Full private projects remain
on disk for artifact upload, and are excluded from git to avoid repeating the
vendored source. Corpus hashes identify the checked-in source content. The output
directory must not already exist. `measurements.jsonl` retains every raw wall/CPU/
RSS sample result, including unsuccessful runs. Summaries label medians as raw;
failed runs are never turned into successful measurements.

## Exact gates

Ordinary tests must pass and each tool must discover its full pinned list of 102
test identities, including multiplicities. The manifest pins both exact Vitest
name representations (JSON reporter and programmatic coverage); no fuzzy name
matching is used. Source/test/license hashes must agree with provenance.
Oximut report schema, complete baseline/coverage, complete classifications and
Stryker per-mutant test execution are checked through the existing M6 validators.
A known upstream `invert` arithmetic edit must be killed by actual tests.

Stryker's explicitly configured ignored operators remain in its raw report and
are published as scope exclusions with identities and reasons. Active mutants
are never postfiltered to manufacture an overlap benchmark. Edited-source
identity includes the file and exact complete edited content, so whitespace and
parenthesis differences remain mismatches. Invalid, resource and
infrastructure outcomes invalidate qualification. A timeout is a detection in both
tools (StrykerJS semantics) and does not make the run incomplete, but the tools
and the modes must still agree on it per mutant: a timeout against a kill is a
reported mismatch.

A ratio is emitted only when ordinary tests and both mutation runs qualify, the
family declarations and available test scope agree, and the complete exact edited
source sets and classifications agree. Shared subsets only provide diagnostics.
Warmups produce evidence but never ratios. Unit tests exercise corpus tampering,
missing/duplicate tests, incomplete attribution, scope/outcome/family mismatches
and rejection of failed runs.

## Qualification evidence, 2026-10-27

The checked-in `2026-10-27-colord-*` result directories retain initial setup
failures and retries. The first preparation failed because Vitest's generated
local cache was copied; private project preparation now excludes generated
caches. The first diagnostic used the wrong explicit adapter and Stryker's default
related-test baseline omitted two tests. Both were corrected without changing
upstream sources or tests.

The diagnostic retry ran ordinary Vitest (102 passed), Oximut (102 baseline tests;
11 mutants: 10 killed arithmetic, 1 survived comparison-boundary), and Stryker
(102 baseline tests; 10 killed arithmetic, 26 explicitly ignored other operators).
Its original Oximut test-name gate rejected different suite separator formatting.
`revalidation.json` preserves a separate read-only validation after pinning both
exact name representations; the original rows/reports/summary remain untouched.
All three runs then qualify individually, with 10 exact shared mutants and no
classification mismatches. The extra boundary mutant still fails full scope.
No comparative ratio is valid.

Raw retry measurements were Oximut 58.189s wall, 63.572s CPU, 437374976 bytes peak
sampled aggregate RSS; Stryker 21.600s wall, 13.805s CPU, 516128768 bytes RSS.
These are a single diagnostic run on the local host, with different active
workloads, not a speed or memory comparison. A matched filter run and hosted
warmup plus five repetitions remain necessary. Future improvement work should
start from those matched measurements and profile the process showing cost;
this branch changes the experiment, not the execution engine. The parent is
preparing an additive family-filter binary and will run matched qualification
after its coordinated build/test completes. No timed commands were started after
the parent requested a build hold.

## Before/after campaign orchestration

`benchmarks/compare_candidates.py` runs one warmup pair and five measured pairs
by default. Build both binaries **before** invoking it. The baseline is pinned to
`1a16520b7cf5e81aa3553af3deed3a0b8e69cd44` (main after #62, shared lane transforms; `--before-commit`
overrides it). Revisions before the Vitest 5 upgrade can't be candidates: their adapter
rejects Vitest 5 during initialization, and revisions before the 5.1.2 pin reject 5.1.2.
The candidate includes the change under evaluation; pass its full commit SHA. Both use the same
family declaration (the default five-file scope has no Boolean literals), the same
41 available source files and all 102 upstream tests. `--workload` selects the mutation scope
and defaults to the original five-file one.

The wrapper alternates before/after order each round. Each variant subcampaign
serializes ordinary Vitest, Oximut and Stryker; tool order reverses on alternate
rounds. Warmups use `real_project.py --warmups 1 --repetitions 0`; measured
subcampaigns use `--warmups 0 --repetitions 1`. No installation, compilation,
parallel benchmarks or automatic retries occur in the wrapper. Keep the host free
of other work during the campaign. Each adapter entrypoint is explicitly chosen
from its matching source directory and its entire package hash inventory must
remain identical across every round of that variant. Binary hashes must also stay
fixed. The wrapper records source commit declarations, build flags, tool versions,
binary/adapter hashes, optional build metadata, attempted commands and exit codes.
Local commit/build declarations are supplied by the caller; they are not a
reconstruction of a binary's build provenance.

Every raw subcampaign, failed attempt and partial report is retained. Subcampaign
ratio publication is deferred. No campaign ratio is published unless every
warmup and measured run qualifies individually, each variant is stable across
rounds, and both variants and Stryker have the same complete exact mutation
identities, outcomes and declared test inventory. An invalid run is not discarded
or replaced by a later success. If retrying manually, use a new output directory
and keep the old directory as evidence.

The summary reports paired **Oximut/Stryker** wall, CPU and sampled aggregate RSS
ratios for each variant, plus paired **after/before Oximut** ratios. Pairing uses
the same outer round. Deterministic 10,000-draw bootstrap intervals reuse
`targets.paired_interval`; warmups never contribute ratios. At least one warmup
and five measured pairs are required. Candidate/Stryker targets are the project
goal: wall <= 0.50, CPU <= 0.80 and peak aggregate RSS <= 0.80. A target is met only when the
interval's upper bound meets the threshold, missed when its lower bound exceeds it, and otherwise
inconclusive. These statuses are reported evidence: no workflow passes `--require-targets`, so a
missed target never fails a job (earlier revisions gated wall <= 0.80 and RSS <= 0.50). Before/Stryker results provide
context; after/before measures the change without applying an extra threshold.
Invalid gates fail the command. Missed or inconclusive performance targets remain
published evidence and return success unless `--require-targets` is supplied.
Neither target is promised by the harness or the optimization.

The summary also retains each Oximut report's `resources.phaseWallMs` and
`resources.disabledValidationRuns` as phase evidence, with its round and raw report
path. In generic comparisons, fields absent from older binaries remain null;
they are never inferred from wall time or logs. The pinned native CI campaign
requires complete after-candidate phase evidence, including every warmup, via
`--require-build-integrity`. The before candidate may omit those fields. The original report and complete resources remain in raw
subcampaign evidence, including failed campaigns.

For a local comparison after both matching binaries are ready, set these
checkout paths to the exact revisions being compared. `NODE_BIN` must contain
the pinned Linux Node executable for your host architecture:

```sh
NODE_BIN=/absolute/path/to/node-v26.15.1/bin
export PATH="$NODE_BIN:$PATH"
BEFORE_CHECKOUT=/absolute/path/to/before-checkout
AFTER_CHECKOUT=/absolute/path/to/after-checkout
python3 benchmarks/compare_candidates.py \
  --before-binary "$BEFORE_CHECKOUT/target/release/oximut" \
  --before-adapter-dir "$BEFORE_CHECKOUT/packages/vitest-adapter" \
  --before-commit "$(git -C "$BEFORE_CHECKOUT" rev-parse HEAD)" \
  --after-binary "$AFTER_CHECKOUT/target/release/oximut" \
  --after-adapter-dir "$AFTER_CHECKOUT/packages/vitest-adapter" \
  --after-commit "$(git -C "$AFTER_CHECKOUT" rev-parse HEAD)" \
  --output .oximut/colord-before-after
```

Run from the checkout containing this harness and installed locked dependencies.
Use `real_project.py` directly for a smaller local qualification; the wrapper
requires the full minimum campaign. The command above is documentation only; this
implementation follow-up did not execute benchmarks or builds.

The `Real project before-after benchmark` workflow runs natively on Ubuntu 24.04
x86_64 with a 90-minute job limit, on manual dispatch or pull requests that
change the harness, the runner (`crates/`, `packages/vitest-adapter/`) or its
Rust/Node build inputs. It creates the baseline worktree in RUNNER_TEMP at the full pinned SHA,
uses separate Cargo target directories for the two candidates, and copies each
binary from its corresponding build. Registry downloads may be shared; compiled
workspace artifacts are isolated. Matching adapters remain in
their respective checkout directories. Both builds and gate tests finish before
timing starts. Runtime paths are set through GITHUB_ENV, not a job-level runner
context. Build metadata records both commits, tool versions, flags, host and
copied binary hashes. The workflow uploads raw projects/reports/logs, all attempts
and summaries even after a failure; dependency symlinks are removed only after
timing to keep artifacts bounded. Hosted runner noise still limits conclusions.

## Local matched qualification, 2026-10-28

[Retained qualification evidence](../benchmarks/results/2026-10-28-colord-local-qualification/README.md)
now includes one matched run for each built candidate. Both passed all exact
workload gates, with 102 tests and the same 10 killed arithmetic edits. The local
sample used less Oximut RSS after the runtime change but more elapsed time and
CPU. It is not a repeated native performance result or target achievement.

[The corrected native synthetic campaign](../benchmarks/results/2026-10-28-matched-native/README.md)
passed its global correctness gate and missed both performance targets at both
scales. It predates the runner optimization. Raw reports, measurements and hashes
are retained alongside the prior invalid campaign. The native colord workflow
must establish its own complete repeated evidence.

A subsequent supervisor candidate also passed the local exact gate. It reduced
raw CPU/wall time relative to the previous local sample, while still trailing
Stryker and missing the targets. Its raw evidence is retained in the same result
directory. The native workflow now evaluates the complete candidate including
that change; single local qualifications are not repeated performance evidence.

## Native build integrity gate

The pinned native workflow requires distinct executable hashes, build metadata
binding the requested commits and observed executable hashes, separate absolute
Cargo target directories, and all eight after-candidate phase timings. It also
requires finite nonnegative durations and disabled-validation records that cover
each of the five declared source files exactly once (one shared instrumented
baseline record listing `files`, or legacy one-`file` records). Missing, duplicated, malformed or
nonfinite evidence invalidates the whole comparison and suppresses all ratios.
Build preflight failures retain metadata and an invalid summary without starting
any timed command. Generic adapter-only comparisons can omit the strict flag
because identical executables and absent older phase data may be intentional.

[The first native colord campaign](../benchmarks/results/2026-10-28-colord-native-build-reuse/README.md)
passed the older workload gate but is invalid as a declared before/after candidate
comparison. Its shared target directory reused the baseline executable for the
after candidate; identical hashes and absent after phase fields exposed this.
The full raw artifact and original summary are preserved separately from strict
revalidation. Its generated ratios establish no candidate or performance target
claim. The corrected workflow must produce fresh valid evidence.

## Qualified native evidence, 2026-10-28

[The corrected native campaign](../benchmarks/results/2026-10-28-colord-native-qualified/README.md)
passed both strict build integrity and the complete workload/measurement gate on
Ubuntu 24.04 x86_64: distinct candidate binaries, all required after-phase data,
one warmup and five measured rounds, all 102 tests and ten identical killed edits.
Original samples, full private projects, reports, logs, build metadata, confidence
intervals and independent read-only revalidation are retained with checksums.

Median paired after/before ratios were 0.8152 wall, 0.7247 CPU and 0.8273 aggregate
peak RSS: reductions of 18.5%, 27.5% and 17.3% from the earlier Oximut candidate.
Against Stryker, the after ratios were 2.4210 wall, 3.3299 CPU and 0.7558 RSS.
Oximut therefore still takes more elapsed time and CPU, with 24.4% lower RSS.
Both performance targets remain missed. These are host/workload-specific results,
not evidence of general application performance or release readiness.

The baseline, disabled-switch and coverage phase medians total roughly 7.65s;
mutation execution is roughly 3.86s. Those validation checks and fresh forks
remain required. The next diagnostic should attribute CPU to startup/loading,
transforms, test execution and process accounting; phase wall times alone cannot
identify the CPU owner. Profiler measurements must stay separate from scored
comparisons. The benchmark parent's own CPU is excluded from the product-tree
CPU measurement, though its activity can affect elapsed time.

The before/after wrapper bounds each subcampaign by the number of tool commands
times `--timeout`, plus 300 seconds for preparation and validation. A timeout
retains the attempt error and raw subcampaign directory, stops further
measurements, and writes a failed global summary with no comparative ratios.

The workflow dispatch input `after_oximut_args` accepts space-separated extra
Oximut arguments for the after candidate only, for example
`--isolation fresh-thread` or `--no-rolling-lanes`. The default is empty; pull-request campaigns keep
the existing command. Words are passed literally without shell evaluation;
quoted values containing spaces are not supported by this input.
The campaign records the arguments in metadata, summary, and execution inputs.
For local campaigns use repeatable `--after-oximut-arg=ARG`; `real_project.py`
accepts repeatable `--oximut-arg=ARG`. Use `=` when ARG begins with `--`.
