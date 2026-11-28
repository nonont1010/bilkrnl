---
status: COMPLETE — sum4 + GSD + 1D FPGA stub + monitor on main
next: Phase 3 L1 primitives (PolicyStore / AttestationLog / JobHandle) — `./scripts/verify.sh --quick`
depends: []
---

# Checkpoint — bilkrnl — 2026-11-28

**Status:** COMPLETE  
**Branch:** `main` (synced with `origin/main` after this push)

## Goal (user words)

1. More chamber workloads (`sum4`)  
2. Onboard GSD  
3. RTL/FPGA plan + sibling stub  
4. Minimal OS monitor (`MONITOR=1`)

## Done (with evidence)

| Landed | Proof |
|--------|-------|
| **sum4** sealed checksum | Out `\x10`; marker `chamber:sum4:`; golden `8d76a73c…575ef030`; cycles 150 |
| GSD onboard | `.planning/` fast map + PROJECT/REQUIREMENTS/ROADMAP/STATE |
| 1D FPGA plan | `docs/roadmap/1d-fpga.md`; sibling `../bil-softcpu-rtl` |
| Monitor vertical slice | `--features monitor`; `MONITOR=1 INTERACTIVE=1 ./scripts/run-qemu.sh` |
| verify | `./scripts/verify.sh --quick` OK |

## Durable decisions

- C SoftISA = sole 1C body; Rust `softcpu` = MMIO wrap of `Vm`.
- Dual-marker greps: `chamber: RATIFIED` (space) ≠ `chamber:<name>:`.
- Monitor is compile-time opt-in; stock verify builds without it.
- RTL stays out-of-tree; stock verify never requires it.
- License: GPL-3.0-or-later.

## Next steps

1. **Phase 3 L1 primitives** — PolicyStore / AttestationLog / JobHandle.  
2. RTL sim vectors in `bil-softcpu-rtl`.  
3. Manual monitor: `MONITOR=1 INTERACTIVE=1 ./scripts/run-qemu.sh`.

## Resume command

```bash
cd /home/bill/src/os/bilkrnl && git status -sb && ./scripts/verify.sh --quick
MONITOR=1 INTERACTIVE=1 ./scripts/run-qemu.sh
```
