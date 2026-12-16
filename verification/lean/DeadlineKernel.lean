import Std
set_option autoImplicit false

abbrev U64 := Fin (2^64)
def cap : Nat := 2^64 - 1
def saturatingMul (a b : Nat) : Nat := min (a*b) cap
def wrappingMul (a b : Nat) : Nat := (a*b) % (2^64)
def saturatingSub (a b : Nat) : Nat := a-b

structure Inputs where
  fixedMs : Option U64
  laneCpuConstantMs : Option U64
  baselineHits : U64
  constantMs : U64
  laneConstantMs : U64

def expectedWarm (x : Inputs) : Nat :=
  match x.fixedMs with
  | none => 30000
  | some n => n.val

def expectedHit (x : Inputs) : Option Nat :=
  match x.fixedMs, x.laneCpuConstantMs with
  | none, some _ =>
      let h := x.baselineHits.val
      if h < 1000 then some 100000
      else if h > 184467440737095516 then some cap
      else some (h * 100)
  | _, _ => none

def expectedColdExtra (x : Inputs) : Nat :=
  match x.fixedMs with
  | some _ => 0
  | none => if x.constantMs.val < x.laneConstantMs.val then 0
            else x.constantMs.val - x.laneConstantMs.val
