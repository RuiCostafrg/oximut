// Contracts for the integer deadline helpers of crates/cli/src/deadlines.rs.
//
// This file is a template, not a module the build compiles. verification/check.py
// replaces every `// splice:` line with the exact text of that item in
// crates/cli/src/deadlines.rs (a constant's line, the struct's body, a method from
// `pub fn` to its closing brace) and runs Verus on the result with --no-cheating, so
// no `assume`, `admit` or `external_body` can stand in for a proof. The shipped crate
// does not change and does not depend on vstd.
//
// The floating-point deadlines (`derive`, `for_mutant`, `for_lane`,
// `cpu_budget_for_lane`) are outside this proof: Verus has no specification for
// f64::ceil, is_finite or min.
#![allow(unused)]
use vstd::prelude::*;

// splice: const MAX_TIMEOUT_MS
// splice: const HIT_LIMIT_FACTOR
// splice: const HIT_LIMIT_FLOOR
// splice: const EVALUATION_LIMIT_FACTOR
// splice: const EVALUATION_LIMIT_FLOOR
// splice: const WARM_TIMEOUT_MS

verus! {

/// `baseline * factor`, saturated at u64::MAX, and never below `floor`, in
/// mathematical integers.
pub open spec fn limit(baseline: int, factor: int, floor: int) -> int {
    let scaled = if baseline * factor > u64::MAX { u64::MAX as int } else { baseline * factor };
    if scaled < floor { floor } else { scaled }
}

/// The user's own deadline (`--timeout-ms`) or constant (`--timeout-constant-ms`)
/// turns the lane limits off.
pub open spec fn user_deadline(d: Deadlines) -> bool {
    d.fixed_ms is Some || d.lane_cpu_constant_ms is None
}

/// What the limits promise, for any factor of at least 1: never below the floor or the
/// baseline (a mutant that does no more than the baseline did is never stopped for it),
/// representable, exact while the product fits, and monotone in the baseline.
proof fn limit_properties(baseline: int, other: int, factor: int, floor: int)
    requires
        0 <= baseline <= u64::MAX,
        baseline <= other <= u64::MAX,
        1 <= factor <= u64::MAX,
        0 <= floor <= u64::MAX,
    ensures
        limit(baseline, factor, floor) >= floor,
        limit(baseline, factor, floor) >= baseline,
        limit(baseline, factor, floor) <= u64::MAX,
        baseline * factor <= u64::MAX ==> limit(baseline, factor, floor)
            == if baseline * factor < floor { floor } else { baseline * factor },
        limit(baseline, factor, floor) <= limit(other, factor, floor),
{
    assert(baseline * factor >= baseline) by (nonlinear_arith)
        requires baseline >= 0, factor >= 1;
    assert(baseline * factor <= other * factor) by (nonlinear_arith)
        requires 0 <= baseline <= other, factor >= 1;
}

/// The tuned constants keep those promises: each factor is at least 1, and a floor
/// below the bound every deadline has would be no floor at all.
proof fn limit_constants()
    ensures
        HIT_LIMIT_FACTOR >= 1,
        EVALUATION_LIMIT_FACTOR >= 1,
        HIT_LIMIT_FLOOR >= 1,
        EVALUATION_LIMIT_FLOOR >= HIT_LIMIT_FLOOR,
        1 <= WARM_TIMEOUT_MS <= MAX_TIMEOUT_MS,
{
}

proof fn hit_limit_promises(baseline: u64, other: u64)
    requires baseline <= other,
    ensures
        limit(baseline as int, HIT_LIMIT_FACTOR as int, HIT_LIMIT_FLOOR as int) >= baseline,
        limit(baseline as int, HIT_LIMIT_FACTOR as int, HIT_LIMIT_FLOOR as int) >= HIT_LIMIT_FLOOR,
        limit(baseline as int, HIT_LIMIT_FACTOR as int, HIT_LIMIT_FLOOR as int)
            <= limit(other as int, HIT_LIMIT_FACTOR as int, HIT_LIMIT_FLOOR as int),
        limit(baseline as int, EVALUATION_LIMIT_FACTOR as int, EVALUATION_LIMIT_FLOOR as int) >= baseline,
        limit(baseline as int, EVALUATION_LIMIT_FACTOR as int, EVALUATION_LIMIT_FLOOR as int)
            >= EVALUATION_LIMIT_FLOOR,
        limit(baseline as int, EVALUATION_LIMIT_FACTOR as int, EVALUATION_LIMIT_FLOOR as int)
            <= limit(other as int, EVALUATION_LIMIT_FACTOR as int, EVALUATION_LIMIT_FLOOR as int),
{
    limit_constants();
    limit_properties(baseline as int, other as int, HIT_LIMIT_FACTOR as int, HIT_LIMIT_FLOOR as int);
    limit_properties(
        baseline as int, other as int, EVALUATION_LIMIT_FACTOR as int, EVALUATION_LIMIT_FLOOR as int);
}

} // verus!

#[verus_verify]
// splice: struct Deadlines

#[verus_verify]
impl Deadlines {
    #[verus_spec(r =>
        ensures r == (match self.fixed_ms { Some(fixed) => fixed, None => WARM_TIMEOUT_MS }),
    )]
    // splice: fn warm_ms

    #[verus_spec(r =>
        ensures
            user_deadline(*self) ==> r is None,
            !user_deadline(*self) ==> r == Some(
                limit(baseline_hits as int, HIT_LIMIT_FACTOR as int, HIT_LIMIT_FLOOR as int) as u64),
    )]
    // splice: fn hit_limit_for_lane

    #[verus_spec(r =>
        ensures
            user_deadline(*self) ==> r is None,
            !user_deadline(*self) ==> r == Some(limit(
                baseline_evaluations as int, EVALUATION_LIMIT_FACTOR as int,
                EVALUATION_LIMIT_FLOOR as int) as u64),
    )]
    // splice: fn evaluation_limit_for_lane

    // A rerun on an ordinary worker gets back exactly what the lane's smaller
    // constant took away, and nothing under a fixed deadline.
    #[verus_spec(r =>
        ensures
            self.fixed_ms is Some ==> r == 0,
            self.fixed_ms is None && self.lane_constant_ms <= self.constant_ms
                ==> self.lane_constant_ms + r == self.constant_ms,
            self.fixed_ms is None && self.lane_constant_ms > self.constant_ms ==> r == 0,
    )]
    // splice: fn cold_extra_ms
}
