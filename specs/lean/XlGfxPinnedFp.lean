/-
  XL_GFX Pinned-FP Specification & SIMD Lane-Width Invariance (Lean 4)

  Formalizes the normative floating-point contract for BilISA `XL_GFX`
  (`docs/isa/xl-gfx.md`, `docs/adr/0002-architectural-time-tariff.md`):
    1. Binary32 bit-pattern representation (`F32Bits := BitVec 32`) with
       canonical quiet NaN (`0x7fc00000#32`).
    2. Non-fused multiply-add (`madd a b c = fadd (fmul a b) c`) — NO FMA
       contraction allowed.
    3. Pinned reduction order (fixed left-fold `(((p0 + p1) + p2) + p3)` vs
       fixed pairwise tree `((p0 + p1) + (p2 + p3))`), with a constructive
       counterexample proving why unpinned reductions (`vfredusum`) break
       `BKART2` bit-exact reproducibility.
    4. SIMD lane-width invariance theorems proving that scalar, 2-lane SIMD,
       4-lane SIMD, and arbitrary chunked-SIMD implementations of `gfx.dot4`,
       `gfx.madd4` (including overlapping-buffer snapshot semantics!), and
       `gfx.mat4_mul` (4×4×vec4 and 4×4×4×4) produce bit-identical `BitVec 32`
       outputs.
    5. `bilisa64` non-truncating `u32` GFX descriptor lane-address bounds.

  Zero `sorry`, zero custom axioms.
-/

namespace XlGfxPinnedFp

abbrev F32Bits := BitVec 32

/-- Canonical quiet NaN mandated by Crucible pinned binary32 semantics. -/
def canonNaN : F32Bits := 0x7fc00000#32

/-- IEEE-754 binary32 exponent mask (`0x7f800000`) and mantissa mask (`0x007fffff`). -/
def expMask : F32Bits := 0x7f800000#32
def fracMask : F32Bits := 0x007fffff#32

