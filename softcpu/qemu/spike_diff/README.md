# BilISA Spike differential (host)

Builds a padded RV32I ELF for [Spike](https://github.com/riscv-software-src/riscv-isa-sim) and compares
the BilISA C oracle (`bil_bilisa.c`) with Spike `--log-commits` on the **RV32I prologue** of a
`bilisa/2` pass fixture (bytes up to the first custom opcode or `SYSTEM` insn). Cycles/out/BKART2 are
not compared.

**Memory maps**

| Prefix kind | Spike flags | Link | Stop |
| :--- | :--- | :--- | :--- |
| Register-only (no abs load below `0x8000`) | stock `-m0x8000:…` | `link_spike.ld` @ `0x8000` | `EBREAK` (debug module) |
| Memory-bearing (`DATA@0x100`, etc.) | `--no-dm --disable-dtb -m0x0:… --instructions=N` | `link_low.ld` @ `0` | `jal x0,0` spin (EBREAK without DM restarts at 0) |

Stock Spike maps the debug module at `[0,0x1000)`, so RAM@0 needs `--no-dm`. The fixture page is
preserved for low-map cases so absolute loads hit guest data. BilISA always sees `EBREAK→Halt` on
the matching architectural register state.

Invoked by [`scripts/bilisa-spike-diff.sh`](../../../scripts/bilisa-spike-diff.sh) — not part of
`verify.sh --quick`.

**Cases:** default `v2_rot4_pass`; `BILISA_SPIKE_ALL=1` runs [`cases.txt`](cases.txt) (seven
`v2_*_pass` manifest rows plus register-only `prefixes/*.bin` slices). Without Spike/gcc,
`BILISA_SPIKE_PROBE=1 BILISA_SPIKE_ALL=1` runs `--probe-only` on each case.

**QEMU:** see [`../qemu_diff/`](../qemu_diff/) / `scripts/bilisa-qemu-diff.sh` for an independent
`qemu-system-riscv32` RAM@0 path (`-machine none`).
