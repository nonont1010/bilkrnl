# Intent: BilISA + Crucible (RV-shaped ISA, GPU & systolic XL, chamber rename)

**Problem / who it's for:** SoftISA is too small for a “real” CPU + graphics math + systolic mem-compute story; blast-chamber isolation should still gate all untrusted compute; neon brand wants a chamber name that feels grid/cyber without Disney TRON marks.

**Outcome & success criteria:** Accepted ADR + roadmap phase that (1) answers RISC-V reuse posture, (2) names chamber + two extensions, (3) defines V1 slice (docs/spec only or RV32I stub) without breaking SoftISA sealed digests.

**In scope:** Licensing posture; naming; architecture option pick; extension sketches; ratify predicate evolution notes.

**Out of scope (now):** Full RV64, Vulkan, training silicon TPU, bilOS, replacing SoftISA goldens overnight.

**Constraints:** GPL-3.0-or-later; dispose→ratify unchanged as trust gate; SoftISA/C port parity remains until dual-path verified; no Disney TRON trademarks.

**Assumptions:** Research/non-commercial use of the words “RISC-V compatible” is OK if brand guidelines followed; custom ops stay in RISC-V custom encoding space.

**[DECIDED]:** Strategic ISA path — **B staged**: RV32I-compatible BilISA + XL_GFX + XL_SYS; SoftISA legacy sealed jobs (ADR-0001 Accepted 2026-11-28).

**[DECIDED]:** Chamber rename — **Crucible** primary; **blast chamber** alias. API identifiers (`chamber_ratify`, `blast`) stay until an explicit rename plan; see [`docs/glossary/CRUCIBLE.md`](../glossary/CRUCIBLE.md).
