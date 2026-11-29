# Glossary — Crucible / BilISA

[← Documentation hub](../README.md) · ADR: [`0001-bilisa-rv-crucible.md`](../adr/0001-bilisa-rv-crucible.md)

**Status:** Phase 0 (ADR-0001 Accepted) · Prefer **alias notes**, not mass renames of APIs or scripts.

| Term | Meaning |
|------|---------|
| **Crucible** | Primary product name for the isolation substrate that seals consumable digests after dispose. |
| **blast chamber** | Legacy / marketing alias for Crucible. Keep in diagrams and older docs; new prose prefers Crucible. |
| **SoftISA** | Shipped 6502-style sealed-job body (`Vm` / `bil_isa.c`, BIL1). Default path until BilISA has PARITY-class digests. |
| **BilISA** | RV32I-compatible research ISA family (staged). Datasheet: [`isa/bilisa-rv32i.md`](../isa/bilisa-rv32i.md). |
| **XL_GFX** | Custom BilISA graphics/math extension (sketch). [`isa/xl-gfx.md`](../isa/xl-gfx.md). |
| **XL_SYS** | Custom BilISA systolic / mem-compute extension (sketch). [`isa/xl-sys.md`](../isa/xl-sys.md). |
| **`chamber_ratify`** | Current Rust / formal API for the ratify step. |
| **`crucible_ratify`** | Doc-facing name for the same trust step; implement as alias for `chamber_ratify` until an API rename is scoped. |
| **dispose → ratify** | Trust order: load → run → dispose → ratify → digest. Never trust-on-halt. |

## Alias policy (Phase 0)

- **One-line Crucible note** on user-facing hubs (`README`, `ARCHITECTURE`, usermanual, bilvis README).
- **Keep identifiers:** `chamber.rs`, `chamber_ratify`, `blast`, `specs/bil/chamber_ratify.bil`, diagram filenames.
- **Defer:** crate paths, `ratify-gate.sh`, test module renames.
