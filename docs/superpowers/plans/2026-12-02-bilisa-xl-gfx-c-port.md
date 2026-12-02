# XL_GFX C port (M3 leftover)

**Goal:** Port `gfx.dot4` / `gfx.madd4` / `gfx.pack_rgba8` into `softcpu/qemu/bil_bilisa.c` with NaN canon `0x7fc00000`, lockstep vs Rust on pack8/dotpack (V1 or path-tagged) and/or new C fixtures. SoftISA/`v2_*` tariff_id=1 SoftISA-port goldens frozen unless intentionally extended.

**Owns:** `softcpu/qemu/bil_bilisa.{c,h}`, test harness, PARITY notes. Avoid M4 sibling RTL and SoftISA `bil_isa.c` behavior changes.
