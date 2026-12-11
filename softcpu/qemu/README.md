# QEMU `bil-softcpu` sources

C SoftISA + SysBus MMIO device for optional forked QEMU.

| File | Role |
| :--- | :--- |
| `bil_isa.{h,c}` | SoftISA (`Vm` port) |
| `bil_bilisa.{h,c}` | BilISA `bilisa/2` second body (RV32I + custom-3 + BKART2 + XL_GFX custom-0; XL_SYS tile under tariff 2) |
| `sha256.{h,c}` | Digests |
| `bil-softcpu.c` | `-device bil-softcpu` (`backend=host:port` forwards MMIO to the Verilator/board server) |
| `bil-bilisa.c` | `-device bil-bilisa`: BilISA `bilisa/2` over `bil_bilisa.c`, same register map and `backend=` as the RTL host bridge |
| `bil_mmio_link.{h,c}`, `test_mmio_link.c`, `bridge_diff/` | QEMU↔Verilator bridge client + tests (`scripts/bilisa-board-bridge.sh`, incl. the LiteX-shim path, [`docs/qemu-board-bridge.md`](../../docs/qemu-board-bridge.md)) |
| `bil_softcpu_regs.h` | MMIO offsets (keeps design-only `include/bil_softcpu.h` uncompiled) |
| `test_bil_isa.c` | PARITY harness |
| `test_bil_bilisa.c` | `bilisa/2` C unit checks + lockstep vs Rust fixtures/goldens |
| `spike_diff/` | Opt-in Spike RV32I prologue differential (see `scripts/bilisa-spike-diff.sh`) |
| `qemu_diff/` | Opt-in `qemu-system-riscv32` RAM@0 prologue differential (see `scripts/bilisa-qemu-diff.sh`) |
| `meson.build.snippet` / `Kconfig.snippet` / `patches/` | Upstream glue |

```bash
make -C softcpu/qemu test-isa
make -C softcpu/qemu test-bilisa
make -C softcpu/qemu spike-diff qemu-diff   # host harnesses only
../../scripts/build-qemu-bil-softcpu.sh
SOFTCPU=1 ../../scripts/run-qemu.sh
```
