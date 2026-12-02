# SoftISA RTL Phase B — synthesis

> Sibling repo only: `/home/bill/src/os/bil-softcpu-rtl`

**Goal:** Move from Verilator PARITY-green sim toward open-tools synthesis: Yosys (+ nextpnr or documented vendor path), keep architectural MMIO behavior identical, document BRAM/`max_pages` limits.

**Exit:** `make -C synth` (or documented target) clean on a small FPGA/part; same `make -C sim parity` still green; `docs/` records resource usage and open bus decisions. No bilkrnl stock-verify dependency.
