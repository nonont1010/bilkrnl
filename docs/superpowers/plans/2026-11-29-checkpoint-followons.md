# Checkpoint Follow-ons (cmp4 + XL encode + BilVm blast) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Ship SoftISA `cmp4` sealed workload (WL-05), freeze XL_GFX/XL_SYS funct encode tables on the already-frozen custom-0..3 map, and wire UEFI/monitor BilVm blast for `bilisa_addi42`.

**Architecture:** Three independent tracks with exclusive file ownership so they can run in parallel worktrees. SoftISA remains the default sealed path; BilISA stays path-tagged. Digests for SoftISA goldens must stay byte-identical for existing jobs.

**Tech Stack:** Rust (`bilkrnl-core`, `bilkrnl` UEFI kernel, `bilvis`), BIL1 IR (`bil1asm`), SoftISA C parity (`softcpu`), Markdown ISA docs.

## Global Constraints

- Do **not** change SoftISA digests for `policy` / `rev4` / `rot4` / `sum4` or BilISA golden `addi42` (`434ecc78…`).
- SoftISA remains default product demo path; BilISA uses `PATH_TAG=bilisa` and BKPOL1 PolicyStore digests.
- Custom primary opcodes already frozen: custom-0=`0x0B` XL_GFX, custom-1=`0x2B` XL_GFX, custom-2=`0x5B` XL_SYS, custom-3=`0x7B` UNALLOCATED (`docs/isa/bilisa-rv32i.md` §6).
- Trust order unchanged: load → run → dispose → chamber_ratify → digest.
- Stock `./scripts/verify.sh --quick` must stay green.
- Exclusive file ownership per task (no overlapping edits across parallel worktrees).
- Commit on the task branch only; do not push unless the controller asks.
- YAGNI: one SoftISA workload (`cmp4`) only — not `lenN`/`pack2` in this plan.

---

## File ownership (parallel-safe)

| Task | Owns (only) |
|------|-------------|
| 1 cmp4 | `bilkrnl-core/src/isa.rs`, `chamber.rs`, `lib.rs` exports, `policy_store.rs`, `job.rs`, `tools/bil1asm/examples/cmp4_*.bil1.ir`, bil1asm lockstep tests, `kernel/src/main.rs` (SoftISA blast block only), `kernel/src/cli.rs` SoftISA `job_image` arm for `cmp4` only, `tools/bilvis/src/session.rs` SoftISA `cmp4` arm only, `tests/system/golden/cmp4_*`, `tests/system/test_e2e_harness.rs`, `tests/parity/*` SoftISA rows, `softcpu/PARITY.md`, `docs/SOFTISA-GUIDE.md`, `docs/HOWTO.md` marker lists, `scripts/verify.sh` SoftISA/cmp4 greps only |
| 2 XL encode | `docs/isa/xl-gfx.md`, `docs/isa/xl-sys.md`, and a **single** cross-link sentence in `docs/isa/bilisa-rv32i.md` §6 if needed |
| 3 BilVm blast | `kernel/src/cli.rs` **BilISA-only** paths (do not add SoftISA jobs), optionally a tiny helper in `kernel/src/` if needed; `docs/roadmap/phase5-demo.md` BilISA blast note; `docs/CHECKPOINT.md` next-steps only |

If Task 1 and Task 3 both touch `kernel/src/cli.rs`, merge by keeping both hunks (SoftISA `cmp4` arm + BilISA blast). Prefer Task 3 add BilISA blast without reformatting SoftISA match arms.

---

### Task 1: SoftISA `cmp4` sealed workload (WL-05)

**Files:**
- Modify: `bilkrnl-core/src/isa.rs` (add fixtures after `sum4`)
- Modify: `bilkrnl-core/src/chamber.rs` (`demo_cmp4_pass_spec` / `demo_cmp4_fail_spec`)
- Modify: `bilkrnl-core/src/lib.rs` (re-export specs/fixtures if others are exported)
- Modify: `bilkrnl-core/src/policy_store.rs` (append `"cmp4"` **before** `"bilisa_addi42"` so SoftISA stay contiguous: `policy,rev4,rot4,sum4,cmp4,bilisa_addi42`)
- Modify: `bilkrnl-core/src/job.rs` (`[JobHandle; 6]`, id 4=`cmp4`, id 5=`bilisa_addi42`)
- Create: `tools/bil1asm/examples/cmp4_pass.bil1.ir`, `cmp4_fail.bil1.ir`
- Modify: bil1asm tests that lockstep sum4 (mirror for cmp4)
- Modify: `kernel/src/main.rs` — add `chamber:cmp4:` blast after sum4
- Modify: `kernel/src/cli.rs` — SoftISA `job_image` + help text include `cmp4`
- Modify: `tools/bilvis/src/session.rs` — SoftISA load arm for `cmp4`
- Create: `tests/system/golden/cmp4_pass.artifact_digest` (+ code/out digests if siblings exist for sum4)
- Modify: `tests/system/test_e2e_harness.rs` — pass/fail pins like sum4
- Modify: `softcpu/PARITY.md`, `docs/SOFTISA-GUIDE.md`, `docs/HOWTO.md`
- Modify: `scripts/verify.sh` — softcpu-qemu greps for cmp4 when those digests are known

