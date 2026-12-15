"""Validate a narrow Rust Summary fragment by translating it into Lean.

Unknown syntax fails closed; this is intentionally not a general Rust parser.
"""
import argparse
from pathlib import Path
import re
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[2]
VARIANTS = ("Killed Survived NoCoverage Invalid Timeout "
            "InfrastructureError ResourceExhausted Skipped").split()
FIELDS = ("killed survived no_coverage invalid timeout infrastructure_error "
          "resource_exhausted skipped detected").split()

def require(condition, message):
    if not condition:
        raise ValueError(message)

def translate(source):
    source = re.sub(r"(?m)//[^\n]*", "", source)
    source = re.sub(r"\s+", " ", source)
    outcome = re.search(r"pub enum Outcome \{([^}]+)\}", source)
    require(outcome and outcome[1].replace(",", " ").split() == VARIANTS,
            "Outcome changed: re-audit exhaustiveness")
    pipeline = re.search(
        r"impl Summary \{ pub fn from_results\(results: &\[MutantResult\]\) -> Self \{ (.*?) Self \{ (.*?) \} \} ",
        source)
    require(pipeline, "Could not recognize Summary::from_results")
    body, result = pipeline.groups()
    closure = "let count = |outcome| { results .iter() .filter(|result| result.outcome == outcome) .count() }; "
    body = body + " "
    require(body.startswith(closure), "The counting closure changed")
    environment = {}
    statements = []
    for statement in body[len(closure):].split(";"):
        if not statement.strip():
            continue
        match = re.fullmatch(r"let ([a-z_]+) = (.+)", statement.strip())
        require(match, "Unknown binding: " + statement)
        name, rhs = match.groups()
        require(name not in environment, "Repeated binding")
        occurrence = re.fullmatch(r"count\(Outcome::([A-Za-z]+)\)", rhs)
        if occurrence:
            require(occurrence[1] in VARIANTS, "Unknown outcome")
            expr = f"count .{occurrence[1]} xs"
        else:
            expr = add(rhs, environment)
        environment[name] = name
        statements.append(f"  let {name} := {expr}")
    fields = {}
    for item in result.split(","):
        item = item.strip()
        if not item:
            continue
        key, sep, value = item.partition(": ")
        require(key not in fields, "Repeated field")
        fields[key] = value if sep else key
    require(set(fields) == set(FIELDS) | {"total", "score_denominator", "score", "complete"},
            "Summary fields changed")
    require(fields["total"] == "results.len()", "Could not recognize total")
    require(fields["score"] == "(denominator > 0).then(|| 100.0 * detected as f64 / denominator as f64)",
            "Score expression changed")
    complete, comparison, zero = fields["complete"].partition(" == ")
    require(comparison and zero == "0", "Could not recognize completion")
    keys = [*FIELDS, "score_denominator"]
    real_fields = ", ".join(["xs.length"] + [add(fields[k], environment) for k in keys])
    real_complete = add(complete, environment)
    return "\n".join(statements) + f"\n  ([{real_fields}], ({real_complete}) == 0)\n"

def add(expr, environment):
    names = expr.split(" + ")
    require(all(x in environment for x in names), "Unmodeled arithmetic expression: " + expr)
    return " + ".join(environment[x] for x in names)

def translate_consumers(source):
    source = re.sub(r"\s+", " ", source)
    exit_method = re.search(
        r"pub fn exit_code\(&self\) -> u8 \{ if !self\.complete \{ ([0-9]+) \} else if "
        r"self\.survived \+ self\.no_coverage > 0 \{ ([0-9]+) \} else \{ ([0-9]+) \} \}",
        source)
    cache_method = re.search(
        r"pub fn cacheable\(&self\) -> bool \{ self\.complete && self\.timeout == ([0-9]+) \}",
        source)
    require(exit_method and cache_method, "Unexpected exit or cache expression")
    unsuccessful, survivors, success = exit_method.groups()
    timeout_bound = cache_method[1]
    return f"""
def sourceExit (xs : List Outcome) : Nat :=
  let (fields, complete) := sourceSummary xs
  if !complete then {unsuccessful}
  else if fields[2]! + fields[3]! > 0 then {survivors} else {success}
def sourceCache (xs : List Outcome) : Bool :=
  let (fields, complete) := sourceSummary xs
  complete && fields[5]! == {timeout_bound}
"""

def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--lean", default="lean")
    parser.add_argument("--mutate", action="store_true", help="misclassify a timeout as a kill in the extracted code")
    args = parser.parse_args()
    source = (ROOT / "crates/core/src/lib.rs").read_text()
    if args.mutate:
        source = source.replace("let timeout = count(Outcome::Timeout);",
                                "let timeout = count(Outcome::Killed);", 1)
    model = (ROOT / "verification/lean/SummaryPartition.lean").read_text()
    model += "\ndef sourceSummary (xs : List Outcome) : List Nat × Bool :=\n" + translate(source)
    model += translate_consumers(source)
    model += """
theorem sourceSummaryRefinesContract (xs : List Outcome) :
    sourceSummary xs =
      ([xs.length, count .Killed xs, count .Survived xs, count .NoCoverage xs,
        count .Invalid xs, count .Timeout xs, count .InfrastructureError xs,
        count .ResourceExhausted xs, count .Skipped xs, detected xs, denominator xs],
       excluded xs == 0) := by
  rfl

theorem sourceExitAndCacheRefineContract (xs : List Outcome) :
    (sourceExit xs, sourceCache xs) =
      (if excluded xs != 0 then 2 else if count .Survived xs + count .NoCoverage xs > 0 then 1 else 0,
       excluded xs == 0 && count .Timeout xs == 0) := by
  rw [sourceExit, sourceCache, sourceSummaryRefinesContract]
  rfl
"""
    with tempfile.TemporaryDirectory() as work:
        path = Path(work) / "SummaryPartition.lean"
        path.write_text(model, encoding="utf-8")
        subprocess.run([args.lean, str(path)], check=True)
    print("6 universal Lean theorems; source-derived outcome counts refine contract")

if __name__ == "__main__":
    main()
