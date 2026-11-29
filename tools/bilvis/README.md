# bilvis — visual SoftISA / blast-chamber debugger

Host-only HUD that drives **real** `bilkrnl-core` (SoftISA `Vm`, PolicyStore, AttestationLog, `chamber_ratify`).  
**Not** linked into the UEFI kernel. Stock `./scripts/verify.sh` does not require it.

## Run

```bash
cargo run -p bilvis -- serve --open
# → http://127.0.0.1:7780/
```

Flags: `--host`, `--port`, `--open` (xdg-open).

## Demo path

1. Select job `sum4` → **Load**
2. **Step** a few times (watch ACC / PC / CAPS / NEXT) or **Run**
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
