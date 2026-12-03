# Milestone 1D — SoftISA FPGA / RTL (out-of-tree)

**Status:** Phase A sim **and** Phase B open-tools synth **green** out-of-tree (2026-12-02). Phase C **planning** ([#3](https://github.com/nonont1010/bil-softcpu-rtl/pull/3)) + **registered-request bridge** ([#6](https://github.com/nonont1010/bil-softcpu-rtl/pull/6): `bridge-parity` / `synth bridge`) landed — **no physical board / on-silicon claim yet**. No HDL in bilkrnl. **1C SoftCPU live closed** — opt-in `SOFTCPU=1` greps all **seven** sealed chamber jobs (`policy` … `pack2`); see [`1c-softcpu.md`](1c-softcpu.md) and Phase 1 in [`next-arc.md`](next-arc.md).
**Sibling:** [bil-softcpu-rtl](https://github.com/nonont1010/bil-softcpu-rtl) — PARITY [#1](https://github.com/nonont1010/bil-softcpu-rtl/pull/1); synth [#2](https://github.com/nonont1010/bil-softcpu-rtl/pull/2); Phase C docs [#3](https://github.com/nonont1010/bil-softcpu-rtl/pull/3); bus bridge [#6](https://github.com/nonont1010/bil-softcpu-rtl/pull/6). Not part of stock `verify.sh`. Next: physical board bring-up / fabric choice / `VERSION` freeze.
**Depends on:** 1C SoftISA contracts — [`1c-softcpu.md`](1c-softcpu.md), [`softcpu/DEVICE.md`](../../softcpu/DEVICE.md), [`softcpu/PARITY.md`](../../softcpu/PARITY.md), [`docs/SOFTISA.md`](../SOFTISA.md).
**Also:** [`next-arc.md`](next-arc.md) Phase 4 · **BilISA RTL later** — [`3a-bilisa-crucible-evolution.md`](3a-bilisa-crucible-evolution.md) **M4** (in-order RV32I BilISA + retire accounting) and **M5** (FPGA board) are a separate out-of-tree arc; **this milestone (1D) ports SoftISA + MMIO first** from `bil_isa.c`, not BilISA/`bil_bilisa.c`.

## Goal

Provide a hardware SoftISA + MMIO body that publishes the same digests as `bil_isa.c` / `Vm` for pinned `PARITY.md` fixtures, then (later) map it onto an FPGA so a guest can MAGIC-probe the aperture like QEMU `bil-softcpu`.

## Non-negotiable

- Observable semantics match SoftISA datasheet + DEVICE register map.
- Device **never** sees `RatifySpec`; chamber ratification stays in software.
- Stock bilkrnl `./scripts/verify.sh` **must not** require RTL, vendor tools, or bitstreams.
- Prefer porting from **C `bil_isa.c`**, not from Rust `Vm` (C is the sole in-tree 1C body).

## Phases

### A — Simulation (no board)

1. SystemVerilog SoftISA core + MMIO register file.
2. SHA-256 path for `CODE_DIGEST` / `OUT_DIGEST` (soft core OK initially).
3. Verilator or cocotb TB driven by **seven sealed chamber fixtures** in [`PARITY.md`](../../softcpu/PARITY.md) (`policy_pass`, `rev4_pass`, `rot4_pass`, `sum4_pass`, `cmp4_pass`, `lenN_pass`, `pack2_pass`) — the same images `SOFTCPU=1` ratifies in-tree. Add classic **unit** vectors (`halt`, `budget_exceed`, `host_escape_e0`, `out_fill_*`, `mem_oob`, `policy_fail`) as TB capacity grows; do **not** treat “classic six unit only” as the RTL exit bar.
4. Optional DPI co-sim against `bil_isa.c` for differential `STEP` checks.

**Exit:** pinned digests match for the fixture set claimed in the sibling README (chamber seven + agreed unit rows).

### B — Synthesis (open tools)

1. Yosys (+ nextpnr or vendor flow) for a small target.
2. Architectural one-step may be multi-cycle microsequence if MMIO-visible behavior is identical.
3. Early boards may reduce `HW_CAPS.max_pages` if BRAM-limited — document the cap; images must fit.

**Exit:** synth clean + same sim vectors still green.

### C — Board bring-up

1. Choose SoC/FPGA + bus (open — see below). **Planning:** provisional HX8K + registered-request bridge sketch in sibling `docs/board-bringup.md` / `docs/bus-registered-request.md` (PR [#3](https://github.com/nonont1010/bil-softcpu-rtl/pull/3)); fabric choice still TBD.
2. Map aperture so guest MAGIC (`0x314C4942`) probe works (base may differ from QEMU `0x0c000000`; document + DTB/property).
3. Load → run → read digests → zeroize; only then wire bilkrnl.efi / host driver.
4. Keep opt-in like `SOFTCPU=1`.

**Planning exit (docs-only):** pin stub + acceptance checklist C1–C8 in sibling; parity/synth still green. **Physical exit** still open.

## Open decisions (record here when chosen)

| Decision | Options | Status |
|----------|---------|--------|
| Bus | AXI-Lite / Wishbone / APB | **TBD** |
| Host fabric | LiteX+VexRiscv / bare softcpu / PCIe endpoint | **TBD** |
| Board | — | **TBD** |
| SHA-256 | Soft RTL / hard crypto / offload (must still publish digests) | Soft first |
| Early `max_pages` | Full 256 vs BRAM-limited | Allow reduce if documented |
| License | Align with GPL-3.0-or-later vs dual | Prefer GPL-3.0-or-later |
| `VERSION` freeze | Still `0x0001_0000` draft | PARITY suite green on RTL — freeze when bilkrnl agrees this is the gate |

## Sibling repo status (2026-12-01)

Per [bil-softcpu-rtl](https://github.com/nonont1010/bil-softcpu-rtl) PR [#1](https://github.com/nonont1010/bil-softcpu-rtl/pull/1) / `docs/parity-status.md`:

| Area | State |
|------|--------|
| Layout | `rtl/`, `tb/`, `sim/`, `synth/`, `docs/`, `CONTRACTS.md` |
| Smoke | `make -C sim smoke` — Verilator MMIO probe (`MAGIC`/`VERSION`/`HW_CAPS`, `STATUS==Idle`) |
| PARITY | `make -C sim parity` — chamber seven + unit rows; digests vs `PARITY.md`; ZERO_VERIFIED after dispose |
| Synth | `make -C synth` — sv2v → Yosys `synth_ice40` → nextpnr HX8K (`MAX_PAGES=2`); ECP5 size via `ecp5-stat`; see `docs/synth-status.md` |
| Phase C docs | Board bring-up plan, pin stub, bus sketch — sibling PR [#3](https://github.com/nonont1010/bil-softcpu-rtl/pull/3) (2026-12-02) |
| Open | Physical board bring-up; bus fabric choice; DPI co-sim; `VERSION` freeze; fail twins |

## Layout (sibling repo)

```text
bil-softcpu-rtl/
  README.md          # points at bilkrnl DEVICE/PARITY/SOFTISA
  CONTRACTS.md       # pin bilkrnl commit / PARITY revision
  docs/              # bus map, HW_CAPS limits, board notes
  rtl/               # SoftISA + mmio + sha256 (stubs → real SV)
  tb/                # Verilator/cocotb + fixture JSON/hex
  sim/               # build scripts + run-smoke.sh
  synth/             # later
```

## Acceptance (milestone)

1. [x] `1d-fpga.md` (this file) + link from 1C item 6
2. [x] Sibling repo scaffold exists with README + CONTRACTS
3. [x] Sim plan written; smoke TB path documented in sibling README
4. [x] PARITY chamber vectors green out-of-tree (seven jobs + agreed unit rows) — sibling PR #1 (2026-12-01)
5. [x] No bilkrnl stock-verify dependency on RTL
6. [x] Open-tools synth clean + same sim vectors still green — sibling PR #2 (2026-12-02)
7. [x] Phase C planning (board docs + pin stub + bus sketch) — sibling PR #3 (2026-12-02); physical board still open

## Explicit non-goals

- Shipping bitstreams inside bilkrnl
- Inventing ratify MMIO
- Replacing QEMU softcpu before digests match
- BilISA / RV32I Crucible RTL (3A M4/M5) — parallel track, not a substitute for 1D