# 3A M3 — Large math v2 (custom XL)

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or executing-plans.

**Goal:** Freeze XLEN-neutral XL descriptors, land XL_SYS ingest + int8×int8→i32 tile with a **closed-form pulse tariff** under a **new `tariff_id`**, and pin tensor goldens that ratify via `OutPred::Sha256Eq` using honest `bil.out_buf` — on **both** Rust and C bodies.

**Architecture:** Keep SoftISA + V1 `bilisa` + existing `bilisa/2` (`tariff_id=1`) goldens frozen. Introduce `tariff_id=2` (or path note) for non-flat XL costs in BKART2. Port XL_GFX/XL_SYS into `bil_bilisa.c` enough for the new tensor fixtures. SoftISA stays product default.

**Tech Stack:** Rust `BilVm` / `xl_sys` / `xl_gfx`, C `softcpu/qemu/bil_bilisa.c`, host goldens, Markdown ISA.

## Global Constraints

- SoftISA / V1 / existing `v2_*` (tariff_id=1) goldens **frozen**.
- custom-1 remains illegal.
- Charge order ADR-0002 unchanged; XL costs are closed-form of descriptor dims / pulse counts only.
- C↔Rust lockstep for new tensor goldens (`make test-bilisa` extended).
- `./scripts/verify.sh --quick` green; no SoftISA sunset in this plan.
- Exclusive ownership; commit on branch; no push unless asked.

## Exit gate

1. Normative XLEN-neutral u32 arena-offset descriptors frozen in xl-gfx/xl-sys docs.
2. XL_SYS ingest encodings + int8×int8→i32 tile with documented pulse tariff under **new tariff_id**.
3. ≥1 (prefer 2+) tensor fixtures ratify with `Sha256Eq` via `bil.out_buf` on Rust + C.
4. CHECKPOINT / 3a mark M3 Done or honest partial.

## Tasks (merge order)

### Task 1: Spec freeze (docs)
- Freeze descriptor layouts; XL_SYS ingest opcodes; pulse tariff formula; tariff_id=2 semantics in bilisa-rv32i / PARITY / xl-sys.md.
- Commit `docs(bilisa): freeze M3 XL descriptors + pulse tariff_id=2`

### Task 2: Rust tariff + tile
- Implement closed-form XL cycle charges under tariff_id=2 path (`BilVm::new_v2` with tariff select, or `new_v2_tariff2`).
- int8×int8→i32 MAC tile path as specified; unit tests.
- Commit `feat(bilisa): XL pulse tariff_id=2 + int8 tile`

### Task 3: Sha256Eq tensor fixtures
- Guest emits digestable tensor bytes via `bil.out_buf`; `OutPred::Sha256Eq`; PolicyStore/job_list/monitor; goldens.
- Commit `feat(bilisa): Sha256Eq tensor goldens via bil.out_buf`

### Task 4: C XL port + lockstep
- Port enough XL into `bil_bilisa.c` for the new fixtures; extend harness.
- Commit `feat(bilisa): C XL lockstep for M3 tensor goldens`

### Task 5: Hub closeout
- CHECKPOINT / 3a / milestones; SoftISA still default.
- Commit `docs: mark 3A M3 large-math status`

## Parallel (other agents — exclusive files)

- SoftISA RTL Phase B (sibling repo only).
- BilISA image magic loader (image.rs / new bilisa image — coordinate if touching fixtures).
- Spike differential (scripts + toolchain).
- SoftISA sunset evaluation ADR (docs only).
