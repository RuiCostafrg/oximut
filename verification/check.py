#!/usr/bin/env python3
"""Run Oximut's proofs against the source as it stands.

1. Verus proves the integer deadline helpers of crates/cli/src/deadlines.rs. Their
   exact text is spliced into verification/verus/deadlines.rs, which holds the
   contracts, and checked with --no-cheating.
2. Lean proves that Summary::from_results, exit_code and cacheable in
   crates/core/src/lib.rs meet the contract in verification/lean/Summary.lean for
   every list of outcomes. A small translator, which rejects any syntax it does not
   know, turns those functions into Lean.
3. The compiled Rust of those functions is replayed against the Lean translation
   on every mix of up to two mutants of each outcome (6,561 lists), so the
   translator's reading of Rust is tested too.

--self-test then plants faults in memory (in the source, the constants and the
contracts) and requires each one to fail as a proof failure, not as a parse error.
It also requires the check to refuse, as a changed shape, a commented-out copy of
the code and a template that lost a lemma or a contract.

Needs verus, lean and rustc on PATH, or --verus, --lean and --rustc.
"""
import argparse
import os
import re
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
DEADLINES = ROOT / "crates/cli/src/deadlines.rs"
CORE = ROOT / "crates/core/src/lib.rs"
VERUS_TEMPLATE = ROOT / "verification/verus/deadlines.rs"
LEAN_CONTRACT = ROOT / "verification/lean/Summary.lean"
VARIANTS = ("Killed Survived NoCoverage Invalid Timeout "
            "InfrastructureError ResourceExhausted Skipped").split()
FIELDS = ("killed survived no_coverage invalid timeout infrastructure_error "
          "resource_exhausted skipped detected").split()
# What the template must keep. Verus reports one result per constant, spec, proof and
# exec function: 6 + 2 + 3 + 4. Change these only together with the template.
EXPECTED_VERIFIED = 15
REQUIRED_LEMMAS = ("limit_properties", "limit_constants", "hit_limit_promises")
REQUIRED_METHODS = ("warm_ms", "hit_limit_for_lane", "evaluation_limit_for_lane", "cold_extra_ms")
IMPL_SUMMARY = r"^impl Summary \{\n.*?^\}$"


class Unrecognized(Exception):
    """The source no longer has the shape the proof reads: review the proof."""


def require(condition, message):
    if not condition:
        raise Unrecognized(message)


def block_comments(text):
    """The spans of /* */ comments, which Rust nests."""
    spans, depth, start, i = [], 0, 0, 0
    while i < len(text) - 1:
        pair = text[i:i + 2]
        if pair == "/*":
            start, depth, i = (i if depth == 0 else start), depth + 1, i + 2
        elif pair == "*/" and depth:
            depth, i = depth - 1, i + 2
            if depth == 0:
                spans.append((start, i))
        else:
            i += 1
    return spans


def only_match(pattern, text, what):
    """The one top-level match of `pattern`: none inside a block comment, and no
    second match anywhere, so the proof reads the code that compiles."""
    found = list(re.finditer(pattern, text, re.M | re.S))
    require(len(found) == 1, f"{what}: expected exactly one match in the source, found {len(found)}")
    match = found[0]
    require(not any(a <= match.start() < b for a, b in block_comments(text)),
            f"{what}: the only match is inside a block comment")
    require("/*" not in match[0], f"{what}: contains a block comment the proof does not read")
    return match


def only(pattern, text, what):
    return only_match(pattern, text, what)[0]


def fn_pattern(name):
    return rf"^    pub fn {name}\(.*?^    \}}$"


def const_pattern(name):
    return rf"^pub const {name}: u64 = [0-9_]+;$"


# Verus: splice the exact source into the contracts.

def splice(template, source):
    def item(match):
        kind, name = match[1], match[2]
        if kind == "const":
            text = only(const_pattern(name), source, f"const {name}")
            return "#[verus_verify]\n" + text
        if kind == "struct":
            return only(rf"^pub struct {name} \{{\n.*?^\}}$", source, f"struct {name}")
        require(kind == "fn", f"unknown splice kind {kind}")
        return only(fn_pattern(name), source, f"fn {name}")
    spliced, count = re.subn(r"^\s*// splice: (\w+) (\w+)$", item, template, flags=re.M)
    require(count > 0, "the template has no splice lines")
    return spliced


