# BilISA image magic (M1 leftover)

> Parallel to M3 — docs + loader only.

**Goal:** Define and implement a BilISA image header with zero-checked reserved/pad bytes (not SoftISA `BIL1`). Raw byte fixtures may keep working via an explicit “raw RV32I blob” path; new magic is for sealed BilISA images.

**Owns:** new `bilkrnl-core/src/bilisa/image.rs` (or similar), docs in `bilisa-rv32i.md`, tests. Do not churn SoftISA `BytecodeImage` / `BIL1`. Coordinate with M3 if fixtures need the new loader.

**Exit:** decode rejects non-zero reserved bytes; unit tests; CHECKPOINT leftover struck. ✅
