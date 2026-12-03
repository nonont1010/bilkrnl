# 3A M5 — BilISA FPGA path (sim/synth first; no fake silicon)

> Sibling: `/home/bill/src/os/bil-softcpu-rtl` · exclusive BilISA synth/board ownership

**Goal:** Advance M5 without requiring a physical board: make BilISA **synthesizable** (BRAM-backed mem or banked pages), base-and-bound / dirty-page zeroize scaffolding, keep `bilisa-parity` green on a documented vector subset, SoftISA suites unchanged. Honest “no on-silicon” claims.

**Architecture:** Separate BilISA synth top (do not break SoftISA `make -C synth` / bridge). Prefer open-tools Yosys/nextpnr like SoftISA Phase B. XL array optional/stubbed if timeboxed.

**Exit:**
1. `make -C synth bilisa` (or equivalent) green OR clearly documented size/fail with a smaller `MAX_PAGES` that does synth.
2. `make -C sim bilisa-parity` still green (or documented subset + why).
3. SoftISA `parity` + `synth` (+ bridge) still green.
4. Docs: `docs/bilisa-status.md` / new `docs/bilisa-m5.md` + bilkrnl hub note (separate tiny PR OK).
5. Branch `feat/bilisa-m5-fpga` + PR as **nonont1010**.

## Constraints
- Dedicated worktree; do **not** regress SoftISA bridge/parity.
- Stock bilkrnl `verify.sh` never requires BilISA FPGA.
- No fake “ran on board” claims.
- SoftISA remains product default (ADR-0003).

## Tasks
1. Worktree from sibling `main`; BilISA BRAM/banked mem + synth Makefile target.
2. Dirty-page / zeroize path that can claim ZERO_VERIFIED semantics in sim.
3. Parity + SoftISA green; docs + PR.
