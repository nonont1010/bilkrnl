# bilkrnl

## What This Is

A research TCB that runs untrusted bytecode in a disposable blast chamber ("Crucible"): load → run → dispose → ratify digests. Boots as a UEFI aarch64 guest under QEMU. Two ISA paths: **SoftISA** (default; Rust `Vm` + C `bil_isa.c` + opt-in QEMU `bil-softcpu`) and **BilISA** (RV32I + XL_GFX/XL_SYS; host `BilVm`).

## Core Value

**Dispose then ratify** — sealed workloads produce consumable `chamber:… RATIFIED <digest>` lines; nothing is trusted until the chamber says so.

## Requirements

### Validated

- SoftISA datasheet + guide; C `bil_isa.c` sole 1C body; GPL-3.0-or-later; `verify.sh` tiers
- Seven sealed SoftISA workloads: policy, rev4, rot4, sum4, cmp4, lenN, pack2
- **SoftCPU live (opt-in):** all seven ratify under forked QEMU (`SOFTCPU=1 ./scripts/verify.sh --only softcpu-qemu`, 2026-12-01)
- Opt-in serial monitor (`MONITOR=1`): `help | blast [job] | jobs | log | quit` over ten job handles
- L1 primitives: `PolicyStore`, `AttestationLog`, `JobHandle`/`job_list`
- BilISA V1: host `BilVm`; goldens `addi42`, `pack8`, `dotpack`; custom opcode table frozen; ADR-0001 + ADR-0002 Accepted
- 3A **M0** doc freezes (docs-only, no golden churn)
- RTL/FPGA plan (`docs/roadmap/1d-fpga.md`) + out-of-tree sibling `bil-softcpu-rtl`

### Active

- [ ] **3A M1** — `bilisa/2` Crucible contract (`bil.weaken`/`bil.out`/`bil.out_buf` on custom-3, `ECALL`→typed fault, `BKART2`, versioned tariff; seven SoftISA workloads on BilISA). In progress in `.worktrees/bilisa-m1`; **not done on `main`**.
- [ ] Monitor polish (deferred items from next-arc Phase 2) — candidate for first GSD `plan-phase`

### Later (3A M2+)

M2 lifecycle + C second body · M3 large-math v2 · M4 RTL sim · M5 FPGA · M6 2027 gate review · M7 ASIC-class (see `docs/roadmap/3a-bilisa-crucible-evolution.md`).

### Out of Scope

- bilOS / general-purpose OS — later userspace story
- In-tree FPGA/bitstreams in stock verify
- Multi-enclave concurrency (single-flight)
- Granting enclaves EFI/host pointers
- SoftISA digest churn; Cap discriminant renumbering

## Context

Brownfield. `.planning/` existed from a 2026-11-28 seed and was refreshed on 2026-12-01 (this onboard) against `docs/CHECKPOINT.md`, `docs/roadmap/{next-arc,3a-bilisa-crucible-evolution}.md`. Those docs remain the source of truth; `.planning/` is the GSD index over them.

## Constraints

- **Contracts:** digests / BIL1 / SoftISA opcode map byte-identical across `Vm` and C body
- **CI:** default boot = auto-demo + halt; monitor and `SOFTCPU=1` opt-in
- **BilISA:** V1 goldens frozen; new behavior ships under a new `PATH_TAG` (`bilisa/2`)
- **RTL:** out-of-tree only
- **License:** GPL-3.0-or-later

## Key Decisions

| Decision | Rationale | Outcome |
|----------|-----------|---------|
| C SoftISA = sole 1C body | Digest parity; Rust softcpu is protocol wrap | ✓ |
| Dual-marker greps | Policy vs named jobs | ✓ |
| FPGA out-of-tree | Keep TCB/verify lean | ✓ |
| Monitor behind flag | Preserve verify.sh | ✓ |
| BilISA = RV32I + XL_*; SoftISA legacy | Fuller CPU + GFX/SYS without golden churn | ✓ ADR-0001 |
| ADR-0002 architectural-time tariff | Physical speed must not change digests | ✓ Accepted 2026-12-01 |
| custom-1 reserved/illegal; custom-3 = Crucible control | AME draft collision | ✓ M0 |
| V1 strict-decode | Undefined encodings → `IllegalOpcode` | ✓ |
| Crucible primary; blast chamber alias | Brand without mass API rename | ✓ |

---
*Last updated: 2026-12-01 after GSD onboard refresh (base `a4ca9aa`)*
