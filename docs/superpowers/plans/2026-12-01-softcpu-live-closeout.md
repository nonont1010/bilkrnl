# SoftCPU live closeout (Track D)

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or executing-plans.

**Goal:** Record that SoftISA SoftCPU live (`SOFTCPU=1`) already ratifies all seven chamber workloads via the forked QEMU device, fix stale “six fixtures” wording, and mark the track Done so it does not stay on the critical path next to 3A M1.

**Architecture:** Docs + PARITY honesty only. No QEMU/C behavior changes unless a grep fails.

**Tech Stack:** Markdown roadmaps; `scripts/verify.sh --only softcpu-qemu`.

## Global Constraints

- Do **not** change SoftISA or BilISA digests.
- Do **not** require SoftCPU for stock `./scripts/verify.sh` / `--quick`.
- Do **not** touch `bilkrnl-core/src/bilisa/**` (owned by M1).
- SoftCPU fork remains opt-in (`scripts/build-qemu-bil-softcpu.sh`).
- Exclusive ownership of listed files; no push unless asked.

## Evidence (controller pre-check)

`SOFTCPU=1 ./scripts/verify.sh --only softcpu-qemu` →  
`PASS: softcpu QEMU e2e (policy + rev4 + rot4 + sum4 + cmp4 + lenN + pack2)`

---

### Task 1: Mark SoftCPU live Done + fix stale counts

**Files:**
- Modify: `docs/CHECKPOINT.md`
- Modify: `docs/roadmap/next-arc.md` (Phase 1 SoftCPU / Track D bullets)
- Modify: `docs/roadmap/3a-bilisa-crucible-evolution.md` (Immediate next item 3 → Done / closed)
- Modify: `softcpu/PARITY.md` (“six classic fixtures” → seven chamber workloads / accurate MMIO note)
- Modify: `docs/roadmap/phase5-demo.md` (job list includes `lenN`/`pack2`/`bilisa_pack8`/`bilisa_dotpack` if still stale)
- Modify: `docs/superpowers/plans/2026-11-30-bilisa-crucible-milestones.md` only if a SoftCPU note helps

- [ ] **Step 1:** Re-run `SOFTCPU=1 ./scripts/verify.sh --only softcpu-qemu` and paste the PASS line into the commit message body or CHECKPOINT evidence bullet.
- [ ] **Step 2:** Update CHECKPOINT: SoftCPU live Done; next remains 3A M1 (do not claim M1 done).
- [ ] **Step 3:** next-arc / 3a: SoftCPU live closed; default next stays M1.
- [ ] **Step 4:** PARITY + phase5 job-count honesty.
- [ ] **Step 5:** Commit `docs: mark SoftCPU live Done for seven SoftISA chamber jobs`

---

## Exit gate

- Docs say SoftCPU live is Done with seven SoftISA jobs.
- No code churn; `./scripts/verify.sh --quick` still green.
- M1 remains the active BilISA critical path.
