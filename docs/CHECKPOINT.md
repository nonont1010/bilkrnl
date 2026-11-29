---
status: COMPLETE — bilvis visual SoftISA/chamber debugger
next: try HUD or RTL PARITY / WL-05 — `cargo run -p bilvis -- serve --open`
depends: [bil-softcpu-rtl]
---

# Checkpoint — bilkrnl — 2026-11-28

**Status:** COMPLETE  
**Branch:** `main` (may be ahead until push)

## Goal

Visual simulator/debugger for SoftISA registers, blast chamber lifecycle, and L1 OS ops.

## Landed

| Item | Proof |
|------|-------|
| Intent | `docs/intent/2026-11-28-bilvis.md` |
| Tool | `tools/bilvis` — `cargo run -p bilvis -- serve --open` → http://127.0.0.1:7780/ |
| Path | load → step/run → dispose → ratify (real `bilkrnl-core`) |
| Smoke | HTTP sum4 ratify artifact prefix `8d76a73c18e48626` |

## Durable decisions

- bilvis is **host-only**; never in UEFI TCB; stock verify does not require it.
- HUD aesthetic matches docs TRON cyan (Orbitron + IBM Plex Mono).
- Trust rail visualized: dispose → `chamber_ratify` → digest.

## Next steps (pick)

1. **Use bilvis** — step `sum4` / `rev4` interactively.  
2. **RTL PARITY vectors** in `bil-softcpu-rtl`.  
3. **WL-05** next sealed workload.

## Resume

```bash
cd /home/bill/src/os/bilkrnl
cargo run -p bilvis -- serve --open
./scripts/verify.sh --quick
```
