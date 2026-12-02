---
last_mapped_commit: a4ca9aa24e2170dc99a1ebabdf0e3fb29d9a79d2
last_mapped_at: 2026-12-01
---
# Stack

**Mapped:** 2026-12-01 (docs-only GSD onboard refresh; evidence = `Cargo.toml`, `scripts/verify.sh`, `kernel/Cargo.toml`)

## Languages & targets

| Layer | Tech |
|-------|------|
| Core contracts | Rust `no_std` + `alloc` (`bilkrnl-core`) |
| UEFI guest | Rust aarch64 UEFI app (`kernel`, crate `bilkrnl`); opt-in `--features monitor` |
| Host tests / tools | Rust std (`tests`, `tools/bil1asm`, `tools/bilvis`, `softcpu`) |
| SoftISA 1C body | C (`softcpu/qemu/bil_isa.c`, built by `make -C softcpu/qemu test-isa`) |
| Formal sketches | bil specs under `specs/bil/` (host-only, not TCB; SKIP if `bil` CLI absent) |
| Docs | Markdown + static HTML + diagrams-as-code (`scripts/render-graphics.py`) |

## Workspace (`Cargo.toml`)

- members: `bilkrnl-core`, `kernel`, `tests`, `tools/bil1asm`, `tools/bilvis`, `softcpu`
- default-members: `bilkrnl-core`, `tests`, `tools/bil1asm`, `softcpu` (kernel builds via `verify.sh`/`build-kernel.sh` for `aarch64-unknown-uefi`)
- `panic = "abort"` in dev + release; GPL-3.0-or-later

## Opt-ins (never in stock verify)

- `SOFTCPU=1` + forked QEMU (`scripts/build-qemu-bil-softcpu.sh`)
- `MONITOR=1 INTERACTIVE=1 ./scripts/run-qemu.sh` (rebuilds EFI with `monitor`)
