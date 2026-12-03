# QEMU `bil-softcpu` sources

C SoftISA + SysBus MMIO device for optional forked QEMU.

| File | Role |
| :--- | :--- |
| `bil_isa.{h,c}` | SoftISA (`Vm` port) |
| `bil_bilisa.{h,c}` | BilISA `bilisa/2` second body (RV32I + custom-3 + BKART2 + XL_GFX custom-0; XL_SYS tile under tariff 2) |
| `sha256.{h,c}` | Digests |
| `bil-softcpu.c` | `-device bil-softcpu` |
| `bil_softcpu_regs.h` | MMIO offsets (keeps design-only `include/bil_softcpu.h` uncompiled) |
| `test_bil_isa.c` | PARITY harness |
| `test_bil_bilisa.c` | `bilisa/2` C unit checks + lockstep vs Rust fixtures/goldens |
| `meson.build.snippet` / `Kconfig.snippet` / `patches/` | Upstream glue |

```bash
make -C softcpu/qemu test-isa
make -C softcpu/qemu test-bilisa
../../scripts/build-qemu-bil-softcpu.sh
SOFTCPU=1 ../../scripts/run-qemu.sh
```
