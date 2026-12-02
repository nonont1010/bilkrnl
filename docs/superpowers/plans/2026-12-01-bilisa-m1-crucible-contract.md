# 3A M1 — `bilisa/2` Crucible contract

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or executing-plans. Checkbox steps for tracking.

**Goal:** Make BilISA Crucible-effective: guests can `bil.weaken` and write `out`, `ECALL` is a typed fault, digests carry `BKART2` framing under path tag `bilisa/2`, and the seven SoftISA workloads ratify on BilISA with the same `ExactBytes` (+ fail twins).

**Architecture:** All behavior changes ship as **`PATH_TAG = "bilisa/2"`**. V1 `PATH_TAG = "bilisa"` goldens stay frozen. SoftISA goldens and Cap discriminants unchanged. custom-3 (`0x7B`) is the only new opcode home; custom-1 stays illegal.

**Tech Stack:** Rust `BilVm` (`bilkrnl-core`), host goldens under `tests/bilisa/`, kernel PolicyStore/job_list/monitor blast wiring, Markdown ISA/PARITY/CHECKPOINT.

## Global Constraints

- SoftISA goldens, Cap discriminants (`None=0, Compute=1, IoOutBounded=2`), and SoftISA opcode map are **read-only**.
- V1 BilISA goldens under `tests/bilisa/golden/` and `PATH_TAG=bilisa` **must not churn**.
- custom-1 (`0x2B`) remains illegal (AME collision).
- Charge order stays: charge tariff → `Compute` cap → fetch → decode → execute (ADR-0002).
- Stock `./scripts/verify.sh --quick` green after every task that touches code.
- Exclusive file ownership per task; commit on the task branch only; no push unless asked.
- YAGNI: no EnclaveSlot for BilISA (M2); no C `bil_bilisa.c` (M2); no RV64/RVV; no SoftISA digest changes; no `Sha256Eq` OutPred beyond ExactBytes ports.

## Normative encodings (freeze in Task 1; implement in later tasks)

**Opcode:** custom-3 = `0x7B`. **funct3 = 000** for every Crucible control op. **rd = x0** (writes ignored / illegal if rd≠0 → `IllegalOpcode` with full word preferred via new `IllegalInsn(u32)` when taxonomy lands).

| Mnemonic | funct7 | Form | Semantics |
|----------|--------|------|-----------|
| `bil.weaken` | `0000001` | I-type: imm[11:0] = Cap byte (`0/1/2`); rs1=x0 | `CapPoset::weaken(caps, Cap::from_u8(imm)?)`; strengthen or unknown Cap → `MissingCap` |
| `bil.out` | `0000010` | R-type: rs1 holds value; rs2=x0 | Needs `IoOutBounded`; append **low 8 bits** of `rs1` to `out`; charge 1 out-byte first; overflow → `OutOverflow` |
| `bil.out_buf` | `0000011` | R-type: rs1=ptr, rs2=len | Needs `IoOutBounded`; all-or-nothing copy of `len` bytes from guest `ptr`; charge `len` first; OOB → `MemOob`; overflow → `OutOverflow` |

**SYSTEM:** `EBREAK` (`0x00100073`) → `Halt`. `ECALL` (`0x00000073`) → fault `EnvCall` (new). Other SYSTEM → illegal.

**Tariff (`tariff_id = 1` for `bilisa/2`):** Still flat **1 cycle / insn** in M1 (including XL). Document that non-flat XL tariffs need a new `tariff_id` later — do **not** underprice XL forever; just don't churn M1 acceptance on XL cost tables yet.

**Framing `BKART2`:** New path-local artifact bytes for BilISA `bilisa/2` only:

```text
"BKART2\0" ‖ isa_id_u32_le ‖ isa_version_u16_le ‖ tariff_id_u16_le ‖ fault_kind_u16_le
  ‖ exit_tag_u8 ‖ cycles_u64_le ‖ out_len_u32_le ‖ out ‖ code_digest ‖ out_digest
```

Constants: `isa_id = 2` (BilISA), `isa_version = 2`, `tariff_id = 1`. SoftISA and V1 BilISA keep today's `artifact_bytes` (no BKART2 prefix). `fault_kind_u16`: 0 if Halt/BudgetExceeded; else stable map of `FaultKind` (document table in ISA doc).