**Interfaces:**
- Consumes: SoftISA ops already in `Vm` (`ld`/`st`/`ldi`/`addi`/`subi`/`jz`/`jmp`/`out`/`weaken`/`halt`); `Cap::IoOutBounded` entry → weaken `Compute`; `chamber_ratify` + `OutPred::ExactBytes`
- Produces: `fixture_cmp4_pass_program() -> (u32, Vec<u8>)`, `fixture_cmp4_fail_program()`, `demo_cmp4_pass_spec()`, `demo_cmp4_fail_spec()`, PolicyStore name `"cmp4"`, marker `chamber:cmp4:`

**Semantics (normative):**
- Sealed `@0..@3` = A, `@4..@7` = B (8 sealed bytes). `.entry` = 8.
- Compare A[i]==B[i] for i=0..3. If all equal → `Out` `0x01`; else `Out` `0x00`. Then `weaken Compute`, `Halt`.
- Pass sealed: `AA BB CC DD AA BB CC DD` → ExactBytes(`\x01`).
- Fail twin: same program, mutate `code[4]=0x00` (B[0] differs) → Out `\x00`; `demo_cmp4_fail_spec` ExactBytes(`\x00`).
- Budgets: `max_cycles: 256`, `max_out_bytes: 8`, ceiling `Cap::Compute` (match sum4 style).

- [ ] **Step 1: Write failing host e2e test**

In `tests/system/test_e2e_harness.rs`, add `cmp4_pass_ratifies_and_pins_digests` mirroring `sum4_pass_ratifies_and_pins_digests`, expecting golden file `tests/system/golden/cmp4_pass.artifact_digest` (placeholder `00…` initially or assert fixture missing).

- [ ] **Step 2: Run test — expect FAIL**

```bash
cargo test -p bilkrnl-tests --test test_e2e_harness cmp4_pass -- --nocapture
```

Expected: compile fail or missing fixture/golden.

- [ ] **Step 3: Implement fixtures + specs + IR + registry**

Follow `sum4` patterns. Assemble IR with bil1asm and ensure fixture bytes match IR. Register PolicyStore/`job_list`. Wire kernel main + cli SoftISA + bilvis SoftISA.

- [ ] **Step 4: Compute golden digests and pin**

```bash
# Same method as sum4: blast fixture → print hex32(artifact_digest) → write golden files
cargo test -p bilkrnl-tests --test test_e2e_harness cmp4_ -- --nocapture
```

Update `softcpu/PARITY.md` row and `verify.sh` softcpu-qemu grep with the **exact** artifact digest once known.

- [ ] **Step 5: Verify**

```bash
cargo test -p bilkrnl-core --lib job:: policy_store:: -q
cargo test -p bilkrnl-tests --test test_e2e_harness -q
./scripts/verify.sh --quick
```

Expected: all pass; SoftISA sum4/policy goldens unchanged (`git diff --stat tests/system/golden/sum4* tests/system/golden/policy*` empty).

- [ ] **Step 6: Commit**

```bash
git add <owned files only>
git commit -m "feat: add SoftISA cmp4 sealed chamber workload"
```

---

### Task 2: XL_GFX / XL_SYS funct encode tables

**Files:**
- Modify: `docs/isa/xl-gfx.md`
- Modify: `docs/isa/xl-sys.md`
- Modify (optional one sentence): `docs/isa/bilisa-rv32i.md` §6 pointing to XL tables for funct layouts

**Interfaces:**
- Consumes: frozen primary opcodes from `bilisa-rv32i.md` §6
- Produces: normative funct3/funct7 (and rd/rs1/rs2 usage notes) for each candidate mnemonic; still **illegal** in RV32I V1 BilVm until decode lands

