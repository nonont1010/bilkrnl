---
gsd_state_version: '1.0'
status: phase_in_progress
progress:
  total_phases: 5
  completed_phases: 4
  total_plans: 0
  completed_plans: 0
  percent: 80
---

# Project State

## Project Reference

See: `.planning/PROJECT.md`

**Core value:** Dispose then ratify — consumable chamber digests.  
**Current focus:** BilISA / Crucible — Phase 4 stub done; next = Phase 5 first sealed BilISA golden

## Current Position

Phase: 2A BilISA/Crucible — Phase 4/5 complete (0–4)  
Status: `BilVm` + bilvis `bilisa_addi42` green; SoftISA verify still OK  
Last activity: 2026-11-28 — Phase 4 via parallel subagents

Progress: [████████░░] 80% (2A phases 0–4)

## Session Continuity

Last session: 2026-11-28  
Stopped at: Phase 4 done; next Phase 5 fixture + golden  
Resume file: `docs/CHECKPOINT.md`

## Notes

- SoftISA: `./scripts/verify.sh --quick`
- BilISA unit: `cargo test -p bilkrnl-core bilisa`
- bilvis BilISA: load job `bilisa_addi42` in HUD; `cargo test -p bilvis`
- PATH_TAG: `bilisa` (`bilkrnl_core::bilisa::PATH_TAG`)
