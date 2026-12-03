# Full Spike / QEMU differential (BilISA)

> Repo: `/home/bill/src/os/bilkrnl` only

**Goal:** Push beyond prologue-only Spike: more eligible cases and/or a QEMU `qemu-system-riscv32` path that can map low guest RAM; honest SKIP when tools missing. Never fake green. SoftISA/`bil_isa.c` untouched; stock `--quick` unchanged unless adding opt-in only.

**Exit:**
1. Documented expansion in `softcpu/qemu/spike_diff/` and/or new QEMU harness.
2. `BILISA_SPIKE_PROBE=1` / live Spike still honest; more cases runnable **or** clear QEMU prototype that runs ≥1 full `v2_*_pass` vs C oracle register/mem end-state.
3. `docs/isa/PARITY.md` + spike README updated; `./scripts/verify.sh --quick` still OK.
4. Branch `sdd/bilisa-spike-qemu` + PR (`gh` as `nonont1010`).

## Constraints
- Dedicated bilkrnl worktree; do not edit SoftISA RTL sibling.
- Prefer linker/map fixes (RAM@0 or QEMU machine) over rewriting guest images.
- If full QEMU is too large, land a minimal smoke + backlog with working Spike improvements.

## Tasks
1. Worktree from bilkrnl `main`; audit why 6 cases need RAM@0; try QEMU user/system or Spike memory map fix.
2. Expand harness; tests/docs.
3. verify --quick; PR.
