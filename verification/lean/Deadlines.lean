import Std
set_option autoImplicit false

def hitLimit (fixed hasCpu : Bool) (hits factor floor cap : Nat) : Option Nat :=
  if fixed || !hasCpu then none else some (max (min cap (hits * factor)) floor)

theorem explicit_deadline_no_hit_limit (hasCpu : Bool) (hits factor floor cap : Nat) :
    hitLimit true hasCpu hits factor floor cap = none := rfl
theorem no_cpu_budget_no_hit_limit (fixed : Bool) (hits factor floor cap : Nat) :
    hitLimit fixed false hits factor floor cap = none := by cases fixed <;> rfl
theorem hit_limit_floor (hits factor floor cap : Nat) :
    floor ≤ max (min cap (hits * factor)) floor := Nat.le_max_right _ _
theorem hit_limit_cap (hits factor floor cap : Nat) (bounded : floor ≤ cap) :
    max (min cap (hits * factor)) floor ≤ cap :=
  Nat.max_le.mpr ⟨Nat.min_le_left _ _, bounded⟩
theorem hit_limit_monotone (x y factor floor cap : Nat) (h : x ≤ y) :
    max (min cap (x * factor)) floor ≤ max (min cap (y * factor)) floor :=
  by
    have hm := Nat.mul_le_mul_right factor h
    omega
