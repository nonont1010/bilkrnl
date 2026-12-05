# Research spike — FPGA development boards for SoftISA / BilISA

**Date:** 2026-12-03 (updated 2026-12-05: §12, RV64 + systolic pass)  
**Status:** Recommendations for purchasing / Phase C + M5 board choice  
**Audience:** bilkrnl controller (Non)  
**Sibling evidence:** [bil-softcpu-rtl](https://github.com/nonont1010/bil-softcpu-rtl) SoftISA HX8K synth (~97% LC), BilISA ECP5-45F P&R green @ 12 MHz (`bilisa-ecp5`, pin-light wrap)

## 1. Question

What development board(s) should we buy to develop and bring up the SoftISA MMIO device and the BilISA (`bilisa/2`) Crucible CPU on real silicon, while staying aligned with the out-of-tree open-tools flow (Yosys + nextpnr + Verilator) and without forcing vendor IDEs into stock `verify.sh`?

## 2. Constraints from this project (non-negotiable)

| Constraint | Implication for boards |
|------------|------------------------|
| SoftISA first (ADR-0003); BilISA parallel | Prefer one board that can host SoftISA now and BilISA later, or a cheap SoftISA board + one BilISA-capable board |
| Open tools already green | Prefer **IceStorm / Trellis** (iCE40 / ECP5). Gowin (Apicula) is OK as secondary. Avoid depending on Vivado/Quartus for the default path |
| SoftISA HX8K synth | ~97% LC @ `MAX_PAGES=2` — **almost full** on iCE40-HX8K; little headroom for LiteX + VexRiscv on the same die |
| BilISA HX8K | **Does not fit** (~27k LC vs 7.6k) |
| BilISA ECP5-45F | P&R **PASS @ 12 MHz** on pin-light `bil_bilisa_fpga_top` (~13.5k LUT4, 13× DP16KD, Fmax ~14 MHz) — unconstrained, no board claim yet |
| Host model | Guest MAGIC-probes 64 KiB MMIO; host is LiteX / bare / RPi / soft CPU — **TBD** |
| Stock bilkrnl | Must never require FPGA tools or bitstreams |

**Design implication:** SoftISA-on-HX8K alone is viable for *device* bring-up with a tiny host (UART bitbang / RPi SPI / bare TB), but **not** for “SoftISA + Linux-capable LiteX SoC on one HX8K.” BilISA needs **ECP5-class** (45F minimum; 85F preferred for headroom + LiteX).

## 3. Evaluation criteria

1. **Toolchain maturity** — nextpnr + openFPGALoader + LiteX board target.  
2. **LUT / BRAM headroom** vs measured SoftISA / BilISA sizes.  
3. **Host story** — soft RISC-V (VexRiscv) vs external CPU (RPi / PC USB) vs PCIe.  
4. **DRAM** — helpful for LiteX Linux experiments; not required for SoftISA PARITY digests.  
5. **Availability / price (street, late 2026)** — Mouser / Crowd Supply / AliExpress; prices approximate and move.  
6. **Docs & community** — blinky → LiteX → JTAG in one afternoon.  
7. **Honesty** — no “on-silicon SoftISA/BilISA” claim until MAGIC → digests → zeroize on that board.

## 4. Board landscape (focused)

### 4.1 Tier A — Open-toolchain first-class

| Board | FPGA | ~Logic | DRAM | ~Price | LiteX | Fit vs us |
|-------|------|--------|------|--------|-------|-----------|
| **ULX3S** (Radiona) | ECP5 **12F / 45F / 85F** | 12k–84k | 32 MB SDRAM | ~€136 (12F) / ~€217 (85F) @ Mouser | Yes (`radiona_ulx3s`) | **Best single board** for SoftISA+host and BilISA |
| **OrangeCrab** | ECP5 25F / 85F | 24k–84k | DDR3L | ~$120–130 (scarce; mfr discontinued) | Yes | Excellent form-factor; supply risk |
| **ButterStick** (GSD) | ECP5 | mid/large | DDR | varies | Yes (`gsd_butterstick`) | Strong LiteX story; check stock |
| **Colorlight i5 / i9** | ECP5 25F / larger | 25k+ | 8 MB+ SDRAM | ~$35–60 (Ali) | Yes (`colorlight_i5`) | Cheap ECP5; LED-card quirks; great value |
| **iCEBreaker** (1BitSquared) | iCE40 **UP5K** (current) | ~5k LUT + SPRAM | none | ~€69 / ~$80 | Yes | Great learning board; **not** HX8K — SoftISA HX8K bitstream not drop-in |
| **UPduino v3** | UP5K | ~5k + SPRAM | none | ~$25 | Limited | Cheap IceStorm; too small for SoftISA HX8K build |
| **Devantech iceFUN / IceWerx** | **HX8K** | 7680 LC | none | ~$30–40 | Weak | Matches **current SoftISA synth part**; tiny host only |
| **Lattice HX8K breakout** | HX8K-CT256 | 7680 | none | Lattice EVB pricing | Weak | Same die as `make -C synth` |

### 4.2 Tier B — Open but secondary (Apicula / experimental)

| Board | FPGA | Notes |
|-------|------|-------|
| **Sipeed Tang Nano 9K / 20K** | Gowin | Cheap HDMI toys; Apicula; not our current synth target |
| **Cologne Chip GateMate EVB** | GateMate | Growing nextpnr support; immature for Crucible path |

### 4.3 Tier C — Powerful but wrong default toolchain

| Board | FPGA | Notes |
|-------|------|-------|
| Digilent Arty A7 / Nexys | Artix-7 | Vivado-first; Project X-Ray experimental — fine later, not Phase C default |
| Zynq / PYNQ | Zynq-7000 | Hard ARM + PL; overkill and vendor-locked for SoftISA parity |
| Intel / Altera Cyclone | — | No production open bitstream path |

**Do not buy Tier C as the primary SoftISA/BilISA bring-up board** unless you explicitly want a dual-track Vivado experiment.

## 5. Matching boards to bilkrnl milestones

### SoftISA Phase C (physical)

Need: MAGIC probe @ documented base, load→run→digests→zeroize, `MAX_PAGES≥1` (synth default 2).

| Approach | Board | Pros | Cons |
|----------|-------|------|------|
| **A. Match synth die** | HX8K breakout / iceFUN | Bitstream closest to CI; cheapest HX8K | No room for LiteX; host must be external |
| **B. Jump to ECP5** | ULX3S-45F/85F or Colorlight i5 | SoftISA re-target once; host CPU on-chip; BilISA later | Retarget SoftISA `DEVICE`/`MAX_PAGES`; leave HX8K as CI canary |

**Recommendation:** Prefer **B** for day-to-day bring-up; keep **HX8K in CI** (`make -C synth`) as the small-die regression. SoftISA at 97% on HX8K is a *warning*, not a place to grow a SoC.

### BilISA M5 (physical)

Need: ECP5-class, pin constraints, host that can stream image bytes and read digests (LiteX CSR / Wishbone / UART protocol).

| Board | Verdict |
|-------|---------|
| ULX3S-**85F** | **Primary buy** — headroom for BilISA + VexRiscv + LiteScope |
| ULX3S-45F | Acceptable if budget-bound (matches current P&R part) |
| Colorlight i5 (25F) | Risky for BilISA+LiteX; OK for SoftISA-only experiments |
| OrangeCrab 85F | Great if you can still source; don’t plan a fleet on it |
| iCE40 anything | **No** for BilISA |

## 6. Host / bus architecture (board choice drives this)

Open decisions today: AXI-Lite vs Wishbone vs APB; LiteX vs bare vs PCIe.

| Pattern | Boards | When to use |
|---------|--------|-------------|
| **LiteX + VexRiscv + Wishbone CSR** | ULX3S, OrangeCrab, ButterStick, Colorlight | Default for “guest sees MAGIC like QEMU” without a PCIe card |
| **External RPi / PC USB-UART bitbang** | HX8K breakout, iceFUN | Fastest SoftISA-only bring-up; no soft CPU |
| **PCIe endpoint** | LiteFury / Acorn CLE (Artix) | Later; vendor tools or experimental X-Ray |

**Recommendation:** Standardize on **LiteX + Wishbone** on an **ECP5 ULX3S**, wrapping SoftISA `bil_softcpu_req_bridge` / BilISA FPGA wrap as a Wishbone slave at a documented base (not necessarily QEMU’s `0x0c000000`).

## 7. Recommended purchase list

### Buy now (one kit)

1. **ULX3S with ECP5-85F** (Radiona / Mouser CS-ULX3S-03) — ~€217  
   - SoftISA retarget + BilISA + LiteX headroom  
   - SDRAM for future Linux-on-LiteX experiments (optional, not required for digests)

### Optional second board (cheap SoftISA / teaching)

2. **Devantech iceFUN or IceWerx (HX8K)** — ~$30–40  
   - Validates the exact HX8K synth path on silicon  
   - External host (RPi) for MAGIC MMIO

### Do **not** buy first

- Tang Nano as the main Crucible board (wrong family for our Makefile today)  
- Arty / Zynq as the SoftISA default (toolchain split)  
- OrangeCrab as the *only* ECP5 (supply discontinued at 1BitSquared)

### Nice later

- Colorlight i5 + PMOD base — spare SoftISA/ECP5 node for ~$40  
- ButterStick — if ULX3S stock fails and you want DDR + LiteX

## 8. Decision matrix (summary)

| Goal | Board | Priority |
|------|-------|----------|
| One board to rule SoftISA + BilISA + soft host | **ULX3S-85F** | **P0** |
| Match CI HX8K bitstream on silicon | iceFUN / IceWerx / Lattice HX8K EVB | P1 |
| Cheapest ECP5 tinkering | Colorlight i5 | P2 |
| Feather / portable ECP5 | OrangeCrab (if in stock) | P2 |
| Vivado / hard ARM experiments | Arty / PYNQ | P3 (explicit dual-track) |

## 9. Suggested next engineering steps (after purchase)

1. Merge / land ECP5 P&R docs; add `ulx3s` pin constraint stub + LiteX platform note in sibling.  
2. SoftISA: `synth_ecp5` + nextpnr for ULX3S package; document `MAX_PAGES` / clock.  
3. Minimal host: LiteX BIOS or bare Wishbone master that runs chamber `policy_pass` and prints digests over UART.  
4. Only then: constrained pins, DTB/`mmio-base`, and an opt-in `SOFTFPGA=1` path — still outside stock verify.  
5. BilISA: map `bil_bilisa_fpga_top` CSRs; run `v2_rot4_pass` on board; keep digests path-tagged.

## 10. Risks and open questions

| Risk | Mitigation |
|------|------------|
| SoftISA retarget to ECP5 churns pin/timing | Keep HX8K CI job forever; ECP5 is “board” profile |
| ULX3S lead times | Colorlight i5 as interim SoftISA ECP5 |
| BilISA Fmax ~14 MHz | 12 MHz board clock OK; don’t chase GHz — digests are tariff-time |
| LiteX learning curve | Start with UART + CSR peek/poke before VexRiscv Linux |
| Buying UP5K thinking it’s HX8K | Read the silkscreen — iCEBreaker V1.1 is UP5K |

## 11. Bottom line

**Buy a ULX3S-85F as the primary development board.** It is the only common, in-stock, open-toolchain board that comfortably covers SoftISA bring-up *with* an on-chip host **and** BilISA M5 P&R headroom. Keep an HX8K module only if you want silicon parity with the existing SoftISA CI synth. Defer Artix/Zynq until you deliberately accept a vendor-tool second track.

## 12. Update 2026-12-05 — boards for RV64 + XL systolic, and a QEMU link

**Question:** which orderable board best tests the `bilisa64/draft` RV64 extensions (M/A/C) and XL (XL_GFX + XL_SYS tile v2 / `0xD002` systolic draft), with the board's chamber reachable from QEMU?

**Sizing (estimate, not measured).** Today's RTL is RV32 `bilisa/2`: ~13.5k LUT4 on ECP5-45F, plus a 4×4 int8 weight-stationary PE array (`bil_bilisa_xl_array.sv`) that is sim-only. **No RV64 RTL exists yet.** An RV64 core with M/A/C, XL_GFX f32 maths and the tile is estimated at **~35–60k LUT4 and a few dozen hard multipliers**. Writing that core, not the board, is the long pole.

| Board | Where / price (late 2026, verify before ordering) | Size | Host / QEMU link | Verdict |
|-------|------|------|------|---------|
| **ULX3S-85F** | Crowd Supply $235, listed in stock; Mouser stock varies; Lectronz out of stock | 84k LUT4, 156 MULT18, 32 MB SDRAM | USB-UART (LiteX UARTbone, up to ~3 Mbaud) | **Buy.** Same open flow as §4.1; ECP5 P&R already green; LiteX target |
| Digilent Arty A7-100T | DigiKey / Hackster ~$299 | ~101k logic cells, 240 DSP48, 256 MB DDR3 | 100 Mb Ethernet (Etherbone) | Best step up if the RV64 core overflows 84k LUT4. Vivado for reliable builds; openXC7 targets the 100T but is young |
| QMTech Wukong A7-100T | AliExpress ~$100 (old, unverified price) | Same die as Arty, GbE | Etherbone | Cheapest Artix with a LiteX target; thin docs, check board revision |
| Sipeed Tang Console / Mega 138K | Sipeed $99–119; AliExpress ~$102; Newegg ~$190 | 138k LUT4, ~300 DSP, DDR3; PCIe on Mega Pro | PCIe or USB | Most logic per dollar, but apicula/nextpnr-himbaechel still had routing bugs on GW5AST-138 in Nov 2026. Second board, not first |
| Used Acorn CLE-215+ / NiteFury | eBay €60–100 (discontinued) | Artix-200T, M.2 PCIe Gen2 x4 | LitePCIe | Only for PCIe passthrough into QEMU; open tools reported non-functional on the 200T (2023) ⇒ Vivado |
| Colorlight i9 (ECP5-45F) | AliExpress, cheap | 44k LUT4 | Ethernet | Probably too small for RV64 + XL; fine as a spare |
| iCEBreaker / Tang Primer 25K / any iCE40 | — | too small | — | Skip |

Shops checked: Adafruit had no relevant FPGA board; no Elecrow FPGA boards were found; no US Amazon listing was found for these boards (Tang boards appear on Walmart / Newegg / Amazon India at reseller markups); AliExpress is the real source for Colorlight, QMTech and Sipeed.

**QEMU link plan.** Keep the existing QEMU `bilisa64` device model as the front end and add a backend that forwards its register reads/writes to the board's Wishbone bus through LiteX `litex_server` (UARTbone on ULX3S, Etherbone on Arty). LiteX's published QEMU↔Verilator co-simulation bridges MMIO over TCP the same way, so the bridge can be built and tested against the Verilator sim (sibling `litex-vex-chamber`) before any board arrives. PCIe/VFIO passthrough is a later upgrade.

**Order of work:** (1) order the ULX3S-85F; (2) run a synth-only size check (Yosys `synth_ecp5`) of the first RV64 core — if it overflows 84k LUT4, move to the Arty A7-100T or Tang 138K; (3) build the QEMU → `litex_server` bridge against Verilator first. Same honesty rule as §3: no on-silicon claim until MAGIC → digests → zeroize pass on the board.

**Sources (2026-12-05 pass):**
[Crowd Supply ULX3S](https://crowdsupply.com/radiona/ulx3s) ·
[Mouser Radiona](https://mouser.co.uk/c/?m=Radiona) ·
[Lectronz ULX3S-85F](https://lectronz.com/products/ulx3s-85f-v3-1-8) ·
[DigiKey Arty A7-100T](https://www.digikey.com/en/products/detail/digilent-inc/410-319-1/9445912) ·
[QMTech Wukong](https://github.com/ChinaQMTECH/QM_XC7A100T_WUKONG_BOARD) ·
[Hackster: Tang Console](https://www.hackster.io/news/sipeed-takes-on-the-mighty-mister-with-its-tang-console-fpga-development-board-112a417b3ec6) ·
[CNX: Tang Console](https://www.cnx-software.com/2025/05/27/sipeed-tang-console-a-gowin-gw5ast-gw5at-board-with-60k-or-138k-lut-for-fpga-development-and-retro-gaming/) ·
[apicula GW5AST-138 routing issue](https://github.com/YosysHQ/apicula/issues/636) ·
[openXC7](https://github.com/openXC7) ·
[Libre-SOC XC7A200T bug](https://bugs.libre-soc.org/show_bug.cgi?id=1004) ·
[LiteX on Acorn CLE-215](https://github.com/enjoy-digital/litex/wiki/Use-LiteX-on-the-Acorn-CLE-215) ·
[LiteX QEMU co-sim](https://enjoy-digital.github.io/posts/qemu-litex-cosim/) ·
[Renode + Etherbone](https://renode.readthedocs.io/en/latest/tutorials/fomu-example.html) ·
[1BitSquared FPGA shop](https://1bitsquared.com/collections/fpga)

## Sources

- Project docs: `docs/roadmap/1d-fpga.md`, sibling `docs/board-bringup.md`, `docs/bilisa-m5.md`, ADR-0003  
- Measured: SoftISA HX8K ~97% LC; BilISA `bilisa-ecp5` LFE5U-45F PASS @ 12 MHz (Linux build host, 2026-12-03)  
- [FPGA Guide — open-source ecosystem](https://www.fpgaguide.com/vendors/opensource/)  
- [LiteX boards](https://github.com/litex-hub/litex-boards)  
- [YosysHQ nextpnr](https://github.com/YosysHQ/nextpnr/)  
- [Darren Wise FPGA board comparison](https://darrenwise.co.uk/FPGA_Comparison.html) (prices indicative)  
- Mouser listings (ULX3S / iCEBreaker, Dec 2026) — prices in €, stock fluctuates  
- OrangeCrab hardware (GSD); 1BitSquared shop (OrangeCrab discontinued)

## See also

- [`docs/roadmap/1d-fpga.md`](../roadmap/1d-fpga.md)  
- [`docs/roadmap/3a-bilisa-crucible-evolution.md`](../roadmap/3a-bilisa-crucible-evolution.md)  
- Sibling [bil-softcpu-rtl#8](https://github.com/nonont1010/bil-softcpu-rtl/pull/8) (ECP5 P&R fit)
