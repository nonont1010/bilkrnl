# BilISA QEMU differential (host)

Optional `qemu-system-riscv32` path that maps guest RAM at physical `0` via
`-machine none,memory-backend=…` + `-device loader,…,addr=0`. This covers the
memory-bearing `v2_*_pass` RV32I prologues that need `DATA@0x100` — the layout
stock Spike refuses without `--no-dm --disable-dtb` (see sibling `../spike_diff/`).

For each case the harness:

1. Keeps the fixture page (so absolute loads hit guest data),
2. Overwrites the first non-RV32I / `SYSTEM` insn with `EBREAK`,
3. Runs the BilISA C oracle (`bil_bilisa.c`) and QEMU `-d in_asm,cpu`,
4. Compares `x1..x31` and PC at the first ebreak CPU dump.

Not compared: cycles, `out`, BKART2, custom-3 / full sealed pass, mem dumps.

Invoked by [`scripts/bilisa-qemu-diff.sh`](../../../scripts/bilisa-qemu-diff.sh) —
not part of `verify.sh --quick`. Missing QEMU → honest `SKIP` (exit 0).
`BILISA_QEMU_PROBE=1` probes prefixes without running QEMU.
