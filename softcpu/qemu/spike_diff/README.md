# BilISA Spike differential (host)

Builds a padded RV32 ELF for [Spike](https://github.com/riscv-software-src/riscv-isa-sim) and compares
the BilISA C oracle (`bil_bilisa.c`) with Spike `--log-commits` on the **RV32I prologue** of a
`bilisa/2` pass fixture (bytes up to the first custom opcode or `SYSTEM` insn). Cycles/out/BKART2 are
not compared.

Stock Spike cannot map RAM at physical `0` in this harness; the slice is linked at `0x8000`
(`BILISA_SPIKE_RAM_BASE`). Prefixes that load below that base are rejected (not faked green).

Invoked by [`scripts/bilisa-spike-diff.sh`](../../../scripts/bilisa-spike-diff.sh) — not part of
`verify.sh --quick`.

**Cases:** default `v2_rot4_pass`; `BILISA_SPIKE_ALL=1` runs [`cases.txt`](cases.txt) (seven
`v2_*_pass` manifest rows plus register-only `prefixes/*.bin` slices). Prefixes that need guest RAM
below `0x8000` are reported as unsupported (not faked green). Without Spike/gcc,
`BILISA_SPIKE_PROBE=1 BILISA_SPIKE_ALL=1` runs `--probe-only` on each case.

**QEMU:** `qemu-system-riscv32` is not implemented; see `docs/isa/PARITY.md` backlog.