# BilISA Spike differential (host)

Builds a padded RV32I ELF for [Spike](https://github.com/riscv-software-src/riscv-isa-sim) and compares
the BilISA C oracle (`bil_bilisa.c`) with Spike `--log-commits`.

**Modes**

| Mode | Env | What runs | Stop |
| :--- | :--- | :--- | :--- |
| Prologue (default) | — | RV32I bytes up to first custom/`SYSTEM` | `EBREAK` or `jal` spin |
| Sealed | `BILISA_SPIKE_SEALED=1` | Full `v2_*_pass` image; custom-3 → `addi x0,x0,0` for Spike; BilISA keeps real `bil.*` | `EBREAK` / spin at same PC |
| Native | `BILISA_SPIKE_NATIVE=1` | Host interceptor (`bilisa_native_diff.c`) executes real `bil.*`; compares regs/PC/out/state/BKART2 vs `bil_bilisa.c` + Rust manifest/golden; no Spike needed ([`cases_native.txt`](cases_native.txt)) | `EBREAK` / fault / budget |

Successful `bil.weaken` / `bil.out` / `bil.out_buf` do not mutate architectural `x[]` or guest mem, so the NOP shim is a sound arch-state differential — not a fake green. Cycles/`out`/BKART2 are not compared.

**Memory maps (prologue)**

| Prefix kind | Spike flags | Link | Stop |
| :--- | :--- | :--- | :--- |
| Register-only (no abs load below `0x8000`) | stock `-m0x8000:…` | `link_spike.ld` @ `0x8000` | `EBREAK` (debug module) |
| Memory-bearing (`DATA@0x100`, etc.) | `--no-dm --disable-dtb -m0x0:… --instructions=N` | `link_low.ld` @ `0` | `jal x0,0` spin (EBREAK without DM restarts at 0) |

Sealed mode always uses RAM@0 + NOP shim + spin. Stock Spike maps the debug module at `[0,0x1000)`, so RAM@0 needs `--no-dm`.

Invoked by [`scripts/bilisa-spike-diff.sh`](../../../scripts/bilisa-spike-diff.sh) — not part of
`verify.sh --quick`.

**Cases:** default `v2_rot4_pass`; `BILISA_SPIKE_ALL=1` runs [`cases.txt`](cases.txt) (prologue) or
[`cases_sealed.txt`](cases_sealed.txt) (sealed). Without Spike/gcc,
`BILISA_SPIKE_PROBE=1 BILISA_SPIKE_ALL=1` runs `--probe-only` on each case (add `BILISA_SPIKE_SEALED=1`
for sealed eligibility).

**QEMU:** see [`../qemu_diff/`](../qemu_diff/) / `scripts/bilisa-qemu-diff.sh` (`BILISA_QEMU_SEALED=1`).

## User-local toolchain (no sudo)

`scripts/bilisa-spike-diff.sh` looks (after `PATH` and `$REPO/.tools`) in `$BILISA_TOOLS_DIR`
(default `~/tools/bilisa-spike`): `spike/bin` and `root/usr/bin`. Recipe used on Ubuntu 26.04:

```sh
T=~/tools/bilisa-spike; mkdir -p $T/debs $T/root && cd $T/debs
apt-get download gcc-riscv64-unknown-elf binutils-riscv64-unknown-elf device-tree-compiler
for d in *.deb; do dpkg -x $d ../root; done        # gcc + dtc (spike needs dtc at run time)
# NOT `apt-get download spike`: Ubuntu's `spike` is the unrelated SPIFFE secrets tool.
git clone --depth 1 https://github.com/riscv-software-src/riscv-isa-sim.git $T/src
cd $T/src && git submodule update --init --depth 1 && mkdir build && cd build
../configure --prefix=$T/spike && make -j$(nproc) && make install   # Spike 1.1.1-dev, g++ 15 ok
```

The script checks the candidate prints `RISC-V ISA Simulator` before using it (so the SPIFFE
`spike` is never picked up by mistake). With these installed: `BILISA_SPIKE_ALL=1` ⇒ 8 prologue
cases pass (1 honest unsupported CFG-escape), `BILISA_SPIKE_SEALED=1 BILISA_SPIKE_ALL=1` ⇒ 7/7
sealed full images pass vs real Spike, and `BILISA_SPIKE_NATIVE=1 BILISA_SPIKE_ALL=1` ⇒ 20/20 native
rows pass **and** the Spike sealed cross-check runs automatically.