def check_template(template):
    """Deleting a lemma or a method's contract would weaken the proof silently."""
    for lemma in REQUIRED_LEMMAS:
        require(len(re.findall(rf"^proof fn {lemma}\(", template, re.M)) == 1,
                f"the template lost the lemma {lemma}")
    for method in REQUIRED_METHODS:
        line = re.search(rf"^    // splice: fn {method}$", template, re.M)
        require(line, f"the template no longer splices {method}")
        attribute = template[template.rfind("#[", 0, line.start()):line.start()]
        require(attribute.startswith("#[verus_spec(r =>") and "ensures" in attribute
                and attribute.rstrip().endswith(")]"),
                f"{method} lost its contract in the template")


def verus(args, source, template, work):
    check_template(template)
    path = work / "deadlines_proof.rs"
    path.write_text(splice(template, source))
    run = subprocess.run([args.verus, "--crate-type", "lib", "--no-cheating", str(path)],
                         capture_output=True, text=True)
    output = run.stdout + run.stderr
    result = re.search(r"verification results:: (\d+) verified, (\d+) errors", output)
    if run.returncode == 0 and result and result[2] == "0":
        require(int(result[1]) == EXPECTED_VERIFIED,
                f"Verus verified {result[1]} items, not the {EXPECTED_VERIFIED} the template holds")
        return True, f"Verus: {result[1]} verified, 0 errors"
    # A proof failure is a verification result with errors; anything else (a
    # type error, a missing tool) is not evidence about the proof.
    if result and int(result[2]) > 0:
        return False, output
    raise RuntimeError("Verus did not verify anything:\n" + output)


# Lean: translate the summary functions and prove they meet the contract.

def summary_items(source):
    """The top-level items the proof and the replay both read."""
    return (only(r"^pub enum Outcome \{\n.*?^\}$", source, "enum Outcome"),
            only(r"^pub struct Summary \{\n.*?^\}$", source, "struct Summary"),
            only(IMPL_SUMMARY, source, "impl Summary"))


def translate_summary(source):
    outcome, _, implementation = summary_items(source)
    source = outcome + "\n" + implementation + "\n"
    source = re.sub(r"(?m)//[^\n]*", "", source)
    source = re.sub(r"\s+", " ", source)
    outcome = re.search(r"pub enum Outcome \{([^}]+)\}", source)
    require(outcome and outcome[1].replace(",", " ").split() == VARIANTS,
            "Outcome changed: re-audit the contract")
    pipeline = re.search(
        r"impl Summary \{ pub fn from_results\(results: &\[MutantResult\]\) -> Self \{ (.*?) "
        r"Self \{ (.*?) \} \} ", source)
    require(pipeline, "Summary::from_results has a new shape")
    body, result = pipeline.groups()
    closure = ("let count = |outcome| { results .iter() .filter(|result| result.outcome == outcome)"
               " .count() }; ")
    body += " "
    require(body.startswith(closure), "the counting closure changed")
    bound, statements = set(), []
    for statement in body[len(closure):].split(";"):
        if not statement.strip():
            continue
        match = re.fullmatch(r"let ([a-z_]+) = (.+)", statement.strip())
        require(match, "unknown statement: " + statement)
        name, value = match.groups()
        require(name not in bound, "a binding repeats")
        counted = re.fullmatch(r"count\(Outcome::([A-Za-z]+)\)", value)
        if counted:
            require(counted[1] in VARIANTS, "unknown outcome")
            expression = f"count .{counted[1]} xs"
        else:
            expression = add(value, bound)
        bound.add(name)
        statements.append(f"  let {name} := {expression}")
    fields = {}
    for item in result.split(","):
        item = item.strip()
        if item:
            key, colon, value = item.partition(": ")
            require(key not in fields, "a field repeats")
            fields[key] = value if colon else key
    require(set(fields) == set(FIELDS) | {"total", "score_denominator", "score", "complete"},
            "the Summary fields changed")
    require(fields["total"] == "results.len()", "total changed")
    require(fields["score"] ==
            "(denominator > 0).then(|| 100.0 * detected as f64 / denominator as f64)",
            "the score changed")
    complete, equals, zero = fields["complete"].partition(" == ")
    require(equals and zero == "0", "complete changed")
    values = ", ".join(["xs.length"] + [add(fields[key], bound) for key in [*FIELDS, "score_denominator"]])
    summary = ("def sourceSummary (xs : List Outcome) : List Nat × Bool :=\n" + "\n".join(statements)
               + f"\n  ([{values}], ({add(complete, bound)}) == 0)\n")

    exit_code = re.search(
        r"pub fn exit_code\(&self\) -> u8 \{ if !self\.complete \{ ([0-9]+) \} else if "
        r"self\.survived \+ self\.no_coverage > 0 \{ ([0-9]+) \} else \{ ([0-9]+) \} \}", source)
    cacheable = re.search(
        r"pub fn cacheable\(&self\) -> bool \{ self\.complete && self\.timeout == ([0-9]+) \}", source)
    require(exit_code and cacheable, "exit_code or cacheable has a new shape")
    incomplete, survivors, success = exit_code.groups()
    return summary + f"""
def sourceExit (xs : List Outcome) : Nat :=
  let (fields, complete) := sourceSummary xs
  if !complete then {incomplete} else if fields[2]! + fields[3]! > 0 then {survivors} else {success}

def sourceCache (xs : List Outcome) : Bool :=
  let (fields, complete) := sourceSummary xs
  complete && fields[5]! == {cacheable[1]}

theorem source_summary_meets_contract (xs : List Outcome) :
    sourceSummary xs = contractSummary xs := by
  rfl

theorem source_exit_meets_contract (xs : List Outcome) : sourceExit xs = contractExit xs := by
  unfold sourceExit; rw [source_summary_meets_contract]; rfl

theorem source_cache_meets_contract (xs : List Outcome) : sourceCache xs = contractCache xs := by
  unfold sourceCache; rw [source_summary_meets_contract]; rfl

/-- What a caller sees, through the source's own functions. -/
theorem source_exit_zero_iff (xs : List Outcome) :
    sourceExit xs = 0 ↔ ∀ o ∈ xs, o.detected := by
  rw [source_exit_meets_contract]; exact exit_zero_iff xs

theorem source_exit_two_iff (xs : List Outcome) :
    sourceExit xs = 2 ↔ ∃ o ∈ xs, o.scored = false := by
  rw [source_exit_meets_contract]; exact exit_two_iff xs

theorem source_cache_iff (xs : List Outcome) :
    sourceCache xs = true ↔ ∀ o ∈ xs, o = .Killed ∨ o = .Survived ∨ o = .NoCoverage := by
  rw [source_cache_meets_contract]; exact cache_iff xs
"""


