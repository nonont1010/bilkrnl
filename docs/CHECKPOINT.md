---
status: COMPLETE — SoftISA arc sealed; BilISA/Crucible ADR proposed
next: accept or revise ADR-0001 — then `docs/roadmap/2a-bilisa-crucible.md` Phase 0/1
depends: [bil-softcpu-rtl]
---

# Checkpoint — bilkrnl — 2026-11-28

**Status:** COMPLETE (shipped SoftISA world) · **Proposed next:** BilISA  
**Branch:** `main`

## Goal (this arc)

Ship chamber workloads → monitor → L1 primitives → Phase 5 converge → host visual debugger; plan RISC-V–shaped BilISA + Crucible without breaking SoftISA digests.

## Done (evidence)

| Landed | Proof |
|--------|-------|
| sum4 + goldens | `chamber:sum4:`; artifact `8d76a73c…` |
| GSD + Phase 5 | `.planning/`; monitor `blast [job]` / `jobs` / `log` |
| L1 primitives | PolicyStore / AttestationLog / JobHandle |
| bilvis HUD | `cargo run -p bilvis -- serve --open` → http://127.0.0.1:7780/ (`7077165` fetch harden) |
| RTL sibling | https://github.com/nonont1010/bil-softcpu-rtl — Verilator MAGIC/VERSION smoke PASS |
| BilISA plan (docs only) | ADR-0001 **Proposed**; intent + `2a-bilisa-crucible.md` |

**Tips (pushed SoftISA line):** `7077165` bilvis · `aa474ca` bilvis feat · `df3f43e` Phase 5 · `78434c3` L1 · RTL `a377467`.

## Durable decisions

- Dispose → ratify → digest; monitor/bilvis wrap, never bypass.
- SoftISA: C `bil_isa.c` = in-tree 1C body; Rust softcpu = MMIO wrap of `Vm`.
- Dual-marker greps: `chamber: RATIFIED` ≠ `chamber:<name>:`.
- Monitor + bilvis are host/opt-in; stock `verify.sh` does not need them or Verilator.
- RTL out-of-tree under **nonont1010** (stale `bsommers` README redirects).
- **Proposed (not accepted):** BilISA = RV32I-compatible + XL_GFX + XL_SYS; chamber rename **Crucible**; SoftISA legacy until BilISA digests exist. RISC-V reuse OK for research with trademark care (not legal advice).

## Failed / blocked

- ADR-0001 awaits explicit accept/revise.
- bilvis “Failed to fetch” was dead server / bind; mitigated in `7077165` — keep `bilvis serve` running.

## Next steps (pick one)

1. **Accept ADR-0001** — then draft BilISA RV32I + XL sketches (`2a` Phase 1–3).  
2. **Revise naming** — keep “blast chamber” only / alternate Crucible.  
3. **Pause SoftISA demo** — four jobs + monitor + bilvis + RTL smoke.

## Resume

```bash
cd /home/bill/src/os/bilkrnl && git status -sb && ./scripts/verify.sh --quick
cargo run -p bilvis -- serve --open
# plan:
#   docs/adr/0001-bilisa-rv-crucible.md
#   docs/roadmap/2a-bilisa-crucible.md
make -C /home/bill/src/os/bil-softcpu-rtl/sim smoke   # needs verilator on PATH
```
