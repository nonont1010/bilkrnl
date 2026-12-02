---
last_mapped_commit: a4ca9aa24e2170dc99a1ebabdf0e3fb29d9a79d2
last_mapped_at: 2026-12-01
---
# SoftISA vs BilISA paths

**Mapped:** 2026-12-01. Evidence: `docs/CHECKPOINT.md`, `docs/isa/bilisa-rv32i.md`, `docs/roadmap/3a-bilisa-crucible-evolution.md`.

| | **SoftISA** (default) | **BilISA V1** (`PATH_TAG=bilisa`) | **BilISA `bilisa/2`** (M1, not started in main) |
|--|--|--|--|
| ISA | 6502-style legacy, BIL1 images | RV32I subset + XL_GFX (custom-0) / XL_SYS (custom-2); custom-1 reserved-illegal | + custom-3 (`0x7B`): `bil.weaken`, `bil.out`, `bil.out_buf`; `ECALL`→`EnvCall` fault |
| Bodies | Rust `Vm`, C `bil_isa.c`, QEMU device | Rust `BilVm` only | Rust first; C `bil_bilisa.c` is M2 |
| Jobs | policy, rev4, rot4, sum4, cmp4, lenN, pack2 (7) | bilisa_addi42, bilisa_pack8, bilisa_dotpack (3) | Port the seven SoftISA workloads (same `ExactBytes`) |
| Goldens | `tests/system/golden/*` | `tests/bilisa/golden/*` (frozen) | New, path-tagged; V1 must not churn |
| Digest framing | existing artifact digest | existing | `BKART2` (isa_id/tariff_id/fault) |
| In stock boot | yes | monitor only | — |
| Chamber lifecycle | `EnclaveSlot` | none (host `BilVm`) | none until M2 |

## Frozen / read-only for any M1 work

SoftISA goldens, Cap discriminants, SoftISA opcode map, V1 BilISA goldens, custom-1 illegal, ADR-0002 charge order.

## Active elsewhere

3A **M1** is being implemented in worktree `.worktrees/bilisa-m1` (branch `sdd/bilisa-m1`). Plan: `docs/superpowers/plans/2026-12-01-bilisa-m1-crucible-contract.md`. This planning set does not touch that code.
