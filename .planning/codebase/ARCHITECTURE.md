---
last_mapped_commit: 6c58a15dd42ca021a26d614734222b09333ac03b
last_mapped_at: 2026-11-28
---
# Architecture

**Mapped:** 2026-11-28 (fast onboard)

## Trust model

Untrusted SoftISA bytecode → disposable workspace → **dispose → `chamber_ratify` → `artifact_digest`**. Never trust “looked fine.”

## Layers

```text
BIL1 image
  ├─ bilkrnl-core::isa::Vm          (1A oracle)
  ├─ softcpu/qemu/bil_isa.c         (sole 1C SoftISA body)
  └─ softcpu Rust crate             (MMIO protocol wrap of Vm — not a body)
        │
        ▼
EnclaveSlot / softcpu_mmio::try_blast → EnclaveResult
        │
        ▼
chamber_ratify(RatifySpec) → RATIFIED|REJECT + digest
```

## Boot path (today)

UEFI entry → softcpu MAGIC probe → sequential sealed blasts (policy, rev4, rot4, sum4) → CLI demo banner → halt.

## Key contracts

- Caps: weaken-only poset (`None < Compute < IoOutBounded`)
- Single-flight `EnclaveSlot`
- Digests pinned in `softcpu/PARITY.md` + `tests/system/golden/`
- Dual-marker greps: `chamber: RATIFIED` (space) ≠ `chamber:<name>:`