def add(expression, bound):
    names = expression.split(" + ")
    require(all(name in bound for name in names), "arithmetic the proof does not model: " + expression)
    return " + ".join(names)


# Replay: every mix of 0-2 mutants of each outcome, in Rust and in Lean.

CASES = 3 ** len(VARIANTS)


def lean_replay():
    return f"""
def mix (n : Nat) : List Outcome :=
  (List.range {len(VARIANTS)}).flatMap fun i =>
    List.replicate ((n / 3 ^ ({len(VARIANTS) - 1} - i)) % 3) (Outcome.all[i]!)

def main : IO Unit := do
  for n in [0:{CASES}] do
    let xs := mix n
    let (fields, complete) := sourceSummary xs
    IO.println s!"{{fields}} {{complete}} {{sourceExit xs}} {{sourceCache xs}} {{decide (fields[10]! > 0)}}"
"""


def rust_replay(source):
    outcome, summary, implementation = summary_items(source)
    kinds = ", ".join(f"Outcome::{name}" for name in VARIANTS)
    return f"""#![allow(dead_code)]
#[derive(Clone, Copy, PartialEq, Eq)]
{outcome}
pub struct MutantResult {{ outcome: Outcome }}
{summary}
{implementation}
fn main() {{
    let kinds = [{kinds}];
    for n in 0..{CASES}usize {{
        let mut results = Vec::new();
        for (i, outcome) in kinds.into_iter().enumerate() {{
            for _ in 0..(n / 3usize.pow({len(VARIANTS) - 1} - i as u32)) % 3 {{
                results.push(MutantResult {{ outcome }});
            }}
        }}
        let s = Summary::from_results(&results);
        let fields = [s.total, s.killed, s.survived, s.no_coverage, s.invalid, s.timeout,
            s.infrastructure_error, s.resource_exhausted, s.skipped, s.detected, s.score_denominator];
        println!("{{:?}} {{}} {{}} {{}} {{}}", fields, s.complete, s.exit_code(), s.cacheable(),
            s.score.is_some());
    }}
}}
"""


STANDARD_AXIOMS = {"propext", "Quot.sound", "Classical.choice"}


