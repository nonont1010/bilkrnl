# BilISA / Crucible evolution — milestone plan index

> **For agentic workers:** Prefer [`docs/roadmap/3a-bilisa-crucible-evolution.md`](../../roadmap/3a-bilisa-crucible-evolution.md) as the normative milestone table. This file is the agent-facing index + execution hints. Use superpowers:subagent-driven-development or executing-plans for **M0/M1** implementation slices once scoped.

**Goal:** Stage RV32/RV64, large-math, Crucible-contract, and high-perf µarch work without SoftISA golden churn or premature standard-extension bets.

**Architecture:** Harden Crucible contract (`bilisa/2`) before widening XLEN or adopting RVV/matrix; keep XL_GFX/XL_SYS custom; in-order sealed cores with architectural tariff time.

**Tech Stack:** Rust `BilVm`, eventual C second body, out-of-tree RTL/FPGA; Markdown ISA/ADR/roadmap.

## Global Constraints

- SoftISA goldens and Cap discriminants unchanged unless an explicit migration ADR says otherwise.
- Path-tagged BilISA digests; V1 `bilisa/` goldens frozen when introducing `bilisa/2`.
- custom-1 (`0x2B`) remains illegal (AME collision risk).
- Stock `./scripts/verify.sh` never requires FPGA bitstream.
- No RISC-V certification / logo claims.

## Research & ADRs

| Artifact | Role |
|----------|------|
| [`docs/research/2026-11-30-bilisa-crucible-isa-microarch.md`](../../research/2026-11-30-bilisa-crucible-isa-microarch.md) | Full research synthesis |
| [`docs/roadmap/3a-bilisa-crucible-evolution.md`](../../roadmap/3a-bilisa-crucible-evolution.md) | M0–M7 milestone plan |
| [`docs/adr/0002-architectural-time-tariff.md`](../../adr/0002-architectural-time-tariff.md) | **Accepted** ADR (M0, 2026-12-01) |

## Recommended execution order

1. **M0** — Accept ADR-0002; doc freezes only (separate SDD plan when starting).
2. **M1** — Spec + implement `bilisa/2` control ops + framing (largest product unlock).
3. **M2** — Second body + EnclaveSlot before claiming SoftISA sunset. **Done (partial)** — `BilIsaEnclaveSlot` + C `bil_bilisa.c` lockstep landed; Spike/QEMU differential deferred ([`2026-12-01-bilisa-m2-lifecycle-second-body.md`](2026-12-01-bilisa-m2-lifecycle-second-body.md)).
4. **M3** — Custom large math. **Done (partial)** — `tariff_id = 2` int8 tile + `Sha256Eq` tensor goldens on Rust + C ([`2026-12-02-bilisa-m3-large-math.md`](2026-12-02-bilisa-m3-large-math.md)); XL_GFX in C and Spike differential deferred.
5. **M4+** — RTL per 3A table; **M6** for RVV/RV64 go/no-go.

## Task stubs (do not implement until a dedicated SDD plan extracts them)

- [x] **M0.1** Accept ADR-0002; update `bilisa-rv32i.md` charge-order + architectural-time wording  
- [x] **M0.2** Doc freezes list in 3A M0 (ECALL, madd4, custom-1 reserve, RVM30 naming)  
- [x] **M1.1** Spec custom-3 `bil.weaken` / `bil.out` encodings (`bilisa-rv32i.md` §7.1; plan [`2026-12-01-bilisa-m1-crucible-contract.md`](2026-12-01-bilisa-m1-crucible-contract.md))  
- [x] **M1.2** `BKART2` + tariff_id + SoftISA workload ports as BilISA acceptance suite (`bilisa2_*`, `tests/bilisa/golden/v2_*`)  

---

Controller: when the human picks a milestone to execute, write a full task-granular plan under `docs/superpowers/plans/` and run SDD — do not expand these stubs in place.
