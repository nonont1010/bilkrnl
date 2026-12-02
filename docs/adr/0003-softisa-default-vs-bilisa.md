# ADR-0003: SoftISA default vs BilISA `bilisa/2` sunset evaluation

**Status:** Proposed · **Date:** 2026-12-02  
**Supersedes (scope):** Nothing — this is an explicit go/no-go on flipping the **product default** sealed path. ADR-0001 already staged BilISA; it did not set a sunset date.  
**Roadmap:** [`roadmap/3a-bilisa-crucible-evolution.md`](../roadmap/3a-bilisa-crucible-evolution.md) post-M2  
**Plan:** [`superpowers/plans/2026-12-02-softisa-sunset-eval.md`](../superpowers/plans/2026-12-02-softisa-sunset-eval.md)

## Context

After 3A **M2** (partial), BilISA `bilisa/2` has a Rust oracle, `BilIsaEnclaveSlot` lifecycle, and a C second body that locksteps on all twenty `v2_*` fixtures plus a random corpus — but **only** for RV32I scalar + custom-3 Crucible control. SoftISA remains the default in UEFI blast, PolicyStore-first demos, and stock `verify.sh` greps. This ADR records whether BilISA is ready to **become** that default without a separate migration plan.

The evaluation is **docs-only**; no default flip ships with this ADR.

## Decision (proposed)

**Keep SoftISA as the default sealed-job path** in product demos and UEFI blast until **M3 exit** is met: tensor-class goldens (`OutPred::Sha256Eq` via honest `bil.out_buf`) ratify on **both** the Rust `BilVm` oracle and C `bil_bilisa.c`, with XL_GFX/XL_SYS ported enough for those fixtures. Revisit default flip in a follow-on ADR (Accepted) after M3 lands or an honest partial with an explicit waiver.

If contrary evidence appears before M3 (e.g. show-stopper in SoftISA maintenance cost with no regression path), reopen this ADR — do not silently flip defaults in code.

## Evaluation criteria (post-M2 snapshot)

| Criterion | Evidence (2026-12-02) | Pass for default flip? |
|-----------|------------------------|-------------------------|
| **C lockstep coverage** | C agrees with Rust on all 20 `v2_*` cases + 256-case corpus; mutation harness 23/23; XL ops **illegal** in C ([`PARITY.md`](../isa/PARITY.md) § second body) | **Partial** — scalar `bilisa/2` only |
| **XL / large math (M3)** | M3 not started; `pack8` / `dotpack` V1 goldens exist on Rust only; M3 requires C XL port + `tariff_id=2` pulse tariff | **No** |
| **Spike / QEMU differential** | M2 deferred — toolchain absent; stub + acceptance in PARITY | **No** (not blocking scalar default by itself, but weakens “second independent body” story for full ISA) |
| **Monitor / job registry parity** | SoftISA: seven chamber jobs + SoftCPU live QEMU path; BilISA: V1 demos + seventeen registry handles incl. `bilisa2_*`, opt-in `blast bilisa2_*` ([`CHECKPOINT.md`](../CHECKPOINT.md)) | **Partial** — BilISA is additive/opt-in, not drop-in for all SoftISA UX |
| **Lifecycle + dispose** | `BilIsaEnclaveSlot` + TC-14 manifest; SoftISA `EnclaveSlot` untouched | **Yes** for BilISA path |
| **Rollback story** | Defaults are policy/doc + kernel blast wiring; BilISA jobs are path-tagged (`bilisa`, `bilisa/2`); reverting default = config/help/monitor ordering, **no** SoftISA golden churn | **Yes** — flip is reversible without digest migration |

### What M2 *did* prove

- Seven SoftISA workloads have idiomatic `bilisa2_*` counterparts with the same sealed payloads (`ExactBytes`) and fail twins.
- A second body can reproduce BKART2 digests, cycles, faults, and post-dispose manifest for the **scalar** contract.
- V1 `bilisa`, SoftISA goldens, and stock verify greps were intentionally left unchanged.

### What M2 *did not* prove

- Tensor / XL workloads on C.
- Non-flat architectural tariff (`tariff_id>1`) in production fixtures.
- Independent Spike lockstep on the RV32I subset.
- That demo operators can abandon SoftISA names, bil1asm SoftISA examples, and SoftCPU QEMU e2e without a published migration map.

## Alternatives considered

| Option | Summary | Why not (now) |
|--------|---------|----------------|
| **A — Flip default to `bilisa/2` now** | M2 “exit gate met (partial)” per roadmap | C body cannot execute XL; no M3 tensors; Spike gap; breaks “both bodies” parity narrative for the product story |
| **B — Keep SoftISA default until M3 tensor goldens on both bodies** | Aligns with ADR-0001 staged legacy + 3A M3 exit | **Chosen (proposed)** |
| **C — Flip to V1 `bilisa` only** | Smaller surface than `bilisa/2` | V1 lacks Crucible `bil.weaken` / `bil.out*`; not the sealed path under active development |
| **D — Never sunset SoftISA** | Zero migration risk | Forecloses BilISA-as-primary demos and duplicates registry forever — contradicts ADR-0001 intent |

## Consequences

- Continued dual-path documentation: SoftISA guides, bilvis SoftISA mode, and `softcpu/PARITY.md` stay first-class.
- BilISA growth remains opt-in (`blast bilisa2_*`, `tests/bilisa/`) until a future **Accepted** ADR and an explicit code change to default blast.
- M3 must port XL into `bil_bilisa.c` as part of its exit gate — not as an optional follow-on.

## Rollback (if default is flipped later)

1. Restore SoftISA-first ordering in monitor help, boot demo, and any “default job” constants (single PR, no golden changes).
2. Keep all BilISA path tags and goldens; do not delete `bilisa2_*` registry rows.
3. `./scripts/verify.sh --quick` must remain green on SoftISA + BilISA in either default ordering.

## Defense

### Stability

- SoftISA goldens and PARITY greps remain the regression spine for the shipping demo path.
- Premature default flip would push operators onto a body that **cannot** run XL in C, inviting false confidence.

### Critic

- “M2 already said exit gate met” — partial means scalar-only; roadmap explicitly separates default flip from M2 completion.
- “Spike will never land” — acceptable for **scalar** default only if waived in writing; not acceptable for **tensor** default without C+Rust tensor parity.
- “SoftISA is legacy baggage” — true strategically (ADR-0001); false operationally until M3 proves large math on both bodies.

## Next steps

1. Execute M3 per [`superpowers/plans/2026-12-02-bilisa-m3-large-math.md`](../superpowers/plans/2026-12-02-bilisa-m3-large-math.md).
2. After M3 Done (or honest partial), draft **ADR-0003 revision → Accepted** or a new ADR for the actual default flip, with a migration checklist (job names, docs, verify greps).
3. Land deferred M2 Spike/QEMU differential when toolchain is available (strengthens, not replaces, M3 gate for tensors).

## Enforced by

- Proposed status: no code change required.
- Accepted flip (future): requires M3 evidence in CHECKPOINT + update to this ADR; `verify.sh` and SoftISA PARITY unchanged until then.