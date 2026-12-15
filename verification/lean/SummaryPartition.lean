import Std
set_option autoImplicit false

inductive Outcome where
  | Killed | Survived | NoCoverage | Invalid | Timeout
  | InfrastructureError | ResourceExhausted | Skipped
  deriving BEq, DecidableEq

def count (o : Outcome) (xs : List Outcome) : Nat := xs.countP (fun x => decide (x = o))
def detected (xs : List Outcome) : Nat := count .Killed xs + count .Timeout xs
def denominator (xs : List Outcome) : Nat := detected xs + count .Survived xs + count .NoCoverage xs
def excluded (xs : List Outcome) : Nat :=
  count .Invalid xs + count .InfrastructureError xs + count .ResourceExhausted xs + count .Skipped xs

theorem allOutcomesPartition (xs : List Outcome) :
    denominator xs + excluded xs = xs.length := by
  induction xs with
  | nil => rfl
  | cons x xs ih =>
    cases x <;> simp [denominator, detected, excluded, count] at ih ⊢ <;> omega

theorem denominatorNeverExceedsInput (xs : List Outcome) : denominator xs ≤ xs.length := by
  have h := allOutcomesPartition xs
  omega

theorem detectedNeverExceedsInput (xs : List Outcome) : detected xs ≤ xs.length := by
  have h := denominatorNeverExceedsInput xs
  unfold denominator at h
  omega

theorem excludedNeverExceedsInput (xs : List Outcome) : excluded xs ≤ xs.length := by
  have h := allOutcomesPartition xs
  omega