**Additive `FaultKind` variants** (shared enum OK; SoftISA never produces them):

| Variant | Meaning |
|---------|---------|
| `EnvCall` | `ECALL` |
| `IllegalInsn(u32)` | Prefer over truncating `IllegalOpcode(u8)` for BilISA undefined encodings going forward; keep `IllegalOpcode(u8)` for SoftISA |
| `XlDescriptor` | Bad XL descriptor shape (optional wire-up if an XL path already returns MemOob — only rename if tests stay clear; else defer rename) |
| `XlState` | XL tile state fault (defer if unused) |
| `MisalignedFetch` | PC misaligned (BilISA already uses `PcOob` — map or alias; prefer keep `PcOob` unless docs demand the name) |

Minimum required for M1 exit: **`EnvCall`** + keep existing faults. Add `IllegalInsn(u32)` if Task 1 specs it; otherwise keep `IllegalOpcode`.

**Image:** BilISA fixtures remain raw RV32I bytes loaded into `BilVm::new` (no SoftISA `BIL1` header). Document reserved “future BilISA image magic” as **design note only** in M1 — do not invent a second loader unless needed for zero-checked reserved bytes; prefer a unit test that documents the rule for a future magic.

**Pinned f32:** Restate in ISA doc: binary32, RNE, no contraction, left-fold lanes, canonical NaN `0x7fc00000` (matches M0 XL docs) — no code change unless a test is missing.

## File ownership

| Task | Owns |
|------|------|
| 1 Spec | `docs/isa/bilisa-rv32i.md`, `docs/isa/PARITY.md` (M1 rows only), `docs/adr/` only if a one-line pointer needed |
| 2 Faults + ECALL + custom-3 ops | `bilkrnl-core/src/isa.rs` (`FaultKind` + SoftISA-safe matches), `bilkrnl-core/src/bilisa/mod.rs`, new `bilkrnl-core/src/bilisa/xl_ctrl.rs` if cleaner |
| 3 BKART2 digest path | `bilkrnl-core/src/bilisa/` framing helpers; `bilkrnl-core/src/enclave.rs` only if adding a BilISA-specific digest entry point **without** changing SoftISA `artifact_digest` |
| 4 Workload ports + goldens | `bilkrnl-core/src/bilisa/` fixtures/specs, `tests/bilisa/`, `bilkrnl-core/src/policy_store.rs` / job_list, `kernel/src/cli.rs` (blast names only), `scripts/verify.sh` BilISA greps if any |
| 5 Hub closeout | `docs/CHECKPOINT.md`, `docs/roadmap/3a-bilisa-crucible-evolution.md`, `docs/superpowers/plans/2026-11-30-bilisa-crucible-milestones.md`, `docs/isa/BILISA-GRAPHICS.md` one-line if needed |

**Merge order:** 1 → 2 → 3 → 4 → 5.

---

### Task 1: Spec custom-3 + ECALL + BKART2 in ISA docs

**Files:** `docs/isa/bilisa-rv32i.md`, `docs/isa/PARITY.md`

- [ ] **Step 1:** Add § custom-3 Crucible control with the encoding table above; mark V1 custom-3 still illegal; `bilisa/2` decodes the three ops.
- [ ] **Step 2:** Update SYSTEM: V1 Halt stub vs `bilisa/2` `ECALL`→`EnvCall`, `EBREAK`→Halt.
- [ ] **Step 3:** Document `BKART2` framing, constants, fault_kind map, `PATH_TAG=bilisa/2`, tariff_id=1 flat.
- [ ] **Step 4:** PARITY: add `bilisa/2` column/notes; V1 rows unchanged.
- [ ] **Step 5:** Commit `docs: spec bilisa/2 custom-3 weaken/out, ECALL fault, BKART2`

---

### Task 2: Implement faults, ECALL, `bil.weaken` / `bil.out` / `bil.out_buf`

**Files:** `bilkrnl-core/src/isa.rs`, `bilkrnl-core/src/bilisa/mod.rs` (+ optional `xl_ctrl.rs`)

**Interfaces:**
- Consumes: `CapPoset::weaken`, `BudgetAccount::charge_out`, existing mem helpers
- Produces: working custom-3 ops under a `bilisa/2` feature path — prefer runtime/path constant `PATH_TAG_V2 = "bilisa/2"` and decode custom-3 whenever building V2 fixtures (V1 fixtures never emit `0x7B`)

