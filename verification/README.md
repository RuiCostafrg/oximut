# Proofs

The `pdd` check (`.github/workflows/pdd.yml`) runs `verification/check.py --self-test` on every pull request and
every push to `main`. It proves two small parts of Oximut where a bug would hurt quietly: the limits that stop a lane
as a timeout, and the counts that decide the score, the exit code and whether a run is cached. Nothing here is built
into the shipped binary. The production crates have no new dependency, and none of their files change.

## What is proven

**Deadline helpers, by Verus on the real code.** `warm_ms`, `hit_limit_for_lane`, `evaluation_limit_for_lane` and
`cold_extra_ms` in `crates/cli/src/deadlines.rs`, with the constants they use. `check.py` copies their exact text into
`verus/deadlines.rs`, which holds the contracts, and runs Verus with `--no-cheating`, which refuses `assume`, `admit`
and `external_body`. Verus proves, for every input:

- A fixed deadline (`fixed_ms`, from `--timeout-ms`) or no CPU constant (`lane_cpu_constant_ms`, unset by
  `--timeout-constant-ms`) turns both lane limits off. Otherwise each limit is `baseline × factor`, saturated at
  `u64::MAX` and never below its floor. How the flags set those fields is in `main.rs`, outside the proof.
- A limit is never below the baseline count, and never decreases as the baseline grows. So a mutant that evaluates
  no more often than the baseline did is never over its limit; the worker that enforces it is outside the proof.
- The tuned constants keep those promises: each factor is at least 1, and the evaluation floor is at least the hit
  floor. A change of a constant that breaks them fails the check; any other retuning passes.
- A rerun on an ordinary worker gets back exactly what the lane's smaller constant took away, and nothing under a
  fixed deadline. `--timeout-ms` is also the warm-up deadline.

**Outcome summary, by Lean on a translation of the real code.** `Summary::from_results`, `exit_code` and `cacheable`
in `crates/core/src/lib.rs`. `lean/Summary.lean` holds the contract. Lean proves, for every list of outcomes:

- Every mutant lands in exactly one bucket: the score's denominator and the excluded outcomes add up to the total.
- The exit code is 0 exactly when every mutant was killed or timed out, and 2 exactly when one could not be scored.
- `cacheable()` is true exactly when every mutant was killed, survived or had no coverage. A timeout depends on
  the machine, so such a run never counts as reusable. `cacheable()` feeds the cache policy's record; whether
  outcomes are written to the cache is decided by a separate check in `crates/cli/src/cache.rs` (`stage`), which
  is not proven.

The CLI then also marks a run incomplete when its baseline or cleanup failed, or a retry saw changed inputs
(`summary.complete &= …` in `crates/cli/src/main.rs`), outside the proof. It can only turn a run incomplete, so
what the CLI reports keeps the one-way guarantees: exit 0 still means every mutant was detected, and `cacheable()`
still means no timeout and no unscored mutant.

`check.py` translates the three Rust functions into Lean and proves the translation equals the contract. Then it
compiles the Rust and replays it against the translation on every mix of zero to two mutants of each outcome (6,561
lists). The replay tests the translator's reading of Rust.

## What is trusted, not proven

- **The splice and the translator.** `check.py` reads each item by a pattern that must match exactly once, at the
  top level and outside any block comment; the Lean translation and the replay read the same items. The
  translator accepts only the shapes it knows. The template must keep its three lemmas and a contract on each
  method, and Verus must report exactly the items the template holds. A change of shape stops the check with "The source changed shape" and
  needs an update here, not a weaker proof.
- **Verus's specifications of the standard library** (`Option::unwrap_or`, `is_some`, `saturating_mul`,
  `saturating_sub`, `max`), and Lean's kernel with its three standard axioms. The check fails on any other axiom and
  on `sorry`.
- **The translator's model of Rust semantics** for the summary: closures, `filter().count()` and `usize` sums. The
  replay covers it on 6,561 lists. The partition theorem bounds every sum by the list's length, so none can overflow.

## What is outside

The floating-point deadlines (`derive`, `for_mutant`, `for_lane`, `cpu_budget_for_lane`), where Verus has no
specification for `f64::ceil`, `is_finite` or `min`; the score's floating-point value; how the scheduler enforces a
deadline; and everything else in the repository.

## Run it

You need Verus, its Rust toolchain and Lean, which `pdd-kit tool verus install` and `pdd-kit tool lean install`
fetch (see `pdd-kit tool verus knowledge` for the environment Verus needs). Then run:

```sh
python3 verification/check.py --self-test --verus <verus> --lean <lean> --rustc <rustc>
```

`--self-test` plants faults in memory: wrapping arithmetic, an ignored override, the wrong floor, a subtraction the
wrong way round, a zero factor, timeouts counted as kills or cached, survivors that exit 0, and a proof of `False`.
Each must fail as a proof failure. A planted fault that no longer applies to the source stops the check, so the
controls are kept current.
