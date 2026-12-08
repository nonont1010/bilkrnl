import Std.Tactic.BVDecide

/-!
# Phase 2A: Generalized BilISA Capability Lattice & `bilisa64/draft` Bounds

Formalizes and proves (with 0 `sorry`, 0 custom axioms):
1. **Multi-Dimensional Capability Lattice (`CapSet`)** covering V1 (`Compute`, `IoOutBounded`)
   plus BilISA extensions (`SysCompute`, `GfxCompute`, `AtomicAddC`, `maxTileVol`, `maxPulses`).
2. **Partial Order & Bounded Semilattice Laws** (reflexivity, transitivity, antisymmetry,
   greatest-lower-bound `meet`, least-upper-bound `join`, bottom `CapSet.none`).
3. **Order-Preserving Embedding of V1 `Cap`** (`cap.rs`: `None < Compute < IoOutBounded`).
4. **Unbounded Ratchet Trace Monotonicity**: across ANY sequence of enclave weaken/exec steps,
   capabilities only move downward (`c' ≤ c`) — no privilege escalation is ever possible.
5. **`bilisa64/draft` Descriptor & `elem_addr` Safety (`bv_decide` + `omega`)**:
   - 64-bit descriptor window `[d, d+12]` below `2^32` never wraps 64-bit arithmetic and never
     aliases under 32-bit arena truncation.
   - `tile.rs` `elem_addr base i stride` checked arithmetic matches exact `base + i * stride < 2^32`.
-/

namespace CapLattice

/-! ### 1. Generalized Capability Vector (`CapSet`) -/

structure CapSet where
  compute      : Bool
  ioOutBounded : Bool
  sysCompute   : Bool
  gfxCompute   : Bool
  atomicAddC   : Bool
  maxTileVol   : Nat
  maxPulses    : Nat
  deriving Repr, DecidableEq

/-- Well-formedness: extension and I/O capabilities require their parent capability. -/
def CapSet.wf (c : CapSet) : Prop :=
  (c.ioOutBounded = true → c.compute = true) ∧
  (c.sysCompute = true → c.compute = true) ∧
  (c.gfxCompute = true → c.compute = true) ∧
  (c.atomicAddC = true → c.sysCompute = true) ∧
  (c.sysCompute = false → c.maxTileVol = 0 ∧ c.maxPulses = 0)

def CapSet.none : CapSet :=
  { compute := false, ioOutBounded := false, sysCompute := false,
    gfxCompute := false, atomicAddC := false, maxTileVol := 0, maxPulses := 0 }

theorem capSet_none_wf : CapSet.none.wf := by
  simp [CapSet.wf, CapSet.none]

/-- Component-wise capability ordering `a ≤ b` ("`a` is weaker than or equal to `b`"). -/
def CapSet.le (a b : CapSet) : Prop :=
  (a.compute = true → b.compute = true) ∧
  (a.ioOutBounded = true → b.ioOutBounded = true) ∧
  (a.sysCompute = true → b.sysCompute = true) ∧
  (a.gfxCompute = true → b.gfxCompute = true) ∧
  (a.atomicAddC = true → b.atomicAddC = true) ∧
  a.maxTileVol ≤ b.maxTileVol ∧
  a.maxPulses ≤ b.maxPulses

instance : LE CapSet := ⟨CapSet.le⟩

/-- Greatest lower bound (meet / intersection of capabilities). -/
def CapSet.meet (a b : CapSet) : CapSet :=
  { compute      := a.compute && b.compute,
    ioOutBounded := a.ioOutBounded && b.ioOutBounded,
    sysCompute   := a.sysCompute && b.sysCompute,
    gfxCompute   := a.gfxCompute && b.gfxCompute,
    atomicAddC   := a.atomicAddC && b.atomicAddC,
    maxTileVol   := Nat.min a.maxTileVol b.maxTileVol,
    maxPulses    := Nat.min a.maxPulses b.maxPulses }

