# ADR-0003: SoftISA default vs BilISA `bilisa/2` sunset evaluation

**Status:** Proposed · **Date:** 2026-12-02 (post-M3 refresh)  
**Supersedes (scope):** Nothing — this is an explicit go/no-go on flipping the **product default** sealed path. ADR-0001 already staged BilISA; it did not set a sunset date.  
**Roadmap:** [`roadmap/3a-bilisa-crucible-evolution.md`](../roadmap/3a-bilisa-crucible-evolution.md) post-M3  
**Plan:** [`superpowers/plans/2026-12-02-adr-0003-post-m3.md`](../superpowers/plans/2026-12-02-adr-0003-post-m3.md) (prior: [`2026-12-02-softisa-sunset-eval.md`](../superpowers/plans/2026-12-02-softisa-sunset-eval.md))

## Context

After 3A **M3 Done (partial)**, BilISA `bilisa/2` has Rust oracle + C second-body lockstep on scalar `v2_*` (M2), **`tariff_id = 2` int8 tile tensor goldens** with `OutPred::Sha256Eq` via honest `bil.out_buf` (M3), plus `BilIsaEnclaveSlot` lifecycle. SoftISA remains the default in UEFI blast, PolicyStore-first demos, stock `verify.sh` greps, and the **default boot demo** (kernel monitor is opt-in for `bilisa2_*` / tensor blasts). This ADR records whether BilISA is ready to **become** that default without a separate migration plan.

The evaluation is **docs-only**; no default flip ships with this ADR.

> **Note (2026-12-26).** The evaluation below is the snapshot of 2026-12-02. One row has since changed: the C body now implements `XL_GFX` (`dot4`, `madd4`, `pack_rgba8` in `softcpu/qemu/bil_bilisa.c`), so the statements that C cannot run GFX workloads no longer hold. The other rows have not been re-assessed. The status and the proposed decision are unchanged.

## Decision (proposed)

**Keep SoftISA as the default sealed-job path** in product demos and UEFI blast. M3 satisfied the **tensor-on-both-bodies** precondition that gated reconsideration, but remaining gaps (XL_GFX absent in C, Spike/QEMU differential incomplete, SoftCPU live path SoftISA-only, no published operator migration map) block a product default flip without a follow-on **Accepted** ADR and an explicit code/config change.

Revisit default flip when: (1) XL_GFX parity in C **or** a written waiver that GFX is out of the default demo set, (2) bilisa/2 coverage story is operator-ready (migration checklist landed), (3) `./scripts/verify.sh --quick` and SoftISA PARITY greps stay green through the flip PR.

If contrary evidence appears (e.g. show-stopper SoftISA maintenance cost with no regression path), reopen this ADR — do not silently flip defaults in code.

## Evaluation criteria (post-M3 snapshot)

| Criterion | Evidence (2026-12-02 post-M3) | Pass for default flip? |
|-----------|-------------------------------|-------------------------|
| **C lockstep — scalar `tariff_id=1`** | C agrees with Rust on all 20 `v2_*` cases + 256-case corpus; mutation harness 23/23 ([`PARITY.md`](../isa/PARITY.md) § second body) | **Yes** — for scalar `bilisa/2` |
| **C lockstep — XL tensor `tariff_id=2` (M3)** | `bilisa2_xl_tile_{small,large}`: 4 named `v2t2_*` pass/fail + 552-case `corpus_xl.txt`; `Sha256Eq` tile ratifies on Rust **and** C; `test_bilisa_xl_tensor` + `make -C softcpu/qemu test-bilisa` in `verify.sh --quick` ([`PARITY.md`](../isa/PARITY.md) § `tariff_id = 2`) | **Yes** — for M3 tensor contract |
| **XL_GFX in C** | `custom-0` still `IllegalInsn` in C; V1 `bilisa_pack8` / `bilisa_dotpack` use live GFX on Rust only | **No** — second body cannot run GFX workloads that ship in the BilISA registry |
| **Spike / QEMU differential** | Opt-in RV32I prologue diff landed; no custom-2/custom-3 / full workload / `tariff_id=2` path | **No** — weakens “independent body” narrative for the full ISA surface |
| **Monitor / job registry parity** | SoftISA: seven chamber jobs + default boot demo; SoftCPU live QEMU: seven SoftISA jobs (`SOFTCPU=1`, opt-in); BilISA: V1 demos + nineteen registry handles incl. `bilisa2_*`, tensor jobs, opt-in monitor blast ([`CHECKPOINT.md`](../CHECKPOINT.md)) | **Partial** — BilISA is additive/opt-in, not drop-in for all SoftISA UX |
| **Lifecycle + dispose** | `BilIsaEnclaveSlot` + TC-14 manifest; SoftISA `EnclaveSlot` untouched | **Yes** for BilISA path |
| **Rollback story** | Defaults are policy/doc + kernel blast wiring; BilISA jobs are path-tagged (`bilisa`, `bilisa/2`); reverting default = config/help/monitor ordering, **no** SoftISA golden churn | **Yes** — flip is reversible without digest migration |