def lean(args, source, contract, work, replay=True):
    path = work / "SummaryProof.lean"
    text = contract + "\n" + translate_summary(source)
    theorems = re.findall(r"(?m)^theorem (\w+)", text)
    text += "".join(f"\n#print axioms {name}" for name in theorems) + "\n"
    path.write_text(text + (lean_replay() if replay else ""))
    # Warnings are errors, so a `sorry` fails the run.
    command = [args.lean, "-DwarningAsError=true"] + (["--run"] if replay else []) + [str(path)]
    run = subprocess.run(command, capture_output=True, text=True)
    if run.returncode == 0:
        printed = re.findall(r"^'(\w+)' (?:depends on axioms: \[([^\]]*)\]|does not depend on any axioms)",
                             run.stdout, re.M)
        if sorted(name for name, _ in printed) != sorted(theorems):
            raise RuntimeError("Lean did not report the axioms of every theorem:\n" + run.stdout)
        for name, axioms in printed:
            extra = {a.strip() for a in axioms.split(",") if a.strip()} - STANDARD_AXIOMS
            if extra:
                raise RuntimeError(f"{name} rests on {', '.join(sorted(extra))}")
        output = [line for line in run.stdout.splitlines() if not line.startswith("'")]
        return True, "\n".join(output) + "\n"
    output = run.stdout + run.stderr
    # A proof failure is an error inside a theorem about the source. An error
    # anywhere else (the contract, generated definitions, the replay) is not.
    lines = path.read_text().splitlines()
    errors = [int(n) for n in re.findall(r"SummaryProof\.lean:(\d+):\d+: error", output)]
    owners = {declaration(lines, n) for n in errors}
    if errors and all(owner.startswith("source_") for owner in owners):
        return False, output
    raise RuntimeError("Lean failed outside the source theorems:\n" + output)


def declaration(lines, number):
    for line in reversed(lines[:number]):
        match = re.match(r"theorem (\w+)", line)
        if match:
            return match[1]
        if re.match(r"(def|inductive|structure) ", line):
            return ""
    return ""


def replay(args, source, modeled, work):
    program, binary = work / "summary_replay.rs", work / "summary_replay"
    program.write_text(rust_replay(source))
    subprocess.run([args.rustc, "--edition=2024", "-o", str(binary), str(program)], check=True)
    native = subprocess.run([str(binary)], capture_output=True, text=True, check=True).stdout.splitlines()
    modeled = modeled.splitlines()
    if len(native) != CASES or len(modeled) != CASES:
        raise RuntimeError(f"replay printed {len(native)} Rust and {len(modeled)} Lean lines, not {CASES}")
    for n, (actual, expected) in enumerate(zip(native, modeled)):
        if actual != expected:
            return False, f"Rust and Lean disagree on mix {n}: {actual} vs {expected}"
    return True, f"replay: {CASES} mixes agree"


# Negative controls: each fault must make a proof fail.

DEADLINE_FAULTS = [
    ("hit limit multiplies without saturating", "hit_limit_for_lane",
     ".saturating_mul(HIT_LIMIT_FACTOR)", " * HIT_LIMIT_FACTOR"),
    ("hit limit ignores one override", "hit_limit_for_lane",
     "self.fixed_ms.is_some() || self.lane_cpu_constant_ms.is_none() {\n            return None;\n        }\n        Some(\n            baseline_hits",
     "self.fixed_ms.is_some() && self.lane_cpu_constant_ms.is_none() {\n            return None;\n        }\n        Some(\n            baseline_hits"),
    ("evaluation limit uses the hit floor", "evaluation_limit_for_lane",
     ".max(EVALUATION_LIMIT_FLOOR)", ".max(HIT_LIMIT_FLOOR)"),
    ("rerun extra subtracts the wrong way", "cold_extra_ms",
     "self.constant_ms.saturating_sub(self.lane_constant_ms)", "self.lane_constant_ms.saturating_sub(self.constant_ms)"),
    ("warm deadline ignores the default", "warm_ms", ".unwrap_or(WARM_TIMEOUT_MS)", ".unwrap_or(MAX_TIMEOUT_MS)"),
    ("hit limit factor of zero", "HIT_LIMIT_FACTOR",
     "pub const HIT_LIMIT_FACTOR: u64 = 100;", "pub const HIT_LIMIT_FACTOR: u64 = 0;"),
]
SUMMARY_FAULTS = [
    ("timeouts counted as kills", IMPL_SUMMARY, "let timeout = count(Outcome::Timeout);", "let timeout = count(Outcome::Killed);"),
    ("no coverage counted as detected", IMPL_SUMMARY, "let detected = killed + timeout;", "let detected = killed + no_coverage;"),
    ("survivors exit 0", IMPL_SUMMARY, "self.survived + self.no_coverage > 0 {\n            1\n        } else {\n            0",
     "self.survived + self.no_coverage > 0 {\n            0\n        } else {\n            0"),
    ("timeouts cached", IMPL_SUMMARY, "self.complete && self.timeout == 0", "self.complete && self.timeout == 1"),
]
CANARY = "\nverus! {\nproof fn canary() ensures false {}\n}\n"


