# 3A — BilISA / Crucible evolution (RV32+RV64, large math, µarch)

**Status:** **M0 Done** (2026-12-01, docs-only) · **Next:** M1  
**Research:** [`research/2026-11-30-bilisa-crucible-isa-microarch.md`](../research/2026-11-30-bilisa-crucible-isa-microarch.md)  
**ADR seed:** [`adr/0002-architectural-time-tariff.md`](../adr/0002-architectural-time-tariff.md) (**Accepted** · M0 landing commit _TBD — controller_)  
**Depends on:** SoftISA + BilISA V1 path green (`./scripts/verify.sh --quick`); ADR-0001 Accepted  
**Supersedes (scope):** Non-goals in [`2a-bilisa-crucible.md`](2a-bilisa-crucible.md) that deferred “full RV64GC / matrix tomorrow” — this roadmap stages them honestly.

## Decisions (from research)

| Topic | Decision |
|-------|----------|
| Base ISA | **RV32I remains the only sealed BilISA base.** RV64I later only as tagged sibling `bilisa64/` with own digests. |
| Large math | **Keep XL_GFX (custom-0) + XL_SYS (custom-2)** through ≥2027; do **not** adopt unratified P / IME / AME / VME yet. |
| custom-1 (`0x2B`) | **Stay reserved/illegal** — draft AME claims this opcode. |
| custom-3 (`0x7B`) | Home for Crucible control: `bil.weaken`, `bil.out` / `bil.out_buf` (in `bilisa/2`). |
| RVV | Defer gated `bilisa+rvv` (Zve32x, pinned VLEN/agnostic policy) until 2027 review + real workload. |
| Crucible gap | BilISA V1 cannot express SoftISA’s `weaken`+`out` pattern; fix contract **before** widening ISA/hardware. |
| µarch | In-order non-speculative scalar + **retire-time tariff accounting** + post-commit XL engines; **no caches/MMU** in sealed guest; `cycles` ≠ wall clock. |

## Milestone table

| Phase | Scope | Exit gate |
|-------|--------|-----------|
| **M0 — Doc hygiene & freezes** | Resolve `ECALL` doc vs stub; `madd4` fused wording; `gfx.` naming; exact descriptor OOB; real or delete `bilisa+xl_*` tags; reserve custom-1 (AME); note custom-2/3 vs RV128 lore; name strict-decode profile; replace “RVM23” → RVM30 draft; “Future: RV64” paragraph; accept ADR-0002 architectural time | **Done** — goldens unchanged; ADR-0002 Accepted; [`CHECKPOINT.md`](../CHECKPOINT.md) |
| **M1 — `bilisa/2` Crucible contract** | `bil.weaken` + `bil.out`/`out_buf` on custom-3; `ECALL`→fault; additive faults; `BKART2` framing (`isa_id`/`tariff_id`/fault); versioned tariff; new image magic; pinned f32 rules | Seven SoftISA workloads ratify on BilISA with same `ExactBytes` (+ fail twins); budget/host-escape/illegal-funct fixtures |
| **M2 — Lifecycle + second body** | BilISA `EnclaveSlot` (dispose lifecycle); state manifest; C `bil_bilisa.c`; Spike/QEMU differential on RV32I subset; retire traces | C↔Rust digest agreement on `bilisa/2`; TC-14-style residue for BilISA |
| **M3 — Large math v2 (custom)** | Freeze XLEN-neutral 32-bit arena-offset descriptors; XL_SYS ingest encodings; int8×int8→i32 tile + closed-form pulse tariff; `Sha256Eq` via honest `bil.out_buf` | Tensor goldens on both bodies |
| **M4 — RTL simulation** (out of tree) | In-order RV32I BilISA + retire accounting + streaming SHA + scalar XL_SYS stub; DPI lockstep vs C | Per-retire equality on PARITY + `bilisa/2` vectors |
| **M5 — FPGA** (opt-in) | Banked BRAM, base-and-bound, dirty-page zeroize, LiteX host, small weight-stationary XL_SYS array | Same vectors on board; goldens/tariff unchanged; `ZERO_VERIFIED` covers non-arch state |
| **M6 — 2027 gate review** (~2027-Q3) | Go/no-go ADR: `bilisa+rvv`, `bilisa64/`, AME encoding re-check after IME/P/AME/RVM30 milestones | Written ADRs |
| **M7 — ASIC-class** | Dual-issue in-order; post-commit XL_GFX; MICRORESET of non-arch flops; parallel zeroize; OoO only with dispose fence + own path tag | Formal/lockstep ≡ tariff model |

## Non-goals (this arc)

- Claiming RISC-V certification, RVA23 conformance, or RVI logo use.
- SoftISA digest churn; Cap discriminant renumbering.
- In-tree FPGA/bitstream required by stock `verify.sh`.
- Replacing SoftISA as default before M2 exit gate.

## Immediate next (pick one)

1. **M1** — `bilisa/2` Crucible contract + `ECALL` fault policy (M0 freezes landed).  
2. **M1 spike** — design `bil.weaken`/`bil.out` encodings on custom-3.  
3. ~~SoftCPU live `SOFTCPU=1` for existing SoftISA jobs (orthogonal Track D).~~ **Done** (2026-12-01) — all seven SoftISA chamber workloads green under opt-in `softcpu-qemu`; see [`CHECKPOINT.md`](../CHECKPOINT.md).

**Default:** start **M1**.

## See also

- Research narrative: [`../research/2026-11-30-bilisa-crucible-isa-microarch.md`](../research/2026-11-30-bilisa-crucible-isa-microarch.md)  
- Prior arc: [`2a-bilisa-crucible.md`](2a-bilisa-crucible.md)  
- SoftCPU/FPGA: [`1c-softcpu.md`](1c-softcpu.md), [`1d-fpga.md`](1d-fpga.md)  
- Chamber UX arc: [`next-arc.md`](next-arc.md)
