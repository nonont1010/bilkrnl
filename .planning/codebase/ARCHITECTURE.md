---
last_mapped_commit: a4ca9aa24e2170dc99a1ebabdf0e3fb29d9a79d2
last_mapped_at: 2026-12-01
---
# Architecture

**Mapped:** 2026-12-01. Evidence: `docs/ARCHITECTURE.md`, `kernel/src/cli.rs`, `bilkrnl-core/src/{job,policy_store}.rs`.

## Trust model

Untrusted bytecode → disposable workspace → **dispose → `chamber_ratify` → `artifact_digest`**. Never trust "looked fine."

## Layers

```text
BIL1 image (SoftISA)                         BilISA code (RV32I + XL_*)
  ├─ bilkrnl-core::isa::Vm   (1A oracle)       └─ bilkrnl-core::bilisa::BilVm (host Rust; V1 stub)
  ├─ softcpu/qemu/bil_isa.c  (sole 1C body)
  └─ softcpu crate           (MMIO wrap of Vm — not a body)
        │                                            │
        ▼                                            ▼
EnclaveSlot / softcpu_mmio::try_blast        (no EnclaveSlot yet — M2)
        └──────────────► chamber_ratify(RatifySpec) → RATIFIED|REJECT + digest ◄──┘
```

## Boot path (default / CI)

UEFI entry → softcpu MAGIC probe → sequential SoftISA blasts (policy, rev4, rot4, sum4, cmp4, lenN, pack2) → CLI banner → halt. Monitor is **off** unless built with `--features monitor`.

## Monitor (opt-in; shipped)

`kernel/src/cli.rs::run_monitor`: `help | blast [job] | jobs | log | quit`. `blast` accepts all ten `job_list()` handles; SoftISA jobs → enclave path, `bilisa_*` → `BilVm`. Each ratify appends to `AttestationLog`.

## L1 primitives (shipped)

`PolicyStore` (compile-time registry, dual-path), `AttestationLog`, `JobHandle`/`job_list` (ten handles).

## Key contracts

- Caps: weaken-only poset (`None=0 < Compute=1 < IoOutBounded=2`); single-flight `EnclaveSlot`
- ADR-0002: `cycles` = architectural tariff (V1 flat 1/insn); order charge → cap → fetch → decode → execute
- Dual-marker greps: `chamber: RATIFIED` (space; policy) ≠ `chamber:<name>:`
- Digests: SoftISA `softcpu/PARITY.md` + `tests/system/golden/`; BilISA `docs/isa/PARITY.md` + `tests/bilisa/golden/`
