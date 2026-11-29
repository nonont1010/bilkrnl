---
status: COMPLETE — Phase 3 L1 + RTL sim; push under nonont1010
next: optional Phase 5 converge — `cd /home/bill/src/os/bilkrnl && ./scripts/verify.sh --quick`
depends: [bil-softcpu-rtl]
---

# Checkpoint — bilkrnl — 2026-11-28

**Status:** COMPLETE  
**Branch:** `main`

## Goal (user words)

Save Phase 3 + RTL execute plan; run Track A and Track B in parallel subagents.

## Plan artifact

[`docs/roadmap/phase3-rtl-execute.md`](roadmap/phase3-rtl-execute.md) — both tracks accepted.

| Track | Result |
|-------|--------|
| A — L1 primitives | `policy_store` / `attestation` / `job` in bilkrnl-core; monitor `jobs`/`log`; 8 unit tests; `verify.sh --quick` OK |
| B — RTL sim | https://github.com/nonont1010/bil-softcpu-rtl — SV + Verilator TB; smoke needs `verilator` |

## Durable decisions

- C `bil_isa.c` = sole in-tree 1C SoftISA body; Rust `softcpu` = MMIO wrap of `Vm`.
- Dual-marker greps: `chamber: RATIFIED` (space) ≠ `chamber:<name>:`.
- Monitor is **compile-time opt-in**; stock verify builds without `monitor`.
- RTL **out-of-tree**; stock verify never needs Verilator.
- License: GPL-3.0-or-later.

## Next steps (exact; pick one)

1. **Install Verilator** and run `make -C /home/bill/src/os/bil-softcpu-rtl/sim smoke`.  
2. **Phase 5** converge demo (optional) — monitor + jobs + attestation narrative.  
3. Archive/delete leftover `bsommers/bil-softcpu-rtl` if still present.

## Resume command

```bash
cd /home/bill/src/os/bilkrnl && git status -sb && ./scripts/verify.sh --quick
# RTL smoke (needs verilator):
#   make -C /home/bill/src/os/bil-softcpu-rtl/sim smoke
```