### What M2 *did* prove

- Seven SoftISA workloads have idiomatic `bilisa2_*` counterparts with the same sealed payloads (`ExactBytes`) and fail twins.
- A second body can reproduce BKART2 digests, cycles, faults, and post-dispose manifest for the **scalar** `tariff_id=1` contract.
- V1 `bilisa`, SoftISA goldens, and stock verify greps were intentionally left unchanged.

### What M2 *did not* prove

- Tensor / non-flat tariff workloads on C (addressed by M3 for `tariff_id=2` tile only).
- Independent Spike lockstep on the RV32I subset beyond opt-in prologues.
- That demo operators can abandon SoftISA names, bil1asm SoftISA examples, and SoftCPU QEMU e2e without a published migration map.

### What M3 *did* prove

- `tariff_id = 2` (`BilTariff::XlPulse`) closed-form pulse surcharges are pinned and ratified on Rust and C.
- Two tensor fixtures (`bilisa2_xl_tile_small`, `bilisa2_xl_tile_large`) emit honest `bil.out_buf` tiles and ratify with `OutPred::Sha256Eq`; goldens `tests/bilisa/golden/v2t2_*`.
- C `bil_bilisa_init_tariff` executes custom-2 tile ops for M3 images; C↔Rust agree on BKART2 `artifact_digest`, cycles, exit/fault, and end-state for the M3 corpus.
- `v2_*` (tariff 1), V1, and SoftISA goldens unchanged.

### What M3 *did not* prove (partial M3)

- XL_GFX (`custom-0`) in C — not required by M3 fixtures but **required** for a default that includes existing V1 GFX goldens (`pack8`, `dotpack`) on the second body.
- Spike/QEMU differential on XL or full `bilisa/2` images (custom-2 tile has no Spike path today).
- SoftISA sunset operationally — no migration checklist, no default monitor reordering.

## Alternatives considered

| Option | Summary | Why not (now) |
|--------|---------|----------------|
| **A — Flip default to `bilisa/2` now (post-M3)** | M3 tensor gate met on Rust + C | C still cannot execute GFX; Spike gap; default boot + verify spine remain SoftISA-first; no migration checklist |
| **B — Keep SoftISA default; Accept flip only after GFX-in-C or explicit demo-scope waiver + migration docs** | Aligns with ADR-0001 staged legacy + honest M3 partial | **Chosen (proposed)** |
| **C — Flip to V1 `bilisa` only** | Smaller surface than `bilisa/2` | V1 lacks Crucible `bil.weaken` / `bil.out*`; not the sealed path under active development |
| **D — Never sunset SoftISA** | Zero migration risk | Forecloses BilISA-as-primary demos and duplicates registry forever — contradicts ADR-0001 intent |

## Consequences

- Continued dual-path documentation: SoftISA guides, bilvis SoftISA mode, and `softcpu/PARITY.md` stay first-class.
- BilISA growth remains opt-in (`blast bilisa2_*`, `tests/bilisa/`) until a future **Accepted** ADR and an explicit code change to default blast.
- M3 leftovers (XL_GFX C port, Spike on custom ops) remain on the roadmap ([`2026-12-02-bilisa-xl-gfx-c-port.md`](../superpowers/plans/2026-12-02-bilisa-xl-gfx-c-port.md), M4+) — not blockers for **reopening** flip discussion but blockers for **shipping** flip without waiver.

## Rollback (if default is flipped later)

1. Restore SoftISA-first ordering in monitor help, boot demo, and any “default job” constants (single PR, no golden changes).
2. Keep all BilISA path tags and goldens; do not delete `bilisa2_*` registry rows.
3. `./scripts/verify.sh --quick` must remain green on SoftISA + BilISA in either default ordering.

## Defense

### Stability

- SoftISA goldens and PARITY greps remain the regression spine for the shipping demo path.
- M3 removed the “no tensor parity” objection but not the “GFX-less C body + SoftISA-only live CPU” objection for a **full** default swap.

### Critic

- “M3 exit gate met” — **partial**: tensor + `tariff_id=2` yes; GFX-in-C and Spike no.
- “Flip now that C runs XL_SYS” — tile path only; operators still see `bilisa_pack8` on Rust-only C.
- “SoftISA is legacy baggage” — true strategically (ADR-0001); false operationally until flip ADR + migration land.

## Next steps

1. **M4+** per roadmap (RTL sim vs C/Rust); optional **XL_GFX C port** plan when scheduling parity for V1 GFX jobs.
2. Draft **ADR-0003 → Accepted** (default flip) **or** a sibling ADR **only** when GFX-in-C (or waiver) + migration checklist + verify plan are ready — not before.
3. Land deferred Spike/QEMU differential when toolchain allows (strengthens flip narrative; does not replace GFX gap for pack8/dotpack).

## Enforced by

- Proposed status: no code change required.
- Accepted flip (future): requires evidence in CHECKPOINT + update to this ADR; `verify.sh` and SoftISA PARITY unchanged until the flip PR.