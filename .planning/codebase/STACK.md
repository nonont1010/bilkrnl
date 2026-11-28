---
last_mapped_commit: 6c58a15dd42ca021a26d614734222b09333ac03b
last_mapped_at: 2026-11-28
---
# Stack

**Mapped:** 2026-11-28 (fast onboard)

## Languages & targets

| Layer | Tech |
|-------|------|
| Core contracts | Rust `no_std` + `alloc` (`bilkrnl-core`) |
| UEFI guest | Rust aarch64 UEFI app (`kernel`) |
| Host tests / tools | Rust std (`tests/`, `tools/bil1asm`, `softcpu` crate) |
| SoftISA 1C body | C (`softcpu/qemu/bil_isa.c`) |
| Formal sketches | bil / OntoLogic under `specs/bil/` (host-only, not TCB) |
| Docs site | Static HTML + diagrams-as-code under `docs/` |

## Build & verify

- Workspace Cargo; kernel via `./scripts/build-kernel.sh` / `verify.sh`
- Opt-in forked QEMU: `scripts/build-qemu-bil-softcpu.sh`, run with `SOFTCPU=1`
- Gate: `./scripts/verify.sh` / `--quick` / `--only <tier>`

## License

GPL-3.0-or-later