- [ ] **Step 1:** Add `FaultKind::EnvCall` (+ `IllegalInsn(u32)` if Task 1 requires). Fix all SoftISA `match` arms to stay exhaustive without behavior change.
- [ ] **Step 2:** TDD: `ECALL` → `ExitReason::Fault(EnvCall)`; `EBREAK` → Halt. V1 goldens that relied on ECALL-as-Halt must **keep using EBREAK** (audit fixtures; `addi42` etc. already use ebreak).
- [ ] **Step 3:** Decode `OP_CUSTOM3 = 0x7B`; implement weaken/out/out_buf per table; undefined custom-3 → illegal.
- [ ] **Step 4:** Unit tests: weaken Compute→ok; strengthen→MissingCap; out without IoOutBounded→MissingCap; out byte ExactBytes; out_buf all-or-nothing overflow; illegal funct7.
- [ ] **Step 5:** `cargo test -p bilkrnl-core` green; commit `feat(bilisa): custom-3 weaken/out + ECALL EnvCall for bilisa/2`

---

### Task 3: `BKART2` artifact framing for `bilisa/2` only

**Files:** Prefer `bilkrnl-core/src/bilisa/digest.rs` (new) exporting `bilisa_artifact_bytes` / `bilisa_artifact_digest`; SoftISA `enclave::artifact_digest` untouched. Kernel BilISA blast paths that hash results must use the BilISA helper for V2 jobs.

- [ ] **Step 1:** Implement BKART2 bytes + digest; unit test stable prefix and field widths.
- [ ] **Step 2:** V1 BilISA jobs keep old framing (or explicitly call legacy helper); V2 uses BKART2.
- [ ] **Step 3:** Commit `feat(bilisa): BKART2 artifact framing for path bilisa/2`

---

### Task 4: Port seven SoftISA workloads + goldens + registry

**Workloads:** `policy`, `rev4`, `rot4`, `sum4`, `cmp4`, `lenN`, `pack2` — idiomatic RV32I + `bil.out*` + `bil.weaken Compute` + `EBREAK`. Same sealed payloads / ExactBytes as SoftISA; cycles/code_digest **will differ** (document). Fail twins mutate sealed payload only.

**Files:** fixtures in `bilisa/mod.rs` or `bilisa/workloads.rs`; `demo_*_spec` with `IoOutBounded` initial caps where needed and Compute ceiling after weaken; PolicyStore names `bilisa2_<name>` (avoid colliding with SoftISA or V1); goldens under `tests/bilisa/golden/v2_*` or `bilisa2_*`; host tests; `job_list`; `kernel/src/cli.rs` blast arms; verify greps if chamber prints digests.

- [ ] **Step 1:** Port smallest (`policy`/`sum4`) end-to-end: ratify ExactBytes + fail twin Reject.
- [ ] **Step 2:** Port remaining five; pin artifact digests.
- [ ] **Step 3:** Fixtures: budget exceed, host-escape N/A on BilISA (skip or illegal-opcode stand-in), illegal custom funct7.
- [ ] **Step 4:** `./scripts/verify.sh --quick` green.
- [ ] **Step 5:** Commit `feat(bilisa): bilisa/2 SoftISA workload acceptance suite`

---

### Task 5: Checkpoint / roadmap closeout

- [ ] Mark M1 Done (or In Progress with landed commits) in `CHECKPOINT.md` + `3a-bilisa-crucible-evolution.md`.
- [ ] Check M1.1/M1.2 stubs in milestone index.
- [ ] Commit `docs: mark 3A M1 bilisa/2 contract status`

---

## Exit gate (definition of done)

1. Seven SoftISA workloads ratify on BilISA `bilisa/2` with identical `ExactBytes` (+ fail twins).
2. `ECALL` → `EnvCall`; `bil.weaken` / `bil.out` / `bil.out_buf` live on custom-3.
3. V2 digests use `BKART2`; V1 + SoftISA digests unchanged.
4. `./scripts/verify.sh --quick` green.

## Parallel track note

SoftCPU live `SOFTCPU=1` e2e already PASSes for all SoftISA jobs (orthogonal). Close that track via `docs/superpowers/plans/2026-12-01-softcpu-live-closeout.md` — do not block M1.