**Encoding rules (normative — use exactly):**
- R-type custom format: `funct7 | rs2 | rs1 | funct3 | rd | opcode`
- XL_GFX uses custom-0 (`0x0B`) for primary ops; custom-1 (`0x2B`) reserved for future GFX (mark all funct **illegal** / UNALLOC in V1 table footnote).
- XL_SYS uses custom-2 (`0x5B`) only.
- `funct7` owner nibble: GFX ops use `funct7 = 0b0000000 | op_id` with `op_id` in low 7 bits as listed; SYS uses `funct7` with high bit pattern `0b1000000 | op_id` so GFX/SYS never collide if mis-decoded.
- Assign contiguous `funct3=0b000` for all V1 candidates; distinguish solely by `funct7` (simplest illegal-until-mapped story).
- GFX `op_id` 1..12 for the 12 mnemonics in xl-gfx candidate table (order as currently listed in doc).
- SYS `op_id` 1..10 for the 10 ops in xl-sys candidate table (order as listed).
- Document: unknown funct7 → illegal instruction; custom-3 untouched.

- [ ] **Step 1: Replace “encodings not assigned” with tables**

Add an **Encoding (frozen sketch)** section to each XL doc with columns: mnemonic | opcode hex | funct3 | funct7 | notes (rs1/rs2/rd = descriptor ptrs TBD).

- [ ] **Step 2: Cross-link §6**

In `bilisa-rv32i.md` §6 rule 3, replace “remain TBD in xl-*.md” with “see Encoding sections in xl-gfx.md / xl-sys.md”.

- [ ] **Step 3: Verify**

```bash
grep -n 'funct7\|0x0B\|0x5B\|gfx.dot4\|sys.cfg_tile' docs/isa/xl-gfx.md docs/isa/xl-sys.md docs/isa/bilisa-rv32i.md
```

Expected: tables present; no SoftISA file changes.

- [ ] **Step 4: Commit**

```bash
git commit -m "docs: freeze XL_GFX/XL_SYS funct encode tables"
```

---

### Task 3: UEFI/monitor BilVm blast for `bilisa_addi42`

**Files:**
- Modify: `kernel/src/cli.rs` (BilISA blast path)
- Optionally create: `kernel/src/bilisa_blast.rs` if cli would become too large — only if needed
- Modify: `docs/roadmap/phase5-demo.md` (note BilISA blast via monitor)
- Modify: `docs/CHECKPOINT.md` (mark BilVm blast done / next steps)

**Interfaces:**
- Consumes: `PolicyStore::lookup("bilisa_addi42")`, `fixture_addi42_ebreak()`, `BilVm`, `demo_addi42_spec()`, `chamber_ratify`, `artifact_digest` / attestation log append (same as SoftISA `do_blast`)
- Produces: monitor `blast bilisa_addi42` → `cli: RATIFIED <digest>` using BilVm (not SoftISA `EnclaveSlot::blast`)

**Design (normative):**
- SoftISA jobs keep using `blast(&mut EnclaveSlot, BytecodeImage)`.
- For `bilisa_addi42` only: construct `BilVm::new(&code, entry, budget, Cap::Compute)`, `run()`, then `chamber_ratify(&res, &policy.spec)` — **do not** force BilISA through SoftISA `Vm`.
- `job_image` returns None for BilISA; branch in `do_blast` / monitor before SoftISA image load: if PolicyStore hit and name is BilISA, take BilVm path.
- Help text lists `bilisa_addi42`.
- Do **not** add auto-demo BilISA blast to `main.rs` default boot (keeps ratify-gate SoftISA markers stable). Monitor-only is enough.
- AttestationLog append uses BKPOL1 policy digest from PolicyStore.

- [ ] **Step 1: Write failing host/unit-style test if feasible**

Prefer a small `#[cfg(test)]` in cli is hard under UEFI. Instead add or extend a host test in `tools/bilvis` already covering Session; for kernel, document manual MONITOR check. Minimum automated: ensure `PolicyStore::lookup("bilisa_addi42")` still works and add a **host** test under `bilkrnl-core` or bilvis that documents the BilVm ratify digest equals golden `434ecc78…` (already exists — verify still passes).

- [ ] **Step 2: Implement BilVm path in `cli.rs`**

Wire monitor `blast bilisa_addi42` as specified.

- [ ] **Step 3: Verify**

```bash
cargo check -p bilkrnl --target aarch64-unknown-uefi
./scripts/verify.sh --quick
cargo test -p bilkrnl-tests --test test_addi42_golden -q
```

Expected: green; SoftISA auto-demo markers unchanged.

- [ ] **Step 4: Commit**

```bash
git commit -m "feat: allow monitor BilVm blast for bilisa_addi42"
```

---

## Merge order (controller)

1. Merge Task 2 (docs-only) → integration branch.
2. Merge Task 1 (cmp4).
3. Merge Task 3 (BilVm); resolve `cli.rs` if both touched.
4. Final `./scripts/verify.sh --quick` + whole-branch review.
