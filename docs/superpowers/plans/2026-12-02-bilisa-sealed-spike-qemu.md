# Sealed full Spike / QEMU differential (custom-3)

> Repo: `/home/bill/src/os/bilkrnl` only

**Goal:** Move past prologue-only: run **full** `v2_*_pass` (or a clear majority) through Spike and/or QEMU with a **custom-3 trap shim / extension** so `bil.weaken` / `bil.out` / `bil.out_buf` / `ebreak` match the C oracle on architectural end-state (regs + PC at minimum; mem/`state_digest` if feasible). Never fake green. Stock `--quick` unchanged.

**Architecture:** Prefer QEMU TCG helper or Spike custom extension / proxy that dispatches custom-3 to the same semantics as `bil_bilisa.c` (or single-steps via oracle). Prologue path stays as regression.

**Exit:**
1. At least **one** full sealed `v2_*_pass` green on Spike **or** QEMU vs C (not truncated prologue). Prefer ≥3 of seven SoftISA-port pass jobs.
2. Honest SKIP without tools; probe mode updated.
3. `docs/isa/PARITY.md` backlog item 1 checked or honestly partial.
4. `./scripts/verify.sh --quick` OK.
5. Branch `sdd/bilisa-sealed-diff` + PR as **nonont1010**.

## Constraints
- Dedicated bilkrnl worktree; no SoftISA `bil_isa.c` churn; no sibling RTL edits.
- Do not claim BKART2/cycles match unless actually compared.
- `v2_policy_pass` CFG-escape: fix or keep unsupported with reason.

## Tasks
1. Worktree; design trap shim (QEMU and/or Spike).
2. Implement + cases; verify.
3. Docs + PR.
