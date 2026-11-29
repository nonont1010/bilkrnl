---
status: COMPLETE — Phase 5 converge + RTL smoke green
next: next workload or SoftISA RTL PARITY vectors — `cd /home/bill/src/os/bilkrnl && ./scripts/verify.sh --quick`
depends: [bil-softcpu-rtl]
---

# Checkpoint — bilkrnl — 2026-11-28

**Status:** COMPLETE  
**Branch:** `main`

## Goal

Phase 5 converge (named `blast [job]` + demo doc) in parallel with RTL Verilator smoke green under `nonont1010/bil-softcpu-rtl`.

## Plan artifacts

- [`docs/roadmap/phase5-rtl-smoke-execute.md`](roadmap/phase5-rtl-smoke-execute.md)
- [`docs/roadmap/phase5-demo.md`](roadmap/phase5-demo.md)

| Track | Result |
|-------|--------|
| A — Phase 5 | Monitor `blast [job]` for policy/rev4/rot4/sum4; attestation log; `verify.sh --quick` OK |
| B — RTL smoke | https://github.com/nonont1010/bil-softcpu-rtl — `PASS: mmio MAGIC/VERSION/STATUS idle smoke` (Verilator 5.054) |

## Durable decisions

- Dispose → `chamber_ratify` → digest; monitor wraps, never bypasses.
- Monitor compile-time opt-in (`MONITOR=1` / `--features monitor`).
- RTL out-of-tree under `nonont1010`; stock bilkrnl verify never needs Verilator.
- License: GPL-3.0-or-later.

## Next steps (pick)

1. **RTL PARITY vectors** — halt / host_escape in `bil-softcpu-rtl` (still no stock verify dep).  
2. **Next sealed workload** — `cmp4` / `lenN` / `pack2` (WL-05).  
3. **Pause** — arc complete through Phase 5.

## Resume command

```bash
cd /home/bill/src/os/bilkrnl && git status -sb && ./scripts/verify.sh --quick
MONITOR=1 INTERACTIVE=1 ./scripts/run-qemu.sh   # jobs / blast sum4 / log / quit
make -C /home/bill/src/os/bil-softcpu-rtl/sim smoke
```
