# SoftISA Phase C — bus wrap / bring-up progress (no board required)

> Sibling: `/home/bill/src/os/bil-softcpu-rtl` · exclusive SoftISA bus/pin ownership

**Goal:** Advance Phase C without requiring physical silicon: integrate a **real** registered-request bridge (promote sketch), keep SoftISA parity green, improve pin/synth path toward HX8K, update board-bringup docs with honest “no board yet” status.

**Exit:**
1. Bridge SV integrated (or under `rtl/` with synth/sim path documented) — not forever stuck in `rtl/sketch/` only.
2. SoftISA `make -C sim parity` green; synth still green (or documented if bridge-only TB).
3. `docs/board-bringup.md` + open-decisions updated (C checklist progress).
4. Branch + PR; optional bilkrnl `1d-fpga.md` note via separate tiny PR.

## Constraints
- Dedicated worktree `feat/softisa-phase-c-bus` — **do not** edit `bil_bilisa_*.sv` / BilISA TB.
- No fake “ran on board” claims.
- Prefer Wishbone- or plain-registered wrapper matching `docs/bus-registered-request.md`.
- `gh` as `nonont1010`.

## Tasks
1. Worktree from sibling `main`; implement `bil_softcpu_req_bridge` from sketch; wire TB or synth wrapper.
2. Pin/PCF progress + README; keep unconstrained default synth if needed.
3. Docs checklist C1–C8 progress marks; PR.
