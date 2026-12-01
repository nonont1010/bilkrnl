# ADR-0002: Architectural time (tariff cycles) for Crucible bodies

**Status:** Proposed · **Date:** 2026-11-30  
**Research:** [`research/2026-11-30-bilisa-crucible-isa-microarch.md`](../research/2026-11-30-bilisa-crucible-isa-microarch.md)  
**Roadmap:** [`roadmap/3a-bilisa-crucible-evolution.md`](../roadmap/3a-bilisa-crucible-evolution.md) M0

## Context

`artifact_digest` hashes `cycles` ([`enclave.rs`](../../bilkrnl-core/src/enclave.rs)). Hardware pipelines, bank conflicts, and systolic PE counts change **wall time** but must not change sealed digests. BilVm today charges a flat 1 cycle before cap/fetch for every insn, including multi-load XL ops. Docs mention GFX/pulse budgets that are not in `ResourceBudget`. RTL/FPGA roadmaps need a frozen rule before a second body exists.

## Decision (proposed)

1. **`cycles` is an architectural tariff counter**, not a clock. It depends only on the retired instruction stream and architecturally visible operands (descriptor shapes, explicit lengths).
2. **Charge order** (normative for every body): charge tariff → check `Compute` cap → fetch (`PcOob`) → decode → execute. Faulting runs still consume the charged tariff (matches current `BilVm::step` unless an explicit `bilisa/2` revision documents otherwise).
3. **V1 tariff** remains flat `1` per insn under path tag `bilisa`. Any non-flat XL cost function ships under a new path/`tariff_id` (`bilisa/2` or later) so V1 goldens do not churn.
4. **Physical speedups** (pipelining, banking, array width, faster zeroize) are allowed and encouraged; they must not alter tariff `cycles`, `out`, or digests.

## Alternatives considered

| Opt | Why not (now) |
|-----|----------------|
| Wall-clock / host `rdcycle` in guest digests | Non-deterministic; host-time oracle |
| Cycle-accurate RTL as digest input | Breaks goldens across PE counts / FPGA vs sim |
| Change V1 XL tariffs in place | Churns existing BilISA goldens (ADR-0001) |

## Consequences

- SoftCPU/RTL may take many clocks per architectural step (already hinted in 1D FPGA notes).
- Versioned tariffs require path tags in digests (`BKART2` framing in 3A M1).
- Floating-point reduction order and FMA contraction must be pinned separately (research report); integer wrapping MAC may parallelize freely.

## Defense

### Stability
- Without this ADR, every performance win risks golden breakage.
- Second body (C/RTL) must match tariff, not FPGA timing.

### Critic
- “Just use real cycles for honesty” — fights ExactBytes/Sha256Eq reproducibility and SoftISA PARITY practice.
- “Flat tariff forever” — underprices bulk XL; deferred to versioned `bilisa/2`, not denied.

## Enforced by (when Accepted / implementing)

- ADR acceptance in M0; tests that two bodies with different stall patterns produce identical `cycles` for the same program.
- Document charge order in `bilisa-rv32i.md` / PARITY; RTL lockstep traces include tariff events.
