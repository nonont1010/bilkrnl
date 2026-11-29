---
status: IN PROGRESS — BilISA 2A Phase 4 done; next Phase 5 golden
next: first sealed BilISA crucible fixture + golden (path-tagged bilisa/)
depends: []
---

# Checkpoint — bilkrnl — 2026-11-28

**Status:** IN PROGRESS — BilISA/Crucible · **Branch:** `main`

## Goal (this arc)

BilISA host path without breaking SoftISA digests: docs → interpreter stub → first PARITY-class golden.

## Done (evidence)

| Landed | Proof |
|--------|-------|
| SoftISA baseline | `./scripts/verify.sh --quick` → OK |
| ADR-0001 Accepted | `docs/adr/0001-bilisa-rv-crucible.md` |
| Phases 0–3 docs | glossary + `docs/isa/{bilisa-rv32i,xl-gfx,xl-sys}.md` |
| Phase 4 `BilVm` | `cargo test -p bilkrnl-core bilisa` → 2 passed |
| Phase 4 bilvis | `cargo test -p bilvis` → `bilisa_addi42_run_dispose_ratify` + SoftISA golden OK |

## Durable decisions

- SoftISA default sealed path until BilISA PARITY goldens.
- BilISA stub in `bilkrnl-core::bilisa` (not a new crate yet).
- bilvis job `bilisa_addi42` uses `demo_addi42_spec()` (not PolicyStore).
- `PATH_TAG = "bilisa"`; digests path-tagged at Phase 5 layout.

## Failed / blocked

- Phase 5 not started (no `bilisa/` golden under tests yet).
- Custom opcode hex table still TBD.
- BilISA image magic (BIL1 reuse vs new) open.

## Next steps

1. **Phase 5** — sealed BilISA fixture + golden under path-tagged layout; wire verify without SoftISA churn.  
2. Optional: register BilISA job in `job_list()` / PolicyStore when dual-path policy is ready.  
3. Optional: freeze custom-0..3 allocation in `bilisa-rv32i.md` §6.

## Resume

```bash
cd /home/bill/src/os/bilkrnl && ./scripts/verify.sh --quick
cargo test -p bilkrnl-core bilisa
cargo test -p bilvis
cargo run -p bilvis -- serve --open   # job: bilisa_addi42
```
