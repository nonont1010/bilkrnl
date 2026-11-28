# Milestone 1D — SoftISA FPGA / RTL (out-of-tree)

**Status:** Planning. No HDL in bilkrnl. Sibling scaffold: [bil-softcpu-rtl](https://github.com/nonont1010/bil-softcpu-rtl) (not part of stock `verify.sh`).
**Depends on:** 1C SoftISA contracts — [`1c-softcpu.md`](1c-softcpu.md), [`softcpu/DEVICE.md`](../../softcpu/DEVICE.md), [`softcpu/PARITY.md`](../../softcpu/PARITY.md), [`docs/SOFTISA.md`](../SOFTISA.md).
**Also:** [`next-arc.md`](next-arc.md) Phase 4.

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
3. Verilator or cocotb TB driven by PARITY fixtures (classic six + policy/rev4/rot4/sum4 as capacity allows).
4. Optional DPI co-sim against `bil_isa.c` for differential `STEP` checks.

**Exit:** pinned digests match for the fixture set claimed in the sibling README.

### B — Synthesis (open tools)

1. Yosys (+ nextpnr or vendor flow) for a small target.
2. Architectural one-step may be multi-cycle microsequence if MMIO-visible behavior is identical.
3. Early boards may reduce `HW_CAPS.max_pages` if BRAM-limited — document the cap; images must fit.

**Exit:** synth clean + same sim vectors still green.

### C — Board bring-up

1. Choose SoC/FPGA + bus (open — see below).
2. Map aperture so guest MAGIC (`0x314C4942`) probe works (base may differ from QEMU `0x0c000000`; document + DTB/property).
3. Load → run → read digests → zeroize; only then wire bilkrnl.efi / host driver.
4. Keep opt-in like `SOFTCPU=1`.

## Open decisions (record here when chosen)

| Decision | Options | Status |
|----------|---------|--------|
| Bus | AXI-Lite / Wishbone / APB | **TBD** |
| Host fabric | LiteX+VexRiscv / bare softcpu / PCIe endpoint | **TBD** |
| Board | — | **TBD** |
| SHA-256 | Soft RTL / hard crypto / offload (must still publish digests) | Soft first |
| Early `max_pages` | Full 256 vs BRAM-limited | Allow reduce if documented |
| License | Align with GPL-3.0-or-later vs dual | Prefer GPL-3.0-or-later |
| `VERSION` freeze | Still `0x0001_0000` draft | Until PARITY suite green on RTL |

## Layout (sibling repo)

```text
bil-softcpu-rtl/
  README.md          # points at bilkrnl DEVICE/PARITY/SOFTISA
  docs/              # bus map, HW_CAPS limits, board notes
  rtl/               # SoftISA + mmio + sha256 (stubs → real SV)
  tb/                # Verilator/cocotb + fixture JSON/hex
  sim/               # build scripts
  synth/             # later
  CONTRACTS.md       # pin bilkrnl commit / PARITY revision
```

## Acceptance (milestone)

1. [ ] `1d-fpga.md` (this file) + link from 1C item 6
2. [ ] Sibling repo scaffold exists with README + CONTRACTS
3. [ ] Sim plan written; at least one smoke TB path documented
4. [ ] No bilkrnl stock-verify dependency on RTL

## Explicit non-goals

- Shipping bitstreams inside bilkrnl
- Inventing ratify MMIO
- Replacing QEMU softcpu before digests match
