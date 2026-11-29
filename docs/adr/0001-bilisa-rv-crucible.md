# ADR-0001: BilISA (RV32I-compatible) + Crucible + XL_GFX / XL_SYS

**Status:** Accepted · **Date:** 2026-11-28 · **Accepted:** 2026-11-28  
**Intent:** [`docs/intent/2026-11-28-bilisa-crucible.md`](../intent/2026-11-28-bilisa-crucible.md)  
**Follow-on:** [`docs/glossary/CRUCIBLE.md`](../glossary/CRUCIBLE.md) · [`docs/isa/bilisa-rv32i.md`](../isa/bilisa-rv32i.md)

## Context

SoftISA (6502-style ACC/PC) is the sealed-job body today. We want a fuller CPU ISA, inspired by RISC-V, plus (a) GPU/graphics-math and (b) systolic memory-compute extensions, all still gated by dispose→ratify. Neon branding wants a chamber name that feels TRON-*aesthetic* without Disney marks.

## Decision (proposed)

1. **Strategic ISA:** **BilISA** = **RV32I-compatible** base (research SoftISA path), not a clean-room fantasy ISA and not an in-place SoftISA megamorph.
2. **Extensions (non-standard, custom encoding space):**
   - **XL_GFX** — graphics/math (vecs, mats, packs; not a full GPU API).
   - **XL_SYS** — systolic tile/mem-compute pulses (TPU-*like* dataflow; not Google TPU IP).
3. **Isolation substrate:** Rename primary product term to **Crucible** (alias: blast chamber). Trust order remains **load → run → dispose → crucible_ratify → digest**.
4. **Legacy:** SoftISA + existing goldens stay the default sealed-job path until a BilISA crucible path has PARITY-class digests.
5. **Licensing posture:** Implement RV32I-compatible semantics freely; put customs in RISC-V **custom** opcode space; describe as “RISC-V–compatible research BilISA”; no RISC-V logo / no “official/ratified” claims unless membership + conformance later. *(Not legal advice.)*

## Alternatives considered

| Opt | Summary | Why not (now) |
|-----|---------|----------------|
| A | Grow SoftISA in-place with ext spaces | Won’t feel like a “full CPU”; ACC/u8 model fights vec/systolic |
| B | RV32I + XL_* ; SoftISA legacy | **Chosen (staged)** |
| C | Clean-break new ISA family | Highest rewrite; defer until BilISA proves chamber digests |

## Consequences

- Dual execution stories until SoftISA sunset; digests must be path-tagged.
- Tooling: eventual asm/objdump for BilISA; bilvis grows a BilISA mode later.
- Out predicates: ExactBytes for tiny demos; **Sha256Eq / LenLe** for GFX/SYS tensors.
- RTL sibling may eventually target BilISA — still out-of-tree.

## Defense

### Stability
- SoftISA goldens must not churn while BilISA is experimental.
- Custom ops only in reserved custom encoding → avoid claiming conflicting “standard” encodings.
- Crucible still requires dispose before ratify (no trust-on-halt).

### Critic
- “Just use SoftISA forever” — fails GPU/systolic narrative and RISC-V tooling gravity.
- “Call it RISC-V and ship logo” — trademark/membership risk; we won’t.
- “Implement full RV64GC + V + matrix tomorrow” — scope bomb; V1 is RV32I + sketched XL_*.

## Enforced by (when building)

- SoftISA `PARITY.md` / verify greps unchanged until explicit migration plan.
- BilISA docs must state custom-opcode allocation + “compatible, not certified.”
- Chamber/Crucible API keeps dispose-before-ratify in types/tests.

## Naming (proposed)

| Role | Name | Notes |
|------|------|-------|
| Isolation | **Crucible** | forge/seal digest; alias blast chamber |
| ISA family | **BilISA** | brand-first |
| Base | RV32I-compatible | research |
| Graphics math | **XL_GFX** | SoftWarp-class ops |
| Systolic | **XL_SYS** | SoftSystole / PulseArray-class ops |
