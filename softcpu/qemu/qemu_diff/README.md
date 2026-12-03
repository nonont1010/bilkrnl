# BilISA QEMU differential (host)

Optional `qemu-system-riscv32` path that maps guest RAM at physical `0` via
`-machine none,memory-backend=…` + `-device loader,…,addr=0`. Covers memory-bearing
`v2_*_pass` images that need `DATA@0x100`.

**Modes**

| Mode | Env | What runs |
| :--- | :--- | :--- |
| Prologue (default) | — | RV32I prefix; spin at first custom/`SYSTEM` |
| Sealed | `BILISA_QEMU_SEALED=1` | Full pass image; custom-3 → NOP for QEMU; BilISA runs real custom-3; compare at `EBREAK` |

For each case the harness:

1. Keeps the fixture page (so absolute loads hit guest data),
2. In prologue mode: overwrites the first non-RV32I / `SYSTEM` insn with a spin; in sealed mode: NOP-shims every custom-3 before `EBREAK`, then spins at `EBREAK`,
3. Runs the BilISA C oracle (`bil_bilisa.c`) and QEMU `-d in_asm,cpu`,
4. Compares `x1..x31` and PC at the halt CPU dump.

Not compared: cycles, `out`, BKART2, mem dumps / `state_digest`.

Invoked by [`scripts/bilisa-qemu-diff.sh`](../../../scripts/bilisa-qemu-diff.sh) —
not part of `verify.sh --quick`. Missing QEMU → honest `SKIP` (exit 0).
`BILISA_QEMU_PROBE=1` probes without running QEMU.
