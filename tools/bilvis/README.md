# bilvis — visual SoftISA / Crucible debugger

Host-only HUD that drives **real** `bilkrnl-core` (SoftISA `Vm`, BilISA `BilVm`, PolicyStore, AttestationLog, `chamber_ratify`).  
**Crucible** = primary isolation name; **blast chamber** alias ([`docs/glossary/CRUCIBLE.md`](../../docs/glossary/CRUCIBLE.md)).  
**Not** linked into the UEFI kernel. Stock `./scripts/verify.sh` does not require it.

Jobs: SoftISA `policy` / `rev4` / `rot4` / `sum4`, plus BilISA smoke `bilisa_addi42` (`PATH_TAG=bilisa`).

## Run

```bash
cargo run -p bilvis -- serve --open
# → http://127.0.0.1:7780/
```

Leave that process running. If the HUD shows **Failed to fetch**, the server exited (or the tab points at a dead port) — restart the command above.

Flags: `--host` (default `0.0.0.0`), `--port` (default `7780`), `--open` (xdg-open).

## Demo path

1. Select job `sum4` (SoftISA) or `bilisa_addi42` (BilISA) → **Load**
2. **Step** a few times (SoftISA: ACC; BilISA: x0–x7 strip) or **Run**
3. **Dispose** (zeroize — do not trust the run yet)
4. **Ratify** → `RATIFIED` + artifact digest; attestation log appends

Trust order shown in the chamber rail: `load → halt → dispose → ratify`.

## API (local)

| Method | Path | Body |
|--------|------|------|
| GET | `/api/state` | — |
| POST | `/api/load` | `{"job":"sum4"}` |
| POST | `/api/step` | `{}` |
| POST | `/api/run` | `{"max_steps":10000}` |
| POST | `/api/dispose` | `{}` |
| POST | `/api/ratify` | `{}` |
| POST | `/api/reset` | `{}` |

## Intent

See [`docs/intent/2026-11-28-bilvis.md`](../../docs/intent/2026-11-28-bilvis.md).
