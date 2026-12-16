"""Replay the exact Rust report implementation against a Lean count model."""
import argparse
from itertools import product
from pathlib import Path
import re
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[2]
NAMES = ("Killed Survived NoCoverage Invalid Timeout InfrastructureError "
         "ResourceExhausted Skipped").split()

def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--lean", default="lean")
    parser.add_argument("--rustc", default="rustc")
    parser.add_argument("--mutate", action="store_true", help="intentionally permit caching timeouts")
    args = parser.parse_args()
    source = (ROOT / "crates/core/src/lib.rs").read_text()
    outcome = re.search(r"pub enum Outcome \{\n[\s\S]*?\n\}", source)[0]
    summary = re.search(r"pub struct Summary \{\n[\s\S]*?\n\}\n\nimpl Summary \{\n[\s\S]*?\n\}", source)[0]
    if args.mutate:
        summary = summary.replace("self.complete && self.timeout == 0", "self.complete")
    cases = list(product(range(3), repeat=len(NAMES)))
    rust_program = '''
#[derive(Clone, Copy, PartialEq, Eq)]
''' + outcome + '''
pub struct MutantResult { outcome: Outcome }
''' + summary + '''
fn main() {
    let kinds = [''' + ",".join("Outcome::" + name for name in NAMES) + '''];
    for mut n in 0..6561 {
        let mut results = Vec::new();
        for outcome in kinds.into_iter().rev() {
            for _ in 0..(n % 3) { results.push(MutantResult {outcome}); }
            n /= 3;
        }
        let s = Summary::from_results(&results);
        println!("{:?}", [s.detected, s.score_denominator, s.complete as usize,
            s.cacheable() as usize, s.exit_code() as usize, s.score.is_some() as usize]);
    }
}
'''
    modeled = (ROOT / "verification/lean/Summary.lean").read_text()
    modeled += """
def countsFromDigits (xs : List Nat) : Counts :=
  match xs with
  | [a,b,c,d,e,f,g,h] => ⟨a,b,c,d,e,f,g,h⟩
  | _ => ⟨0,0,0,0,0,0,0,0⟩
def digits (n : Nat) : List Nat :=
  (List.range 8).reverse.map (fun p => (n / 3^p) % 3)
def replay (i : Nat) : List Nat := (countsFromDigits (digits i)).report
def main : IO Unit := do
  for i in [:6561] do IO.println (repr (replay i))
"""
    with tempfile.TemporaryDirectory() as work:
        work = Path(work)
        rust_file, binary, lean_file = work/"source.rs", work/"native", work/"Summary.lean"
        rust_file.write_text(rust_program)
        lean_file.write_text(modeled)
        subprocess.run([args.rustc, "--edition=2024", rust_file, "-o", binary], check=True)
        native = subprocess.check_output([binary], text=True).splitlines()
        result = subprocess.run([args.lean, "--run", lean_file], capture_output=True, text=True)
        if result.returncode:
            raise SystemExit(result.stdout + result.stderr)
        reference = result.stdout.splitlines()
    if len(native) != len(reference) or len(native) != len(cases):
        raise SystemExit("Incorrect replay length")
    for case, actual, expected in zip(cases, native, reference):
        if actual != expected:
            raise SystemExit(f"Rust/Lean mismatch at {case}: {actual} vs {expected}")
    print(f"5 Lean theorems; {len(cases)} source/model matches")

if __name__ == "__main__":
    main()
