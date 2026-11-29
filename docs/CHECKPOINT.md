---
status: COMPLETE — BilISA 2A Phases 0–5 sealed
next: optional XL opcode allocation table, or PolicyStore/job_list dual-path for bilisa_addi42
depends: []
---

# Checkpoint — bilkrnl — 2026-11-28

**Status:** COMPLETE (BilISA 2A docs→stub→golden) · **Branch:** `main` (ahead; Phase 5 uncommitted)

## Goal (this arc)

Accept ADR-0001; ship Crucible glossary + BilISA docs; host `BilVm` stub; first path-tagged crucible golden — without SoftISA digest churn.

## Done (evidence)

| Landed | Proof |
|--------|-------|
| SoftISA baseline | `./scripts/verify.sh --quick` → OK |
| Phases 0–4 | commit `2da2339` |
| Phase 5 golden | `tests/bilisa/golden/addi42_pass.artifact_digest` = `434ecc78…` |
| Phase 5 test | `cargo test -p bilkrnl-tests --test test_addi42_golden` → pass |
| Phase 5 PARITY | `docs/isa/PARITY.md` (SoftISA `softcpu/PARITY.md` untouched) |
| verify gate | `scripts/verify.sh` includes `--test test_addi42_golden` |

## Durable decisions

- SoftISA remains default sealed-job path in product demos.
- BilISA digests path-tagged under `tests/bilisa/` + `PATH_TAG=bilisa`.
- `demo_addi42_spec` / bilvis job stay outside SoftISA `PolicyStore`/`job_list` for now.

## Failed / blocked

- None for 2A. Optional follow-ons: custom-0..3 hex table; register BilISA in PolicyStore; XL stubs.

## Next steps (pick one)

1. Commit Phase 5 (goldens + PARITY + verify wire).  
2. Freeze custom opcode quadrants in `bilisa-rv32i.md` §6.  
3. Dual-path PolicyStore / `job_list` for `bilisa_addi42`.

## Resume

```bash
cd /home/bill/src/os/bilkrnl && ./scripts/verify.sh --quick
cargo test -p bilkrnl-tests --test test_addi42_golden
# docs: docs/isa/PARITY.md
```