def fault(text, target, old, new, label):
    """Plant `new` for `old`, which must occur once, inside the real `target` item."""
    item = only_match(target, text, label)
    at = text.find(old)
    require(text.count(old) == 1 and item.start() <= at < item.end(),
            f"negative control '{label}' no longer applies: update it")
    return text.replace(old, new)


def deadline_item(name):
    return const_pattern(name) if name.isupper() else fn_pattern(name)


def shape_controls(args, deadlines, core, template, contract, work):
    """Changes the check must refuse as a changed shape, not prove."""
    implementation = only(IMPL_SUMMARY, core, "impl Summary")
    spec = template[template.find("#[verus_spec"):template.find("    // splice: fn warm_ms")]
    cases = [
        ("a commented-out copy of the summary is what the proof reads",
         lambda: lean(args, core.replace(implementation, "/*\n" + implementation + "\n*/\n" + implementation, 1),
                      contract, work, replay=False)),
        ("the template drops a lemma",
         lambda: verus(args, deadlines, template.replace("proof fn hit_limit_promises(", "proof fn other(", 1), work)),
        ("the template drops a method's contract",
         lambda: verus(args, deadlines, template.replace(spec, "", 1), work)),
    ]
    failures = []
    for label, run in cases:
        try:
            run()
            refused = False
        except Unrecognized:
            refused = True
        failures += [] if refused else [label]
        print(f"  {'refused' if refused else 'ACCEPTED'}: {label}")
    return failures


def self_test(args, deadlines, core, template, contract, work):
    failures = []
    for label, target, old, new in DEADLINE_FAULTS:
        proved, _ = verus(args, fault(deadlines, deadline_item(target), old, new, label), template, work)
        failures += [label] if proved else []
        print(f"  {'SURVIVED' if proved else 'rejected'}: {label}")
    proved, _ = verus(args, deadlines, template + CANARY, work)
    failures += ["canary: Verus proved false"] if proved else []
    print(f"  {'SURVIVED' if proved else 'rejected'}: a proof of false")
    for label, target, old, new in SUMMARY_FAULTS:
        proved, _ = lean(args, fault(core, target, old, new, label), contract, work, replay=False)
        failures += [label] if proved else []
        print(f"  {'SURVIVED' if proved else 'rejected'}: {label}")
    proved, _ = lean(args, core, contract + "\ntheorem source_canary : False := by decide\n", work, replay=False)
    failures += ["canary: Lean proved false"] if proved else []
    print(f"  {'SURVIVED' if proved else 'rejected'}: Lean proof of false")
    return failures + shape_controls(args, deadlines, core, template, contract, work)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--verus", default="verus")
    parser.add_argument("--lean", default="lean")
    parser.add_argument("--rustc", default="rustc")
    parser.add_argument("--self-test", action="store_true", help="also require planted faults to fail")
    args = parser.parse_args()
    deadlines, core = DEADLINES.read_text(), CORE.read_text()
    template, contract = VERUS_TEMPLATE.read_text(), LEAN_CONTRACT.read_text()
    try:
        with tempfile.TemporaryDirectory() as work:
            work = Path(work)
            ok = True
            proved, report = verus(args, deadlines, template, work)
            print(report if proved else "Verus rejected the deadline helpers:\n" + report)
            ok &= proved
            proved, report = lean(args, core, contract, work)
            if proved:
                print("Lean: summary, exit code and cache meet the contract for every outcome list")
                proved, report = replay(args, core, report, work)
            print(report)
            ok &= proved
            if ok and args.self_test:
                print("Negative controls:")
                failures = self_test(args, deadlines, core, template, contract, work)
                if failures:
                    print("A planted fault passed the proofs: " + "; ".join(failures))
                    ok = False
    except Unrecognized as error:
        print(f"The source changed shape: {error}. Update verification/ to match.", file=sys.stderr)
        return 1
    except (RuntimeError, OSError, subprocess.CalledProcessError) as error:
        print(f"The check could not run, so it proved nothing: {error}", file=sys.stderr)
        return 1
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())
