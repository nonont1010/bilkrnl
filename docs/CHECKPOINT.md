---
status: COMPLETE — BilISA 2A sealed + opcode freeze + PolicyStore dual-path
next: more sealed workloads (cmp4/lenN) or XL funct encode; kernel BilVm blast optional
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
| Dual-path registry | `PolicyStore` + `job_list` include `bilisa_addi42`; bilvis uses BKPOL1 digest |

## Durable decisions

- SoftISA remains default sealed-job path in product demos / UEFI blast.
- BilISA digests path-tagged under `tests/bilisa/` + `PATH_TAG=bilisa`.
- custom-0=`0x0B` / custom-1=`0x2B` → XL_GFX; custom-2=`0x5B` → XL_SYS; custom-3=`0x7B` → UNALLOCATED.
- `bilisa_addi42` policy digest is BKPOL1 (not ad-hoc `sha256(b"bilisa/addi42")`).

## Failed / blocked

- None. Kernel `blast` still SoftISA-only (`job_image`); BilISA runs via bilvis / host tests.

## Next steps (pick one)

Completed follow-on: the opt-in UEFI monitor now runs `blast bilisa_addi42` through `BilVm`, ratifies it, and records the BKPOL1 policy digest without changing the default SoftISA boot demo.

1. More sealed SoftISA workloads (`cmp4`, `lenN`, …).
2. XL funct3/funct7 encode tables (after §6 freeze).

## Resume

```bash
cd /home/bill/src/os/bilkrnl && ./scripts/verify.sh --quick
cargo test -p bilkrnl-tests --test test_addi42_golden
cargo test -p bilkrnl-core --lib job::
# docs: docs/isa/bilisa-rv32i.md §6 · docs/isa/PARITY.md
```