/-- Least upper bound (join / union of capabilities). -/
def CapSet.join (a b : CapSet) : CapSet :=
  { compute      := a.compute || b.compute,
    ioOutBounded := a.ioOutBounded || b.ioOutBounded,
    sysCompute   := a.sysCompute || b.sysCompute,
    gfxCompute   := a.gfxCompute || b.gfxCompute,
    atomicAddC   := a.atomicAddC || b.atomicAddC,
    maxTileVol   := Nat.max a.maxTileVol b.maxTileVol,
    maxPulses    := Nat.max a.maxPulses b.maxPulses }

/-! ### 2. Partial Order & Lattice Laws -/

theorem le_refl (a : CapSet) : a ≤ a := by
  refine ⟨id, id, id, id, id, Nat.le_refl _, Nat.le_refl _⟩

theorem le_trans {a b c : CapSet} (h1 : a ≤ b) (h2 : b ≤ c) : a ≤ c := by
  rcases h1 with ⟨c1, i1, s1, g1, a1, v1, p1⟩
  rcases h2 with ⟨c2, i2, s2, g2, a2, v2, p2⟩
  exact ⟨fun h => c2 (c1 h), fun h => i2 (i1 h), fun h => s2 (s1 h),
         fun h => g2 (g1 h), fun h => a2 (a1 h), Nat.le_trans v1 v2, Nat.le_trans p1 p2⟩

private theorem bool_antisymm {x y : Bool} (h1 : x = true → y = true) (h2 : y = true → x = true) :
    x = y := by
  cases x <;> cases y <;> simp_all

theorem le_antisymm {a b : CapSet} (h1 : a ≤ b) (h2 : b ≤ a) : a = b := by
  rcases a with ⟨ac, ai, as_, ag, aa, av, ap⟩
  rcases b with ⟨bc, bi, bs, bg, ba, bv, bp⟩
  rcases h1 with ⟨c1, i1, s1, g1, a1, v1, p1⟩
  rcases h2 with ⟨c2, i2, s2, g2, a2, v2, p2⟩
  have hc := bool_antisymm c1 c2
  have hi := bool_antisymm i1 i2
  have hs := bool_antisymm s1 s2
  have hg := bool_antisymm g1 g2
  have ha := bool_antisymm a1 a2
  have hv : av = bv := Nat.le_antisymm v1 v2
  have hp : ap = bp := Nat.le_antisymm p1 p2
  subst hc; subst hi; subst hs; subst hg; subst ha; subst hv; subst hp
  rfl

theorem bot_le (a : CapSet) : CapSet.none ≤ a := by
  refine ⟨by simp [CapSet.none], by simp [CapSet.none], by simp [CapSet.none],
          by simp [CapSet.none], by simp [CapSet.none], Nat.zero_le _, Nat.zero_le _⟩

theorem meet_le_left (a b : CapSet) : CapSet.meet a b ≤ a := by
  refine ⟨?_, ?_, ?_, ?_, ?_, Nat.min_le_left _ _, Nat.min_le_left _ _⟩
  all_goals intro h; simp only [CapSet.meet, Bool.and_eq_true] at h; exact h.1

theorem meet_le_right (a b : CapSet) : CapSet.meet a b ≤ b := by
  refine ⟨?_, ?_, ?_, ?_, ?_, Nat.min_le_right _ _, Nat.min_le_right _ _⟩
  all_goals intro h; simp only [CapSet.meet, Bool.and_eq_true] at h; exact h.2

theorem le_meet {x a b : CapSet} (h1 : x ≤ a) (h2 : x ≤ b) : x ≤ CapSet.meet a b := by
  rcases h1 with ⟨c1, i1, s1, g1, a1, v1, p1⟩
  rcases h2 with ⟨c2, i2, s2, g2, a2, v2, p2⟩
  refine ⟨?_, ?_, ?_, ?_, ?_, Nat.le_min.mpr ⟨v1, v2⟩, Nat.le_min.mpr ⟨p1, p2⟩⟩
  all_goals intro h; simp [CapSet.meet, *]

