# Outcome parity corpus

Proves that the fast execution modes report the same per-mutant outcomes as the
reference mode on real open-source Vitest projects, not only the vendored colord
corpus. Run by `.github/workflows/outcome-parity.yml` (manual dispatch, and on pull
requests touching the engine, adapter or this directory).

`corpus.json` pins each project to an exact commit. `configs/<name>.vitest.config.ts`
is copied into the checkout as the Vitest config Oximut runs: the upstream test files
named in `include`, under the isolation Oximut requires. Projects are checked out
under `.parity-work/` inside the repository so they resolve the repository's pinned
Vitest; none of them is installed.

| mode | arguments |
| --- | --- |
| `reference` | `--execution fresh --no-zygote --no-test-selection` |
| `persistent` | `--execution persistent --no-zygote --no-test-selection` |
| `zygote` | `--execution persistent --zygote --no-test-selection --no-zygote-precollect --no-rolling-lanes` |
| `defaults` | none: the defaults (persistent, test selection, zygote, precollect, rolling lanes) |

Every mode runs with `--workers 4 --no-cache`. Mutants are keyed by the exact edited
file (`benchmarks/m6.py` `mutation_identity`), and `mutation_identity_outcome_sha256`
is the digest of `{identity: outcome}`, as in the colord benchmark reports.

Any difference fails the run: one line per differing mutant (id, `file:line`, mutator,
reference outcome, mode outcome), and the digests of every mode in the job summary. A
mode also fails when it did not run as named, or when the run is not complete:

- its diagnostics must report every flag it asked for, and the zygote modes must fork;
- `defaults` must narrow at least one mutant to its test files, and the zygote must count
  forks from collected templates for at least half of the mutants whose selection allows
  one (`selection.mode` is `files`, without the reason `outside-test-execution-files`).
  This is a floor that shows the path is in use: the report does not say which of those
  mutants could not use a template for another reason, or which attempt gave an outcome;
- the other modes must neither select tests nor use a template.

A project whose test files rule templates out has `noTemplates` in `corpus.json`, with the
reason; it must then build no template at all.

A `survived` mutant that test selection reports as `no-coverage` counts as a
difference; it is not normalised away.

`corpus.json` can approve two kinds of expected result per project, each with a `reason`
that someone checked against the project's tests, and each failing the run when it is no
longer observed:

- `expectedRefinements`: a mutant no test reaches, which test selection reports as
  `no-coverage` and the full-suite modes as `survived`. Only that one change is
  approved, and only for the `defaults` mode.
- `expectedTimeouts`: a mutant that does not terminate (a loop counter turned the wrong
  way) or takes exponentially long, which exhausts its deadline in every mode. Oximut
  counts a timeout as detected, so the run is complete and its exit code does not show it.
  Any timeout that is not listed fails the run, even when every mode agrees on it: a fault
  that all modes share, such as a deadline that is too short, would look the same.

```sh
cargo build --release -p oximut-cli
python3 scripts/build-zygote-addon.py
python3 benchmarks/parity/run_parity.py --projects ufo pathe
python3 benchmarks/tests/test_parity.py
```
