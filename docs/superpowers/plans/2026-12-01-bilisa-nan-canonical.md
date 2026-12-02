# BilISA XL NaN canonicalisation (M1 leftover)

> Parallel to 3A M2 — **owns only** `bilkrnl-core/src/bilisa/xl_gfx.rs` (+ tests/docs in `docs/isa/xl-gfx.md`).

**Goal:** Enforce canonical NaN `0x7fc00000` (RISC-V F / ISA doc) in the Rust XL_GFX oracle for `dot4`/`madd4`/`pack_rgba8` paths that can produce NaN.

**Constraints:** No SoftISA/V1 golden churn unless an existing golden already embeds NaN (unlikely). Prefer new unit tests. Do not edit EnclaveSlot, workloads, or C body files.
