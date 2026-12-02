---
gsd_state_version: '1.0'
status: ready_to_plan
progress:
  total_phases: 6
  completed_phases: 6
  total_plans: 0
  completed_plans: 0
  percent: 100
---

# Project State

## Project Reference

See: `.planning/PROJECT.md`

**Core value:** Dispose then ratify — consumable chamber digests.
**Current focus:** 3A **M1** (`bilisa/2` Crucible contract) is next and is being built in `.worktrees/bilisa-m1`. Arc 1 (Phases 0–5) is complete; M1 is **not** done on `main`.

## Current Position

Milestone: 3A — M0 done, **M1 next**, M2+ later
Phase (arc 1): 0–5 all done (SoftCPU live Done; monitor + L1 primitives landed)
Last activity: 2026-12-01 — GSD onboard refresh (docs-only; base `a4ca9aa`)

## Session Continuity

Last session: 2026-12-01
Stopped at: onboarding artifacts written on `sdd/gsd-onboard` (not pushed)
Resume file: `docs/CHECKPOINT.md`

## Notes

- Gate: `./scripts/verify.sh --quick`
- SoftCPU live (opt-in): `SOFTCPU=1 ./scripts/verify.sh --only softcpu-qemu`
- BilISA goldens: `tests/bilisa/golden/{addi42,pack8,dotpack}_*`
- Frozen for M1: SoftISA goldens, Cap discriminants, V1 BilISA goldens, custom-1 illegal
- Codebase map: `.planning/codebase/`
