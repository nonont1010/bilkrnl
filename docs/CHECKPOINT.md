---
status: COMPLETE — BilISA 2A sealed + opcode freeze + PolicyStore dual-path
next: lenN/pack2 sealed workloads, remaining XL ops, SoftCPU live cmp4
depends: []
---

# Checkpoint — bilkrnl — 2026-11-28

**Status:** COMPLETE (2A + follow-ons) · **Branch:** `main`

## Goal (this arc)

Accept ADR-0001; ship Crucible glossary + BilISA docs; host `BilVm` stub; first path-tagged crucible golden; freeze custom opcodes; register `bilisa_addi42` in PolicyStore/`job_list`.

## Done (evidence)

| Landed | Proof |
|--------|-------|
| SoftISA baseline | `./scripts/verify.sh --quick` → OK |
| Phases 0–4 | commit `2da2339` |
| Phase 5 golden | commit `7094141` — artifact `434ecc78…` |
| Custom opcode table | `docs/isa/bilisa-rv32i.md` §6 — custom-0/1 GFX, custom-2 SYS, custom-3 UNALLOC |
| Dual-path registry | `PolicyStore` + `job_list` (ten handles incl. `cmp4`, `bilisa_addi42`, `bilisa_pack8`, `bilisa_dotpack`); bilvis uses BKPOL1 digest |
| `cmp4` sealed job | `job_list` id 4; bil1asm/core fixture + e2e golden |
| XL funct encode | [`xl-gfx.md`](isa/xl-gfx.md) / [`xl-sys.md`](isa/xl-sys.md) frozen sketches + §6 primary-opcode table |
| BilVm monitor blast | opt-in UEFI monitor `blast bilisa_addi42` → `BilVm` → RATIFIED + BKPOL1 policy digest |
| BilISA `pack8` golden | `bilisa_pack8` (`gfx.pack_rgba8`, `x5 = 0x40ff8000`); artifact `0171b044…`; `tests/bilisa/golden/pack8_*`; `test_pack8_golden`; monitor `blast bilisa_pack8` |
| BilISA `dotpack` golden | `bilisa_dotpack` (`gfx.dot4` → 4× `sw` → `gfx.pack_rgba8`; `x6 = 0.5f32`, `x5 = 0x80808080`; 15 cycles); artifact `a024e9b6…`; `tests/bilisa/golden/dotpack_*`; `test_dotpack_golden`; monitor `blast bilisa_dotpack`; `Sha256Eq` deferred |

## Durable decisions

- SoftISA remains default sealed-job path in product demos / UEFI blast.
- BilISA digests path-tagged under `tests/bilisa/` + `PATH_TAG=bilisa`.
- custom-0=`0x0B` / custom-1=`0x2B` → XL_GFX; custom-2=`0x5B` → XL_SYS; custom-3=`0x7B` → UNALLOCATED.
- `bilisa_addi42` policy digest is BKPOL1 (not ad-hoc `sha256(b"bilisa/addi42")`).

## Failed / blocked

- None. The opt-in kernel monitor runs `blast bilisa_addi42` through `BilVm`; the default boot demo remains SoftISA-only.

## Next steps

1. SoftISA `lenN` / `pack2` sealed workloads landed (`job_list` ids 5–6, goldens `tests/system/golden/{lenN,pack2}_pass.artifact_digest`); more sealed workloads — see [`next-arc.md`](roadmap/next-arc.md).
2. Extend XL decode beyond the V1 stubs: `pack_rgba8`, `dot4`, `madd4`, `sys.cfg_tile`/`pulse_mac`/`drain_acc` are live; remaining XL_GFX ops and XL_SYS ops (`load_row_a`, `load_col_b`, `store_slice_c`, `sync_tile`, `zero_tile`, `halt_tile`, `atomic_add_c`) are still illegal and need descriptor layouts.
3. SoftCPU live path for `cmp4`, `lenN`, `pack2` (RTL sibling / parity — optional `SOFTCPU=1`).

## Resume

```bash
cd /home/bill/src/os/bilkrnl && ./scripts/verify.sh --quick
cargo test -p bilkrnl-tests --test test_addi42_golden
cargo test -p bilkrnl-core --lib job::
# docs: docs/isa/bilisa-rv32i.md §6 · docs/isa/PARITY.md
```