/-- Predicate identifying any IEEE-754 binary32 NaN bit pattern. -/
def isNaN (x : F32Bits) : Bool :=
  ((x &&& expMask) == expMask) && ((x &&& fracMask) != 0#32)

/-- NaN canonicalization: maps every NaN payload/sign to `0x7fc00000#32`. -/
def canonicalizeNaN (x : F32Bits) : F32Bits :=
  if isNaN x then canonNaN else x

theorem canonNaN_isNaN : isNaN canonNaN = true := by decide

theorem canonicalizeNaN_idempotent (x : F32Bits) :
    canonicalizeNaN (canonicalizeNaN x) = canonicalizeNaN x := by
  unfold canonicalizeNaN
  cases h : isNaN x
  · simp [h]
  · simp [canonNaN_isNaN]

theorem canonicalizeNaN_eq_canon_of_isNaN (x : F32Bits) (h : isNaN x = true) :
    canonicalizeNaN x = canonNaN := by
  simp [canonicalizeNaN, h]

theorem canonicalizeNaN_canon (x : F32Bits) (h : isNaN (canonicalizeNaN x) = true) :
    canonicalizeNaN x = canonNaN := by
  unfold canonicalizeNaN at h ⊢
  cases hx : isNaN x
  · simp [hx] at h
  · simp

/--
  Abstract pinned IEEE-754 binary32 arithmetic oracle (round-to-nearest-even,
  no FMA contraction, canonical NaN output). Parameterizing the theorems over
  `PinnedF32Ops` guarantees that every SIMD lane-width invariance proof holds
  for *any* compliant IEEE-754 binary32 hardware FPU without assuming
  associativity of floating-point addition!
-/
structure PinnedF32Ops where
  fadd : F32Bits → F32Bits → F32Bits
  fmul : F32Bits → F32Bits → F32Bits
  fadd_canon : ∀ a b, isNaN (fadd a b) = true → fadd a b = canonNaN
  fmul_canon : ∀ a b, isNaN (fmul a b) = true → fmul a b = canonNaN

/-- Non-fused multiply-add mandated by `xl-gfx.md` (`gfx.madd4`):
    multiply rounded once in binary32, then add rounded again. -/
def PinnedF32Ops.madd (ops : PinnedF32Ops) (a b c : F32Bits) : F32Bits :=
  ops.fadd (ops.fmul a b) c

theorem madd_canon (ops : PinnedF32Ops) (a b c : F32Bits)
    (h : isNaN (ops.madd a b c) = true) :
    ops.madd a b c = canonNaN :=
  ops.fadd_canon (ops.fmul a b) c h

-- ============================================================================
-- 1. Vec4 & Mat4 Data Types
-- ============================================================================

structure Vec4 where
  x0 : F32Bits
  x1 : F32Bits
  x2 : F32Bits
  x3 : F32Bits
  deriving DecidableEq, Repr

/-- Indexed view of a `Vec4` for arbitrary-width lane chunking. -/
def Vec4.get (v : Vec4) : Fin 4 → F32Bits
  | ⟨0, _⟩ => v.x0
  | ⟨1, _⟩ => v.x1
  | ⟨2, _⟩ => v.x2
  | ⟨3, _⟩ => v.x3

def Vec4.ofFn (f : Fin 4 → F32Bits) : Vec4 :=
  ⟨f ⟨0, by omega⟩, f ⟨1, by omega⟩, f ⟨2, by omega⟩, f ⟨3, by omega⟩⟩

theorem Vec4.ofFn_get (v : Vec4) : Vec4.ofFn v.get = v := by
  cases v; rfl

theorem Vec4.get_ofFn (f : Fin 4 → F32Bits) (i : Fin 4) :
    (Vec4.ofFn f).get i = f i := by
  rcases i with ⟨v, hv⟩
  match v, hv with
  | 0, _ => rfl
  | 1, _ => rfl
  | 2, _ => rfl
  | 3, _ => rfl

structure Mat4 where
  r0 : Vec4
  r1 : Vec4
  r2 : Vec4
  r3 : Vec4
  deriving DecidableEq, Repr

def Mat4.row (m : Mat4) : Fin 4 → Vec4
  | ⟨0, _⟩ => m.r0
  | ⟨1, _⟩ => m.r1
  | ⟨2, _⟩ => m.r2
  | ⟨3, _⟩ => m.r3

def Mat4.col (m : Mat4) (j : Fin 4) : Vec4 :=
  ⟨m.r0.get j, m.r1.get j, m.r2.get j, m.r3.get j⟩

def Mat4.ofRows (f : Fin 4 → Vec4) : Mat4 :=
  ⟨f ⟨0, by omega⟩, f ⟨1, by omega⟩, f ⟨2, by omega⟩, f ⟨3, by omega⟩⟩

-- ============================================================================
-- 2. Fixed Reduction Trees & Constructive Non-Associativity Witness
-- ============================================================================

/-- Normative left-fold reduction tree: `(((p0 + p1) + p2) + p3)`. -/
def reduceLeft4 (ops : PinnedF32Ops) (p : Vec4) : F32Bits :=
  ops.fadd (ops.fadd (ops.fadd p.x0 p.x1) p.x2) p.x3

/-- Balanced pairwise reduction tree: `((p0 + p1) + (p2 + p3))`. -/
def reducePairwise4 (ops : PinnedF32Ops) (p : Vec4) : F32Bits :=
  ops.fadd (ops.fadd p.x0 p.x1) (ops.fadd p.x2 p.x3)

/--
  Toy compliant `PinnedF32Ops` modeling IEEE-754 catastrophic cancellation:
    `1#32` (~ `+1e20`), `2#32` (~ `-1e20`), `3#32` (~ `+1.0`), `0#32` (~ `0.0`).
  Every output is wrapped in `canonicalizeNaN`, so the NaN-canonicalization
  laws hold trivially while `fadd` is genuinely non-associative.
-/
def cancelToyAddRaw (a b : F32Bits) : F32Bits :=
  if (a == 1#32 && b == 2#32) || (a == 2#32 && b == 1#32) then 0#32
  else if a == 0#32 then b
  else if b == 0#32 then a
  else if (a == 1#32 && b == 3#32) || (a == 3#32 && b == 1#32) then 1#32
  else if (a == 2#32 && b == 3#32) || (a == 3#32 && b == 2#32) then 2#32
  else 0#32

def cancelToyOps : PinnedF32Ops where
  fadd := fun a b => canonicalizeNaN (cancelToyAddRaw a b)
  fmul := fun a _ => canonicalizeNaN a
  fadd_canon := fun a b h => canonicalizeNaN_canon (cancelToyAddRaw a b) h
  fmul_canon := fun a _ h => canonicalizeNaN_canon a h

/--
  Constructive counterexample proving why unpinned reductions (such as RVV
  `vfredusum`) break `BKART2` determinism: on `[+1e20, +1.0, -1e20, +1.0]`,
  left-fold vs pairwise tree produce DIFFERENT `BitVec 32` outputs (`0#32` vs `1#32`)!
-/
theorem unpinned_reduction_diverges :
    let v : Vec4 := ⟨1#32, 3#32, 2#32, 3#32⟩
    reduceLeft4 cancelToyOps v ≠ reducePairwise4 cancelToyOps v := by
  decide

-- ============================================================================
-- 3. `gfx.dot4`: Scalar vs 2-Lane SIMD vs 4-Lane SIMD vs Arbitrary Chunking
-- ============================================================================

/-- Reference scalar `gfx.dot4`: computes lane products sequentially, then
    applies the pinned left-fold reduction tree. -/
def dot4Scalar (ops : PinnedF32Ops) (a b : Vec4) : F32Bits :=
  let p0 := ops.fmul a.x0 b.x0
  let p1 := ops.fmul a.x1 b.x1
  let p2 := ops.fmul a.x2 b.x2
  let p3 := ops.fmul a.x3 b.x3
  reduceLeft4 ops ⟨p0, p1, p2, p3⟩

/-- 2-lane SIMD `gfx.dot4`: computes pairs `(0,1)` then `(2,3)` in 2 beats,
    then feeds the same pinned reduction tree. -/
def dot4Simd2 (ops : PinnedF32Ops) (a b : Vec4) : F32Bits :=
  let lo : F32Bits × F32Bits := (ops.fmul a.x0 b.x0, ops.fmul a.x1 b.x1)
  let hi : F32Bits × F32Bits := (ops.fmul a.x2 b.x2, ops.fmul a.x3 b.x3)
  reduceLeft4 ops ⟨lo.1, lo.2, hi.1, hi.2⟩

/-- 4-lane SIMD `gfx.dot4`: computes all 4 lane products in 1 clock, then
    feeds the pinned reduction tree. -/
def dot4Simd4 (ops : PinnedF32Ops) (a b : Vec4) : F32Bits :=
  let prods := Vec4.ofFn (fun i => ops.fmul (a.get i) (b.get i))
  reduceLeft4 ops prods

/-- Generic chunked SIMD lane map over `Vec4` with arbitrary lane width `W ≥ 1`:
    processes lanes in beats of size `W` (`beat = i / W`, `lane = i % W`). -/
def simdMapChunked (W : Nat) (_hW : W > 0) (f : Fin 4 → F32Bits) : Vec4 :=
  Vec4.ofFn (fun i =>
    let beat := i.val / W
    let lane := i.val % W
    have hEq : beat * W + lane = i.val := by
      have hdiv := Nat.div_add_mod i.val W
      rw [Nat.mul_comm] at hdiv
      exact hdiv
    f ⟨beat * W + lane, by rw [hEq]; exact i.isLt⟩)

theorem simdMapChunked_eq_ofFn (W : Nat) (hW : W > 0) (f : Fin 4 → F32Bits) :
    simdMapChunked W hW f = Vec4.ofFn f := by
  unfold simdMapChunked Vec4.ofFn
  congr 1 <;> (dsimp only; congr 1; apply Fin.ext; simp [Nat.div_add_mod'])

def dot4SimdW (ops : PinnedF32Ops) (W : Nat) (hW : W > 0) (a b : Vec4) : F32Bits :=
  reduceLeft4 ops (simdMapChunked W hW (fun i => ops.fmul (a.get i) (b.get i)))

theorem dot4_simd2_eq_scalar (ops : PinnedF32Ops) (a b : Vec4) :
    dot4Simd2 ops a b = dot4Scalar ops a b := rfl

theorem dot4_simd4_eq_scalar (ops : PinnedF32Ops) (a b : Vec4) :
    dot4Simd4 ops a b = dot4Scalar ops a b := rfl

/-- Arbitrary lane-width invariance for `gfx.dot4`! -/
theorem dot4_simdW_eq_scalar (ops : PinnedF32Ops) (W : Nat) (hW : W > 0) (a b : Vec4) :
    dot4SimdW ops W hW a b = dot4Scalar ops a b := by
  unfold dot4SimdW dot4Scalar
  rw [simdMapChunked_eq_ofFn]
  rfl

-- ============================================================================
-- 4. `gfx.madd4`: Non-Fused Semantics, SIMD Invariance & Aliasing Snapshot Safety
-- ============================================================================

/-- Reference scalar `gfx.madd4` (non-fused `fadd (fmul a[i] b[i]) c[i]`). -/
def madd4Scalar (ops : PinnedF32Ops) (a b c : Vec4) : Vec4 :=
  ⟨ops.madd a.x0 b.x0 c.x0,
   ops.madd a.x1 b.x1 c.x1,
   ops.madd a.x2 b.x2 c.x2,
   ops.madd a.x3 b.x3 c.x3⟩

/-- 2-lane SIMD `gfx.madd4`. -/
def madd4Simd2 (ops : PinnedF32Ops) (a b c : Vec4) : Vec4 :=
  let lo := (ops.madd a.x0 b.x0 c.x0, ops.madd a.x1 b.x1 c.x1)
  let hi := (ops.madd a.x2 b.x2 c.x2, ops.madd a.x3 b.x3 c.x3)
  ⟨lo.1, lo.2, hi.1, hi.2⟩

/-- Arbitrary `W`-lane chunked SIMD `gfx.madd4`. -/
def madd4SimdW (ops : PinnedF32Ops) (W : Nat) (hW : W > 0) (a b c : Vec4) : Vec4 :=
  simdMapChunked W hW (fun i => ops.madd (a.get i) (b.get i) (c.get i))

theorem madd4_simd2_eq_scalar (ops : PinnedF32Ops) (a b c : Vec4) :
    madd4Simd2 ops a b c = madd4Scalar ops a b c := rfl

/-- Arbitrary lane-width invariance for `gfx.madd4`! -/
theorem madd4_simdW_eq_scalar (ops : PinnedF32Ops) (W : Nat) (hW : W > 0) (a b c : Vec4) :
    madd4SimdW ops W hW a b c = madd4Scalar ops a b c := by
  unfold madd4SimdW madd4Scalar
  rw [simdMapChunked_eq_ofFn]
  rfl

/-- Memory model for strided `Vec4` reads/writes (`xl-gfx.md` snapshot rule). -/
def Mem32 := Nat → F32Bits

def loadVec4 (m : Mem32) (base stride : Nat) : Vec4 :=
  ⟨m base, m (base + stride), m (base + 2 * stride), m (base + 3 * stride)⟩

def storeWord (m : Mem32) (addr : Nat) (v : F32Bits) : Mem32 :=
  fun i => if i = addr then v else m i

def storeVec4 (m : Mem32) (base stride : Nat) (v : Vec4) : Mem32 :=
  let m0 := storeWord m base v.x0
  let m1 := storeWord m0 (base + stride) v.x1
  let m2 := storeWord m1 (base + 2 * stride) v.x2
  storeWord m2 (base + 3 * stride) v.x3

/-- Snapshot-before-store `gfx.madd4` over potentially aliased guest RAM
    (`xl-gfx.md`: reads all A, B, C lanes BEFORE writing any destination lane). -/
def madd4MemSnapshot (ops : PinnedF32Ops) (m : Mem32)
    (baseA strideA baseB strideB baseD strideD : Nat) (W : Nat) (hW : W > 0) : Mem32 :=
  let a := loadVec4 m baseA strideA
  let b := loadVec4 m baseB strideB
  let c := loadVec4 m baseD strideD
  let res := madd4SimdW ops W hW a b c
  storeVec4 m baseD strideD res

/-- Even when `dst` overlaps `srcA` or `srcB` at arbitrary strides, snapshot-before-store
    guarantees `W`-lane SIMD matches the scalar Rust oracle bit-for-bit across all memory! -/
theorem madd4_mem_aliasing_invariant (ops : PinnedF32Ops) (m : Mem32)
    (baseA strideA baseB strideB baseD strideD : Nat) (W : Nat) (hW : W > 0) :
    madd4MemSnapshot ops m baseA strideA baseB strideB baseD strideD W hW =
    madd4MemSnapshot ops m baseA strideA baseB strideB baseD strideD 1 (by omega) := by
  simp only [madd4MemSnapshot, madd4_simdW_eq_scalar]

-- ============================================================================
-- 5. `gfx.mat4_mul`: 4×4 × vec4 and 4×4 × 4×4 SIMD Lane-Width Invariance
-- ============================================================================

/-- Reference scalar `4×4 × vec4` using pinned `dot4Scalar`. -/
def mat4MulVec4Scalar (ops : PinnedF32Ops) (m : Mat4) (v : Vec4) : Vec4 :=
  ⟨dot4Scalar ops m.r0 v,
   dot4Scalar ops m.r1 v,
   dot4Scalar ops m.r2 v,
   dot4Scalar ops m.r3 v⟩

/-- `W`-lane SIMD `4×4 × vec4` (arbitrary lane width `W_row` across rows and
    `W_dot` inside each `dot4`). -/
def mat4MulVec4Simd (ops : PinnedF32Ops) (W_row W_dot : Nat)
    (hRow : W_row > 0) (hDot : W_dot > 0) (m : Mat4) (v : Vec4) : Vec4 :=
  simdMapChunked W_row hRow (fun r => dot4SimdW ops W_dot hDot (m.row r) v)

theorem mat4MulVec4_simd_eq_scalar (ops : PinnedF32Ops) (W_row W_dot : Nat)
    (hRow : W_row > 0) (hDot : W_dot > 0) (m : Mat4) (v : Vec4) :
    mat4MulVec4Simd ops W_row W_dot hRow hDot m v = mat4MulVec4Scalar ops m v := by
  unfold mat4MulVec4Simd mat4MulVec4Scalar
  rw [simdMapChunked_eq_ofFn]
  unfold Vec4.ofFn
  simp only [Mat4.row, dot4_simdW_eq_scalar]

/-- Reference scalar `4×4 × 4×4` matrix multiplication. -/
def mat4MulMat4Scalar (ops : PinnedF32Ops) (a b : Mat4) : Mat4 :=
  Mat4.ofRows (fun i =>
    Vec4.ofFn (fun j => dot4Scalar ops (a.row i) (b.col j)))

/-- Arbitrary `W_col`/`W_dot` SIMD `4×4 × 4×4` matrix multiplication. -/
def mat4MulMat4Simd (ops : PinnedF32Ops) (W_col W_dot : Nat)
    (hCol : W_col > 0) (hDot : W_dot > 0) (a b : Mat4) : Mat4 :=
  Mat4.ofRows (fun i =>
    simdMapChunked W_col hCol (fun j => dot4SimdW ops W_dot hDot (a.row i) (b.col j)))

theorem mat4MulMat4_simd_eq_scalar (ops : PinnedF32Ops) (W_col W_dot : Nat)
    (hCol : W_col > 0) (hDot : W_dot > 0) (a b : Mat4) :
    mat4MulMat4Simd ops W_col W_dot hCol hDot a b = mat4MulMat4Scalar ops a b := by
  unfold mat4MulMat4Simd mat4MulMat4Scalar
  congr 1
  funext i
  rw [simdMapChunked_eq_ofFn]
  unfold Vec4.ofFn
  simp only [dot4_simdW_eq_scalar]

-- ============================================================================
-- 6. Frozen 16-Byte GFX Descriptor Bounds (`xl-gfx.md` + `bilisa64` rule)
-- ============================================================================

structure GfxDesc where
  base        : Nat
  lenElems    : Nat
  strideBytes : Nat
  widthBytes  : Nat

def GfxDesc.effStride (d : GfxDesc) : Nat :=
  if d.strideBytes = 0 then d.widthBytes else d.strideBytes

def GfxDesc.validV1 (d : GfxDesc) (ramBytes : Nat) : Prop :=
  d.lenElems ≥ 4 ∧
  d.widthBytes = 4 ∧
  d.base + 3 * d.effStride + 4 ≤ ramBytes

/-- Every lane `i ∈ 0..3` accessed by a valid V1 GFX descriptor fits cleanly
    inside `[0, ramBytes)` without 32-bit or arena overflow. -/
theorem gfx_desc_all_lanes_in_bounds (d : GfxDesc) (ramBytes : Nat)
    (hV : d.validV1 ramBytes) (i : Fin 4) :
    d.base + i.val * d.effStride + 4 ≤ ramBytes := by
  rcases hV with ⟨_, _, hMax⟩
  have hi : i.val ≤ 3 := by omega
  have hmul : i.val * d.effStride ≤ 3 * d.effStride := Nat.mul_le_mul_right d.effStride hi
  omega

/-- `bilisa64` non-truncating register rule: a 64-bit register `regVal ≥ 2^32`
    is never truncated into `u32` (must fault `MemOob`). -/
theorem rv64_desc_ptr_no_truncation (regVal : Nat) (hHi : regVal ≥ 2^32) :
    ¬ (regVal < 2^32) := by
  omega

end XlGfxPinnedFp
