---
gsd_state_version: '1.0'
status: milestone_complete
progress:
  total_phases: 5
  completed_phases: 5
  total_plans: 0
  completed_plans: 0
  percent: 100
---

# Project State

## Project Reference

See: `.planning/PROJECT.md`

**Core value:** Dispose then ratify — consumable chamber digests.  
**Current focus:** BilISA / Crucible 2A complete + follow-ons (opcode freeze, PolicyStore dual-path); SoftISA still default sealed path

## Current Position

Phase: 2A BilISA/Crucible — 5/5 complete (+ follow-ons)  
Status: `addi42` golden pinned; custom-0..3 frozen; `bilisa_addi42` in PolicyStore/`job_list`  
Last activity: 2026-11-28 — follow-ons via parallel subagents after push `7094141`

Progress: [██████████] 100% (2A)

## Session Continuity

Last session: 2026-11-28  
Stopped at: opcode freeze + dual-path registry done (uncommitted)  
Resume file: `docs/CHECKPOINT.md`

## Notes

- SoftISA + BilISA: `./scripts/verify.sh --quick`
- BilISA golden: `cargo test -p bilkrnl-tests --test test_addi42_golden`
- Artifact: `434ecc7811148e9137fc1fdacb12f79812cdebb061491502b77ca45ac4a94a21`
- PARITY sibling: `docs/isa/PARITY.md` (SoftISA remains `softcpu/PARITY.md`)
- Opcode map: `docs/isa/bilisa-rv32i.md` §6
