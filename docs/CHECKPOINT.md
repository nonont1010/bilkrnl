---
status: COMPLETE — sum4 + GSD + monitor + 1D FPGA stub pushed
next: Phase 3 L1 primitives — `cd /home/bill/src/os/bilkrnl && ./scripts/verify.sh --quick`
depends: [bil-softcpu-rtl]
---

# Checkpoint — bilkrnl — 2026-11-28

**Status:** COMPLETE  
**Branch:** `main` (clean; synced with `origin/main`)

## Goal (user words)

1. More chamber workloads (`sum4`)  
2. Onboard GSD  
3. RTL/FPGA plan + sibling stub  
4. Minimal OS monitor (`MONITOR=1`)  
Then commit + push both repos.

## Done (with evidence)

| Landed | Proof |
|--------|-------|
| **sum4** sealed checksum | Out `\x10`; marker `chamber:sum4:`; golden `8d76a73c…575ef030`; cycles 150 |
| GSD onboard | `.planning/` fast map + PROJECT/REQUIREMENTS/ROADMAP/STATE; `init onboard` → ready |
| Monitor | `--features monitor`; `MONITOR=1 INTERACTIVE=1 ./scripts/run-qemu.sh` → `help`/`blast`/`quit` |
| 1D FPGA plan | `docs/roadmap/1d-fpga.md` |
| Sibling RTL | https://github.com/bsommers/bil-softcpu-rtl (`acbc736`; pin → bilkrnl `5186ed8`) |
| Arc commits | bilkrnl `5525b09` (feat) + `5186ed8` (RTL link); verify `--quick` OK |

**Prior (still on tree):** SoftISA docs/rot4 (`e9dabf2`), QEMU bil-softcpu + rev4 (`b0e6f8b`).

## Durable decisions

- C `bil_isa.c` = sole in-tree 1C SoftISA body; Rust `softcpu` = MMIO wrap of `Vm`.
- Dual-marker greps: `chamber: RATIFIED` (space) ≠ `chamber:<name>:`.
- Monitor is **compile-time opt-in**; stock verify builds without `monitor`.
- RTL **out-of-tree** (published under `bsommers/bil-softcpu-rtl`); stock verify never needs it.
- GSD tracks next arc; narrative also in `docs/roadmap/next-arc.md`.
- License: GPL-3.0-or-later.

## Failed / blocked

None this arc. Note: RTL repo owner is `bsommers` (gh auth), not `nonont1010`.

## Next steps (exact; pick one)

1. **Phase 3 L1 primitives** — PolicyStore / AttestationLog / JobHandle (GSD phase 3).  
2. **RTL sim** — Verilator/cocotb vs PARITY in `bil-softcpu-rtl`.  
3. **Pause** — demo-ready: four sealed jobs + SoftISA docs + opt-in monitor + FPGA plan.

## Resume command

```bash
cd /home/bill/src/os/bilkrnl && git status -sb && ./scripts/verify.sh --quick
# optional monitor:
MONITOR=1 INTERACTIVE=1 ./scripts/run-qemu.sh
```
