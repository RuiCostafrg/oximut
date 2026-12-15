# Lean verification map

The audit compares selected properties of main at `b2be8a83c755987dbf0ef4a93d084becc07487a6` against executable specifications. It does not prove the full repository.

| Component | Evidence | Remaining obligations |
| --- | --- | --- |
| Rust CLI lane deadlines | `Deadlines.lean`, 5 theorems; 152 exact-source Rust/model comparisons | Floating-point wall/CPU derivation, admission, timer delivery, process cleanup |
| Rust core report | `Summary.lean`, 5 theorems; 6,561 exact-source Rust/model comparisons over 0–2 cases of each outcome | Per-mutant classification, full serialization, score rounding, upstream adapter correctness |
| Other CLI/core and Oxc instrumentation | Existing Linux Rust workspace suite (259 passed on the pinned main) | Formal translation validation, scheduler process/lifecycle refinement, cache identity and durability |
| Vitest JS adapter, npm launcher, Action and packaging | Not machine-proved here | Adapter protocol, JS lifecycle, distribution and integration checks |
| Homebrew formula metadata | Separate tap checks in the corresponding tap repositories | Native installation, downloaded artifact provenance, workflow semantics |

Run with Lean 4.35.0, Rust 1.96 and Python 3:
```sh
python3 verification/lean/check_deadlines.py
python3 verification/lean/check_summary.py
```

Append `--mutate` to either command for an expected failure. The report negative control allows caching a timeout in the temporary Rust program and fails on a single-timeout report. The Lean report theorems quantify over natural-number counts; the source/model bridge is a finite comparison, not a proof of Rust semantics. Source extraction links the checked functions to production but intentionally does not model floating-point score values.
