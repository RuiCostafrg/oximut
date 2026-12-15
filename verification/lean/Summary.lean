import Std
set_option autoImplicit false

structure Counts where
  killed : Nat
  survived : Nat
  noCoverage : Nat
  invalid : Nat
  timeout : Nat
  infrastructureError : Nat
  resourceExhausted : Nat
  skipped : Nat

def Counts.detected (c : Counts) : Nat := c.killed + c.timeout
def Counts.denominator (c : Counts) : Nat := c.detected + c.survived + c.noCoverage
def Counts.complete (c : Counts) : Bool :=
  c.invalid + c.infrastructureError + c.resourceExhausted + c.skipped == 0
def Counts.cacheable (c : Counts) : Bool := c.complete && c.timeout == 0
def Counts.exitCode (c : Counts) : Nat :=
  if !c.complete then 2 else if c.survived + c.noCoverage > 0 then 1 else 0
def Counts.report (c : Counts) : List Nat :=
  [c.detected, c.denominator, c.complete.toNat, c.cacheable.toNat, c.exitCode,
   (c.denominator != 0).toNat]

theorem detectedWithinDenominator (c : Counts) : c.detected ≤ c.denominator := by
  simp [Counts.denominator]
  omega

theorem zeroDenominatorNoScorableOutcomes (c : Counts) :
    c.denominator = 0 ↔
      c.killed = 0 ∧ c.timeout = 0 ∧ c.survived = 0 ∧ c.noCoverage = 0 := by
  simp [Counts.denominator, Counts.detected, and_assoc]

theorem cacheableIffNoExcludedOrTimeout (c : Counts) :
    c.cacheable = true ↔ c.invalid = 0 ∧ c.infrastructureError = 0 ∧
      c.resourceExhausted = 0 ∧ c.skipped = 0 ∧ c.timeout = 0 := by
  simp [Counts.cacheable, Counts.complete, and_assoc]

theorem exitZeroIffCompleteAndNoSurvivors (c : Counts) :
    c.exitCode = 0 ↔ c.complete = true ∧ c.survived = 0 ∧ c.noCoverage = 0 := by
  cases h : c.complete
  · simp [Counts.exitCode, h]
  · simp [Counts.exitCode, h]

theorem incompleteOverridesSurvivors (c : Counts) (h : c.complete = false) :
    c.exitCode = 2 := by simp [Counts.exitCode, h]