theorem le_join_left (a b : CapSet) : a ≤ CapSet.join a b := by
  refine ⟨?_, ?_, ?_, ?_, ?_, Nat.le_max_left _ _, Nat.le_max_left _ _⟩
  all_goals intro h; simp [CapSet.join, h]

theorem le_join_right (a b : CapSet) : b ≤ CapSet.join a b := by
  refine ⟨?_, ?_, ?_, ?_, ?_, Nat.le_max_right _ _, Nat.le_max_right _ _⟩
  all_goals intro h; simp [CapSet.join, h]

theorem join_le {x a b : CapSet} (h1 : a ≤ x) (h2 : b ≤ x) : CapSet.join a b ≤ x := by
  rcases h1 with ⟨c1, i1, s1, g1, a1, v1, p1⟩
  rcases h2 with ⟨c2, i2, s2, g2, a2, v2, p2⟩
  refine ⟨?_, ?_, ?_, ?_, ?_, Nat.max_le.mpr ⟨v1, v2⟩, Nat.max_le.mpr ⟨p1, p2⟩⟩
  all_goals
    intro h
    simp only [CapSet.join, Bool.or_eq_true] at h
    rcases h with h | h <;> first | exact c1 h | exact c2 h | exact i1 h | exact i2 h
                                   | exact s1 h | exact s2 h | exact g1 h | exact g2 h
                                   | exact a1 h | exact a2 h

/-- `meet` preserves capability well-formedness (`wf`). -/
theorem meet_wf {a b : CapSet} (ha : a.wf) (hb : b.wf) : (CapSet.meet a b).wf := by
  rcases ha with ⟨ai, as_, ag, aa, az⟩
  rcases hb with ⟨bi, bs, bg, ba, bz⟩
  refine ⟨?_, ?_, ?_, ?_, ?_⟩
  · intro h; simp only [CapSet.meet, Bool.and_eq_true] at h ⊢; exact ⟨ai h.1, bi h.2⟩
  · intro h; simp only [CapSet.meet, Bool.and_eq_true] at h ⊢; exact ⟨as_ h.1, bs h.2⟩
  · intro h; simp only [CapSet.meet, Bool.and_eq_true] at h ⊢; exact ⟨ag h.1, bg h.2⟩
  · intro h; simp only [CapSet.meet, Bool.and_eq_true] at h ⊢; exact ⟨aa h.1, ba h.2⟩
  · intro h
    simp only [CapSet.meet, Bool.and_eq_false_iff] at h
    rcases h with h | h
    · rcases az h with ⟨hv, hp⟩; simp [CapSet.meet, hv, hp]
    · rcases bz h with ⟨hv, hp⟩; simp [CapSet.meet, hv, hp]

/-! ### 3. Order-Preserving Embedding of V1 `Cap` (`cap.rs`) -/

inductive CapV1 where
  | none | compute | ioOutBounded
  deriving Repr, DecidableEq

def CapV1.rank : CapV1 → Nat
  | .none => 0 | .compute => 1 | .ioOutBounded => 2

def CapV1.embed : CapV1 → CapSet
  | .none         => CapSet.none
  | .compute      => { CapSet.none with compute := true }
  | .ioOutBounded => { CapSet.none with compute := true, ioOutBounded := true }

theorem capV1_embed_wf (c : CapV1) : c.embed.wf := by
  cases c <;> simp [CapV1.embed, CapSet.wf, CapSet.none]

theorem capV1_embed_order_iff (a b : CapV1) :
    a.rank ≤ b.rank ↔ a.embed ≤ b.embed := by
  cases a <;> cases b <;>
    exact ⟨fun hr => by
             simp only [CapV1.rank] at hr
             first
               | omega
               | (refine ⟨?_, ?_, ?_, ?_, ?_, ?_, ?_⟩ <;> simp [CapV1.embed, CapSet.none]),
           fun h => by
             rcases h with ⟨hc, hi, _, _, _, _, _⟩
             simp [CapV1.rank, CapV1.embed, CapSet.none] at hc hi ⊢⟩

/-! ### 4. Forward-Only Ratchet & Unbounded Trace Monotonicity -/

