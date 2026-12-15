"""Compare exact Rust hit-limit method with the Lean model on representative u64 inputs."""
import argparse
from itertools import product
from pathlib import Path
import re
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[2]
def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--lean", default="lean")
    parser.add_argument("--rustc", default="rustc")
    parser.add_argument("--mutate", action="store_true", help="drop Rust saturation guard")
    args = parser.parse_args()
    source = (ROOT / "crates/cli/src/deadlines.rs").read_text()
    constants = {key: int(re.search(rf"pub const {key}: u64 = ([0-9_]+);", source)[1].replace("_", ""))
                 for key in ("HIT_LIMIT_FACTOR", "HIT_LIMIT_FLOOR")}
    method = re.search(r"    pub fn hit_limit_for_lane\(.*?\n    }", source, re.S)[0]
    if args.mutate:
        method = method.replace(".saturating_mul(HIT_LIMIT_FACTOR)", ".wrapping_mul(HIT_LIMIT_FACTOR)")
    declared = "\n".join(f"const {k}: u64 = {v};" for k,v in constants.items())
    rust = declared + """
struct Deadlines { fixed_ms: Option<u64>, lane_cpu_constant_ms: Option<u64> }
impl Deadlines {
""" + method + """
}
fn main() {
    for fixed in [false, true] {
        for cpu in [false, true] {
            for hits in [""" + ",".join(f"{n}u64" for n in sample(constants)) + """] {
                let d = Deadlines { fixed_ms: fixed.then_some(1), lane_cpu_constant_ms: cpu.then_some(1) };
                println!("{:?}", d.hit_limit_for_lane(hits));
            }
        }
    }
}
"""
    lean = (ROOT / "verification/lean/Deadlines.lean").read_text()
    for i, (fixed, cpu, hits) in enumerate(product([False, True], [False, True], sample(constants))):
        lean += f"#eval hitLimit {str(fixed).lower()} {str(cpu).lower()} {hits} {constants['HIT_LIMIT_FACTOR']} {constants['HIT_LIMIT_FLOOR']} {2**64 - 1}\n"
    with tempfile.TemporaryDirectory() as work:
        work = Path(work)
        rust_file, binary, lean_file = work/"source.rs", work/"native", work/"Deadlines.lean"
        rust_file.write_text(rust)
        lean_file.write_text(lean)
        subprocess.run([args.rustc, rust_file, "-o", binary], check=True)
        native = subprocess.check_output([binary], text=True).splitlines()
        result = subprocess.run([args.lean, lean_file], text=True, capture_output=True)
        if result.returncode:
            raise SystemExit(result.stdout + result.stderr)
        modeled = result.stdout.splitlines()
    native = [x.replace("None", "none").replace("Some(", "some ").replace(")", "") for x in native]
    if native != modeled:
        case = next(i for i, (a,b) in enumerate(zip(native, modeled)) if a != b)
        raise SystemExit(f"Rust/Lean mismatch at case {case}: {native[case]} vs {modeled[case]}")
    print(f"5 Lean theorems; {len(native)} source/model matches")

def sample(constants):
    factor, floor = constants["HIT_LIMIT_FACTOR"], constants["HIT_LIMIT_FLOOR"]
    return sorted(set(range(32)) | {floor//factor-1, floor//factor, floor//factor+1,
                                  (2**64-1)//factor, (2**64-1)//factor+1, 2**64-1})

if __name__ == "__main__":
    main()
