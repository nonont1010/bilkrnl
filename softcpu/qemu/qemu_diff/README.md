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

## User-local QEMU (no sudo)

Ubuntu/Debian ship RISC-V system emulators in `qemu-system-riscv` (not `qemu-system-misc`).
Without root, extract the deb under `~/tools/bilisa-qemu`:

```sh
mkdir -p ~/tools/bilisa-qemu/debs ~/tools/bilisa-qemu/root && cd ~/tools/bilisa-qemu/debs
apt-get download qemu-system-riscv          # no sudo needed for download
dpkg -x qemu-system-riscv_*.deb ../root     # -> ../root/usr/bin/qemu-system-riscv32
```

`-machine none` needs no firmware/data files, and the extracted binary links only against
libraries already present on a normal desktop (check with `ldd`).

`scripts/bilisa-qemu-diff.sh` discovery order: `$BILISA_QEMU_BIN`,
`$BILISA_QEMU_DIR` (default `~/tools/bilisa-qemu`)`/root/usr/bin`, `~/tools/bilisa-spike/root/usr/bin`,
`PATH`, `$REPO/.tools/qemu-riscv-deb`, `$REPO/.tools/qemu-deb`. A candidate is used only if
`--version` prints `QEMU emulator version` and `-cpu help` lists an `rv32` CPU; otherwise it is
rejected (stderr note) and the run is an honest `SKIP` (exit 0).

```sh
BILISA_QEMU_SEALED=1 BILISA_QEMU_ALL=1 ./scripts/bilisa-qemu-diff.sh   # 7/7 PASS
BILISA_QEMU_ALL=1 ./scripts/bilisa-qemu-diff.sh                        # 6 PASS, 1 unsupported (v2_policy_pass)
```

Last live run: 2026-12-03, QEMU 10.2.1 (Ubuntu 1:10.2.1+ds-1ubuntu3.3).