inductive RatchetStep : CapSet → CapSet → Prop where
  | weaken {c target : CapSet} (hwf : target.wf) (hle : target ≤ c) :
      RatchetStep c target
  | dispose (c : CapSet) :
      RatchetStep c CapSet.none
  | execPreserve (c : CapSet) :
      RatchetStep c c

inductive RatchetTrace : CapSet → CapSet → Prop where
  | refl (c : CapSet) : RatchetTrace c c
  | step {c1 c2 c3 : CapSet} :
      RatchetTrace c1 c2 → RatchetStep c2 c3 → RatchetTrace c1 c3

theorem ratchetStep_antitone {c1 c2 : CapSet} (h : RatchetStep c1 c2) : c2 ≤ c1 := by
  cases h with
  | weaken _ hle => exact hle
  | dispose => exact bot_le _
  | execPreserve => exact le_refl _

theorem ratchetStep_preserves_wf {c1 c2 : CapSet} (hwf : c1.wf) (h : RatchetStep c1 c2) :
    c2.wf := by
  cases h with
  | weaken hwf' _ => exact hwf'
  | dispose => exact capSet_none_wf
  | execPreserve => exact hwf

/-- **No-Escalation Theorem (Unbounded Traces)**:
    For ANY initial capability grant `c0` and ANY finite sequence of ratchet/execution steps
    reaching `c`, `c ≤ c0` and `c.wf` hold — no privilege bit or tile volume ceiling can ever grow. -/
theorem ratchet_trace_no_escalation {c0 c : CapSet}
    (hwf0 : c0.wf) (htrace : RatchetTrace c0 c) :
    c ≤ c0 ∧ c.wf := by
  induction htrace with
  | refl => exact ⟨le_refl _, hwf0⟩
  | step _ hstep ih =>
    exact ⟨le_trans (ratchetStep_antitone hstep) ih.1, ratchetStep_preserves_wf ih.2 hstep⟩

/-! ### 5. `bilisa64/draft` 64-Bit Descriptor Window & `elem_addr` Checked Bounds -/

/-- `read_words` (`tile.rs` line 90) loads 4 LE words at `d, d+4, d+8, d+12`.
    When `d + 12 < 2^32` (in `BitVec 64` with `d ≤ 2^32 - 16`), none of the 4 word addresses
    wrap 64-bit arithmetic or alias under 32-bit arena truncation. -/
theorem bilisa64_desc_window_no_wrap (d : BitVec 64)
    (hd : d ≤ BitVec.ofNat 64 (2 ^ 32 - 16)) (off : BitVec 64)
    (hoff : off = 0 ∨ off = 4 ∨ off = 8 ∨ off = 12) :
    d + off < BitVec.ofNat 64 (2 ^ 32) ∧
    ((d + off).truncate 32).zeroExtend 64 = d + off := by
  bv_decide

/-- Checked `elem_addr base i stride` (`tile.rs` lines 84–88) over `u32`:
    returns `some a` iff the exact mathematical offset `base + i * stride < 2^32`,
    and when `some a`, `a.toNat = base.toNat + i.toNat * stride.toNat`. -/
def checkedElemAddr (base i stride : BitVec 32) : Option (BitVec 32) :=
  let prod := i.toNat * stride.toNat
  if prod < 2 ^ 32 then
    let sum := base.toNat + prod
    if sum < 2 ^ 32 then some (BitVec.ofNat 32 sum) else none
  else
    none

theorem checkedElemAddr_exact (base i stride : BitVec 32) (a : BitVec 32)
    (h : checkedElemAddr base i stride = some a) :
    base.toNat + i.toNat * stride.toNat < 2 ^ 32 ∧
    a.toNat = base.toNat + i.toNat * stride.toNat := by
  unfold checkedElemAddr at h
  dsimp only at h
  split at h
  · split at h
    · injection h with ha
      subst ha
      constructor
      · assumption
      · simp [BitVec.toNat_ofNat, Nat.mod_eq_of_lt (by assumption : base.toNat + i.toNat * stride.toNat < 2 ^ 32)]
    · contradiction
  · contradiction

end CapLattice
