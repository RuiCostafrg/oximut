"""Translate every operation of Oximut's three integer deadline helpers.

This is a fail-closed translator for the supported source fragment, not a Rust parser.
"""
import argparse
from pathlib import Path
import re
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[2]

def required_match(pattern, source, name):
    match = re.fullmatch(pattern, source)
    if not match:
        raise ValueError(f"{name}: unrecognized source; review the proof adapter")
    return match

def extract(source, name, signature):
    method = re.search(
        rf"(?m)^    pub fn {name}\({re.escape(signature)}\) [^\n]+\{{\n(.*?)^    \}}",
        source, re.S | re.M)
    if not method:
        raise ValueError(f"{name}: method missing")
    return re.sub(r"\s+", "", method[1])

def constant(source, name):
    match = re.search(rf"(?m)^pub const {name}: u64 = ([0-9_]+);$", source)
    if not match:
        raise ValueError(f"{name}: constant missing")
    return int(match[1].replace("_", ""))

def extract_typing(source):
    fields = ("fixed_ms: Option<u64>", "lane_cpu_constant_ms: Option<u64>",
              "constant_ms: u64", "lane_constant_ms: u64")
    match = re.search(r"(?m)^pub struct Deadlines \{\n(.*?)^\}", source, re.S | re.M)
    if not match or any(f"pub {field}," not in match[1] for field in fields):
        raise ValueError("Deadlines field typing no longer matches U64 contract")
    for name, result in [("warm_ms", "u64"), ("cold_extra_ms", "u64"),
                         ("hit_limit_for_lane", "Option<u64>")]:
        if not re.search(rf"pub fn {name}\([^)]*\) -> {re.escape(result)} \{{", source):
            raise ValueError(f"{name}: output typing changed")

def translated(source):
    extract_typing(source)
    warm = extract(source, "warm_ms", "&self")
    required_match(r"self\.fixed_ms\.unwrap_or\(WARM_TIMEOUT_MS\)", warm, "warm_ms")
    hit = extract(source, "hit_limit_for_lane", "&self, baseline_hits: u64")
    hm = required_match(
        r"ifself\.fixed_ms\.is_some\(\)(\|\||&&)self\.lane_cpu_constant_ms\.is_none\(\)"
        r"\{returnNone;\}Some\(baseline_hits\.(saturating_mul|wrapping_mul)"
        r"\(HIT_LIMIT_FACTOR\)\.max\(HIT_LIMIT_FLOOR\),?\)", hit, "hit_limit_for_lane")
    cold = extract(source, "cold_extra_ms", "&self")
    required_match(
        r"ifself\.fixed_ms\.is_some\(\)\{return0;\}"
        r"self\.constant_ms\.saturating_sub\(self\.lane_constant_ms\)", cold, "cold_extra_ms")
    flag = hm[1]
    multiply = "saturatingMul" if hm[2] == "saturating_mul" else "wrappingMul"
    return f"""
def sourceWarm (x : Inputs) : Nat :=
  (x.fixedMs.map Fin.val).getD {constant(source, "WARM_TIMEOUT_MS")}
def sourceHit (x : Inputs) : Option Nat :=
  if x.fixedMs.isSome {flag} x.laneCpuConstantMs.isNone then none
  else some (max ({multiply} x.baselineHits.val {constant(source, "HIT_LIMIT_FACTOR")})
                 {constant(source, "HIT_LIMIT_FLOOR")})
def sourceColdExtra (x : Inputs) : Nat :=
  if x.fixedMs.isSome then 0 else saturatingSub x.constantMs.val x.laneConstantMs.val
"""

CLAIMS = """
theorem warmEquivalence (x : Inputs) : sourceWarm x = expectedWarm x := by
  rcases x with ⟨fixed, cpu, hits, ordinary, lane⟩
  cases fixed <;> rfl

theorem hitEquivalence (x : Inputs) : sourceHit x = expectedHit x := by
  rcases x with ⟨fixed, cpu, hits, ordinary, lane⟩
  cases fixed <;> cases cpu <;> simp [sourceHit, expectedHit]
  · simp [saturatingMul, cap]
    split <;> rename_i h
    · simp only [Option.some.injEq]
      omega
    · split <;> simp only [Option.some.injEq] <;> omega

theorem coldEquivalence (x : Inputs) : sourceColdExtra x = expectedColdExtra x := by
  rcases x with ⟨fixed, cpu, hits, ordinary, lane⟩
  cases fixed <;> simp [sourceColdExtra, expectedColdExtra, saturatingSub]
  omega

theorem completeKernel (x : Inputs) :
    (sourceWarm x, sourceHit x, sourceColdExtra x) =
    (expectedWarm x, expectedHit x, expectedColdExtra x) := by
  rw [warmEquivalence, hitEquivalence, coldEquivalence]

theorem warmFitsU64 (x : Inputs) : sourceWarm x < 2^64 := by
  rw [warmEquivalence]
  cases h : x.fixedMs with
  | none => simp [expectedWarm, h]
  | some n => simp [expectedWarm, h]

theorem coldFitsU64 (x : Inputs) : sourceColdExtra x < 2^64 := by
  have bounded := x.constantMs.isLt
  simp [sourceColdExtra, saturatingSub]
  split <;> omega

theorem hitFitsU64 (x : Inputs) (n : Nat) (h : sourceHit x = some n) :
    100000 ≤ n ∧ n < 2^64 := by
  unfold sourceHit at h
  split at h
  · contradiction
  · simp [saturatingMul, cap] at h
    omega
"""

def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--lean", default="lean")
    parser.add_argument("--mutate", choices=("wrapping", "ignore-one-override"))
    args = parser.parse_args()
    source = (ROOT / "crates/cli/src/deadlines.rs").read_text()
    if args.mutate == "wrapping":
        source = source.replace(".saturating_mul(HIT_LIMIT_FACTOR)", ".wrapping_mul(HIT_LIMIT_FACTOR)", 1)
    if args.mutate == "ignore-one-override":
        source = source.replace("self.fixed_ms.is_some() || self.lane_cpu_constant_ms.is_none()",
                                "self.fixed_ms.is_some() && self.lane_cpu_constant_ms.is_none()", 1)
    model = (ROOT / "verification/lean/DeadlineKernel.lean").read_text()
    with tempfile.TemporaryDirectory() as work:
        path = Path(work) / "DeadlineKernel.lean"
        path.write_text(model + translated(source) + CLAIMS, encoding="utf-8")
        subprocess.run([args.lean, str(path)], check=True)
    print("7 Lean theorems; complete integer deadline helper kernel")

if __name__ == "__main__":
    main()
