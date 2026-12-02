# Phase 5 — Converge demo (monitor + named blast + attestation log)

**Status:** Done (Track A)  
**Parent:** [`next-arc.md`](next-arc.md) · GSD Phase 5  
**RTL sibling:** [bil-softcpu-rtl](https://github.com/nonont1010/bil-softcpu-rtl) (out-of-tree; not required for this demo)

## Narrative

Interactive chamber monitor can blast any registered job by name (`policy` / `rev4` / `rot4` / `sum4` / `cmp4` / `lenN` / `pack2` / `bilisa_addi42` / `bilisa_pack8` / `bilisa_dotpack`). SoftISA jobs use the existing enclave blast path; `bilisa_*` jobs run through `BilVm`. Each ratify appends an attestation-log entry. Trust gate unchanged: load → run → dispose → `chamber_ratify`.

## Manual script

```bash
cd /path/to/bilkrnl
MONITOR=1 INTERACTIVE=1 ./scripts/run-qemu.sh
```

At the `bilkrnl>` prompt:

```text
help
jobs
blast sum4
blast bilisa_addi42
log
quit
```

| Step | Expect |
|------|--------|
| `help` | Documents `blast [job]` (default `policy`) |
| `jobs` | Lists ten JobHandles (seven SoftISA + three BilISA: `policy` … `pack2`, `bilisa_addi42`, `bilisa_pack8`, `bilisa_dotpack`) |
| `blast sum4` | `cli: blast sum4` then `cli: RATIFIED` + digest |
| `blast bilisa_addi42` | `cli: blast bilisa_addi42` then `cli: RATIFIED 434ecc78…` via `BilVm` |
| `log` | Two attestation rows (RATIFIED + img/pol/art digests); BilISA uses its BKPOL1 policy digest |
| `quit` | `monitor: bye` then guest halt |

Bare `blast` still runs the policy fixture (backward compatible). Unknown names print `cli: unknown job …` and do not panic.

## Notes

- Stock verify builds **without** `--features monitor` and must stay green.
- RTL smoke / PARITY digests live in the sibling repo; this demo is interpreter-path only unless `SOFTCPU=1`.
