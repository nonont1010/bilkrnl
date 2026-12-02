# BilISA diagrams refresh (post-M1)

> Docs/diagrams only — parallel to 3A M2.

**Goal:** Update cyber_slate BilISA figures so custom-3 Crucible control and dispose→`EnclaveSlot` wording match landed M1 (and M2 slot when noted as target).

**Files:** `docs/diagrams/bilisa_*.py`, `_bilisa_style.py` if needed; `docs/isa/BILISA-GRAPHICS.md` / PARITY captions; regenerate via `python3 scripts/render-graphics.py`; commit only BilISA example assets (revert SoftISA/logo churn).

**Do not** edit `bilkrnl-core` or SoftCPU C.
