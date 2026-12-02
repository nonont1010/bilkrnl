# SoftISA sunset evaluation (post-M2)

**Goal:** Written go/no-go evaluation: whether BilISA `bilisa/2` + C second body is ready to become the **default** sealed path in demos/UEFI blast. **Docs-only ADR** — do not flip SoftISA default in this plan.

**Owns:** `docs/adr/0003-softisa-default-vs-bilisa.md` (Proposed), update CHECKPOINT “SoftISA remains default” with pointer. Criteria: C lockstep coverage, XL gaps (M3), Spike gap, monitor/job registry parity, rollback story.

**Recommendation expected:** **Keep SoftISA default** until M3 tensor goldens exist on both bodies (honest), unless evidence says otherwise.
