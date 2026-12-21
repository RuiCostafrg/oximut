/-
The contract of `Summary::from_results`, `Summary::exit_code` and
`Summary::cacheable` in crates/core/src/lib.rs, over any list of mutant outcomes.

verification/check.py appends a translation of those three functions, generated
from the source, proves that the translation equals this contract for every list,
and replays the compiled Rust against it.
-/
set_option autoImplicit false

inductive Outcome where
  | Killed | Survived | NoCoverage | Invalid | Timeout
  | InfrastructureError | ResourceExhausted | Skipped
  deriving DecidableEq, Inhabited, Repr

def Outcome.all : List Outcome :=
  [.Killed, .Survived, .NoCoverage, .Invalid, .Timeout,
   .InfrastructureError, .ResourceExhausted, .Skipped]

def count (o : Outcome) (xs : List Outcome) : Nat := xs.countP (fun x => decide (x = o))

/-- The tests caught it: killed, or hung the tests (as in StrykerJS). -/
def Outcome.detected : Outcome → Bool
  | .Killed | .Timeout => true
  | _ => false

/-- It counts towards the score: detected, survived or never covered. -/
def Outcome.scored : Outcome → Bool
  | .Killed | .Timeout | .Survived | .NoCoverage => true
  | _ => false

def detected (xs : List Outcome) : Nat := count .Killed xs + count .Timeout xs
def denominator (xs : List Outcome) : Nat :=
  detected xs + count .Survived xs + count .NoCoverage xs
def excluded (xs : List Outcome) : Nat :=
  count .Invalid xs + count .InfrastructureError xs +
    count .ResourceExhausted xs + count .Skipped xs

/-- Summary fields in declaration order: total, the eight outcomes, detected and
the score denominator; then whether the run is complete. -/
def contractSummary (xs : List Outcome) : List Nat × Bool :=
  ([xs.length, count .Killed xs, count .Survived xs, count .NoCoverage xs,
    count .Invalid xs, count .Timeout xs, count .InfrastructureError xs,
    count .ResourceExhausted xs, count .Skipped xs, detected xs, denominator xs],
   excluded xs == 0)

def contractExit (xs : List Outcome) : Nat :=
  if excluded xs != 0 then 2
  else if count .Survived xs + count .NoCoverage xs > 0 then 1 else 0

def contractCache (xs : List Outcome) : Bool :=
  excluded xs == 0 && count .Timeout xs == 0

theorem count_eq_zero (o : Outcome) (xs : List Outcome) :
    count o xs = 0 ↔ o ∉ xs := by
  simp only [count, List.countP_eq_zero, decide_eq_true_eq]
  exact ⟨fun h mem => h o mem rfl, fun h a mem eq => h (eq ▸ mem)⟩

/-- Every mutant lands in exactly one bucket: none is lost or counted twice. -/
theorem partition (xs : List Outcome) : denominator xs + excluded xs = xs.length := by
  induction xs with
  | nil => rfl
  | cons x xs ih =>
    cases x <;> simp [denominator, detected, excluded, count] at ih ⊢ <;> omega

theorem detected_le_denominator (xs : List Outcome) : detected xs ≤ denominator xs := by
  simp [denominator]; omega

theorem excluded_eq_zero (xs : List Outcome) :
    excluded xs = 0 ↔ ∀ o ∈ xs, o.scored := by
  constructor
  · intro h o mem
    simp only [excluded] at h
    have h1 : count .Invalid xs = 0 := by omega
    have h2 : count .InfrastructureError xs = 0 := by omega
    have h3 : count .ResourceExhausted xs = 0 := by omega
    have h4 : count .Skipped xs = 0 := by omega
    cases o <;> simp [Outcome.scored]
    all_goals first
      | exact absurd mem ((count_eq_zero _ _).mp h1)
      | exact absurd mem ((count_eq_zero _ _).mp h2)
      | exact absurd mem ((count_eq_zero _ _).mp h3)
      | exact absurd mem ((count_eq_zero _ _).mp h4)
  · intro h
    have no (o : Outcome) (bad : o.scored = false) : count o xs = 0 :=
      (count_eq_zero o xs).mpr fun mem => by simp [h o mem] at bad
    simp [excluded, no .Invalid rfl, no .InfrastructureError rfl,
      no .ResourceExhausted rfl, no .Skipped rfl]

/-- Exit 0 exactly when every mutant was detected. -/
theorem exit_zero_iff (xs : List Outcome) :
    contractExit xs = 0 ↔ ∀ o ∈ xs, o.detected := by
  have scored := excluded_eq_zero xs
  constructor
  · intro h o mem
    unfold contractExit at h
    split at h
    · contradiction
    · split at h
      · contradiction
      · rename_i complete quiet
        have hs : count .Survived xs = 0 := by omega
        have hn : count .NoCoverage xs = 0 := by omega
        have := scored.mp (by simpa using complete) o mem
        cases o <;> simp_all [Outcome.scored, Outcome.detected, count_eq_zero]
  · intro h
    have all : ∀ o ∈ xs, o.scored := fun o mem => by
      have := h o mem; cases o <;> simp_all [Outcome.scored, Outcome.detected]
    have none (o : Outcome) (bad : o.detected = false) : count o xs = 0 :=
      (count_eq_zero o xs).mpr fun mem => by simp [h o mem] at bad
    simp [contractExit, scored.mpr all, none .Survived rfl, none .NoCoverage rfl]

/-- Exit 2 exactly when some mutant could not be scored. -/
theorem exit_two_iff (xs : List Outcome) :
    contractExit xs = 2 ↔ ∃ o ∈ xs, o.scored = false := by
  have scored := excluded_eq_zero xs
  constructor
  · intro h
    unfold contractExit at h
    split at h
    · rename_i incomplete
      have : ¬ ∀ o ∈ xs, o.scored := fun all => by simp [scored.mpr all] at incomplete
      simpa using this
    · split at h <;> contradiction
  · rintro ⟨o, mem, bad⟩
    have : excluded xs ≠ 0 := fun zero => by simp [scored.mp zero o mem] at bad
    simp [contractExit, this]

/-- Cached exactly when every mutant was killed, survived or uncovered: an
incomplete run or a timeout, which depends on the machine, is never reused. -/
theorem cache_iff (xs : List Outcome) :
    contractCache xs = true ↔
      ∀ o ∈ xs, o = .Killed ∨ o = .Survived ∨ o = .NoCoverage := by
  rw [contractCache, Bool.and_eq_true, beq_iff_eq, beq_iff_eq, excluded_eq_zero,
    count_eq_zero]
  constructor
  · rintro ⟨all, timeout⟩ o mem
    have := all o mem
    cases o <;> simp_all [Outcome.scored]
  · intro h
    refine ⟨fun o mem => ?_, fun mem => ?_⟩
    · rcases h o mem with rfl | rfl | rfl <;> rfl
    · simpa using h _ mem
