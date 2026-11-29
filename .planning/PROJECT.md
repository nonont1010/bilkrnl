# bilkrnl

## What This Is

A research TCB that runs untrusted SoftISA bytecode in a disposable blast chamber: load → run → dispose → ratify digests. Boots as a UEFI aarch64 guest under QEMU; optional C SoftISA backend via `bil-softcpu`.

## Core Value

**Dispose then ratify** — sealed workloads produce consumable `chamber:… RATIFIED <digest>` lines; nothing is trusted until the chamber says so.

## Requirements

### Validated

- SoftISA datasheet + guide; C `bil_isa.c` sole 1C body
- Sealed workloads: policy, rev4, rot4, **sum4**
- Opt-in softcpu QEMU path; host MMIO protocol sim
- GPL-3.0-or-later; verify.sh tiers

### Active

- [x] Interactive serial monitor (`MONITOR=1`) driving blast/ratify
- [x] L1 chamber OS primitives (PolicyStore, AttestationLog, JobHandle)
- [x] Out-of-tree RTL/FPGA plan + sim skeleton against PARITY
- [x] BilISA Phase 4 — host interpreter stub (+ bilvis `bilisa_addi42`)
- [x] BilISA Phase 5 — first sealed BilISA crucible fixture + golden
- [x] BilISA follow-on — custom opcode freeze + PolicyStore dual-path (`bilisa_addi42`)
- [ ] More sealed workloads as needed (cmp4, lenN, …)

### Out of Scope

- bilOS / general-purpose OS — later userspace story
- In-tree FPGA/bitstreams in stock verify
- Multi-enclave concurrency (still single-flight)
- Granting enclaves EFI/host pointers

## Context

Brownfield. Prior arc sealed SoftISA docs + rot4 (`e9dabf2`). Multi-phase plan: `docs/roadmap/next-arc.md`. Checkpoint: `docs/CHECKPOINT.md`.

## Constraints

- **Contracts:** Digests / BIL1 / opcode map must stay byte-identical across Vm and C body
- **CI:** Default boot remains auto-demo + halt; monitor opt-in
- **RTL:** Out-of-tree only; stock verify never needs a bitstream
- **License:** GPL-3.0-or-later

## Key Decisions

| Decision | Rationale | Outcome |
|----------|-----------|---------|
| C SoftISA = sole 1C body | Digest parity; Rust softcpu is protocol wrap | ✓ |
| Dual-marker greps | Policy vs named jobs | ✓ |
| FPGA out-of-tree | Keep TCB/verify lean | ✓ Pending RTL |
| Monitor behind flag | Preserve verify.sh | ✓ |
| BilISA = RV32I + XL_* ; SoftISA legacy | Fuller CPU + GFX/SYS without golden churn | ✓ ADR-0001 Accepted |
| Crucible primary; blast chamber alias | Brand without mass API rename | ✓ Phase 0 glossary |

---
*Last updated: 2026-11-28 after ADR-0001 accept + 2A Phases 0–3 docs*
