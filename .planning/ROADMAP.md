# Roadmap: bilkrnl

**Source of truth for detail:** `docs/roadmap/next-arc.md` (arc 1) and `docs/roadmap/3a-bilisa-crucible-evolution.md` (BilISA arc). This file is the GSD index.

## Overview

Arc 1 grew the boot demo into sealed jobs + opt-in monitor + L1 primitives + an out-of-tree RTL plan. Arc 2 (3A) hardens the BilISA Crucible contract before widening ISA/hardware. Critical path now: **3A M1**.

## Phases — arc 1 (chambers → monitor → primitives → RTL)

- [x] **Phase 0: Planning spine** — GSD onboarded (this directory; refreshed 2026-12-01)
- [x] **Phase 1: More chamber workloads** — seven SoftISA jobs; SoftCPU live Done (`SOFTCPU=1`, opt-in)
- [x] **Phase 2: Minimal OS monitor** — `MONITOR=1` REPL (`help|blast|jobs|log|quit`)
- [x] **Phase 3: Chamber OS primitives L1** — `PolicyStore`, `AttestationLog`, `JobHandle`
- [x] **Phase 4: RTL/FPGA plan + sibling stub** — `1d-fpga.md`, `bil-softcpu-rtl` (out-of-tree)
- [x] **Phase 5: Converge demo** — `docs/roadmap/phase5-demo.md`

## Milestones — arc 2 (3A BilISA / Crucible)

Prior: 2A Phases 0–5 + opcode freeze + dual-path registry — all done (`addi42`, `pack8`, `dotpack` goldens).

- [x] **M0** — Doc hygiene & freezes (docs-only; ADR-0002 Accepted)
- [ ] **M1** — `bilisa/2` Crucible contract **← NEXT** (running in `.worktrees/bilisa-m1`; plan `docs/superpowers/plans/2026-12-01-bilisa-m1-crucible-contract.md`)
- [ ] **M2** — Lifecycle + second body (`EnclaveSlot` for BilISA, C `bil_bilisa.c`, differential)
- [ ] **M3** — Large math v2 (custom XL descriptors, tile tariff, `Sha256Eq`)
- [ ] **M4** — RTL simulation (out of tree)
- [ ] **M5** — FPGA (opt-in)
- [ ] **M6** — 2027 gate review (ADRs: rvv / rv64 / AME)
- [ ] **M7** — ASIC-class

## M1 phase detail

**Goal:** BilISA can `bil.weaken` and write `out`; `ECALL` is a typed fault; digests use `BKART2` under `PATH_TAG=bilisa/2`.
**Requirements:** M1-01..M1-06
**Success criteria:**
1. Seven SoftISA workloads ratify on BilISA with the same `ExactBytes` (+ fail twins)
2. Budget / host-escape / illegal-funct fixtures pass
3. `./scripts/verify.sh --quick` green; SoftISA + V1 BilISA goldens unchanged
**Do not start via GSD here** — implementation owner is the `sdd/bilisa-m1` worktree.

## Unscheduled candidate

**Monitor polish** (MON-04): deferred Phase-2 items. Run `/gsd-plan-phase` to scope; does not block M1.

## Parallelization

M1 (ISA contract) ‖ monitor polish ‖ out-of-tree RTL (Track D). M2 depends on M1.
