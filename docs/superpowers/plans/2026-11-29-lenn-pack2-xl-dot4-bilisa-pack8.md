# SoftISA lenN/pack2 + XL_GFX dot4/madd4 + BilISA pack8 golden

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Ship SoftISA sealed workloads `lenN` and `pack2`, extend XL_GFX with live `gfx.dot4` / `gfx.madd4` stubs, and land the second path-tagged BilISA crucible golden (`bilisa_pack8`) using existing `gfx.pack_rgba8`.

**Architecture:** Three parallel worktree tracks with exclusive file ownership. SoftISA stays the default sealed product path; BilISA stays `PATH_TAG=bilisa`. Registry growth keeps SoftISA names contiguous, then BilISA names.

**Tech Stack:** Rust (`bilkrnl-core`, UEFI kernel, bilvis), BIL1 IR (`bil1asm`), SoftISA C parity (`softcpu`), Markdown ISA docs.

## Global Constraints

- Do **not** change SoftISA goldens for `policy` / `rev4` / `rot4` / `sum4` / `cmp4` or BilISA `addi42` artifact `434ecc7811148e9137fc1fdacb12f79812cdebb061491502b77ca45ac4a94a21`.
- Do **not** change `Cap` discriminant values (`None=0`, `Compute=1`, `IoOutBounded=2`).
- SoftISA remains default sealed path; BilISA uses `PATH_TAG=bilisa` and BKPOL1 digests.
- Custom opcodes frozen: GFX `0x0B`/`0x2B`, SYS `0x5B`, UNALLOC `0x7B`.
- GFX funct7 frozen: `dot4=0b0000001`, `madd4=0b0000010`, `pack_rgba8=0b0000101` (`docs/isa/xl-gfx.md`).
- Trust order: load → run → dispose → chamber_ratify → digest.
- Stock `./scripts/verify.sh --quick` must stay green.
- Exclusive file ownership per task (parallel worktrees).
- Commit on the task branch only; do not push unless the controller asks.
- YAGNI: no SoftISA shift/xor opcodes; no further GFX ops beyond `dot4`/`madd4`; no SoftCPU live `SOFTCPU=1` requirement for new SoftISA jobs in this plan (update PARITY rows + verify greps when digests known).

## File ownership (parallel-safe)

| Task | Owns (only) |
|------|-------------|
| 1 SoftISA lenN+pack2 | `bilkrnl-core/src/isa.rs` (fixtures after cmp4), `chamber.rs` (`demo_lenN_*` / `demo_pack2_*`), `lib.rs` SoftISA re-exports, `policy_store.rs` SoftISA name rows only (insert `lenN`,`pack2` before BilISA names), `job.rs` SoftISA handles only (ids for SoftISA growth; leave BilISA slots for Task 3), `tools/bil1asm/examples/lenN_*.bil1.ir` + `pack2_*.bil1.ir`, bil1asm lockstep tests for those, `kernel/src/main.rs` SoftISA blast blocks, `kernel/src/cli.rs` SoftISA `job_image` + help for `lenN`/`pack2` only, `tools/bilvis/src/session.rs` SoftISA arms, `tools/bilvis/tests/**` SoftISA session coverage if needed, `tests/system/golden/lenN_*` + `pack2_*`, `tests/system/test_e2e_harness.rs` SoftISA pins, `softcpu/PARITY.md`, `docs/SOFTISA-GUIDE.md`, `docs/HOWTO.md` marker lists, `scripts/verify.sh` SoftISA greps, `docs/CHECKPOINT.md` SoftISA next-step bullets only |
| 2 XL_GFX dot4/madd4 | `bilkrnl-core/src/bilisa/xl_gfx.rs` only (extend; do not remove `pack_rgba8`), `docs/isa/xl-gfx.md` operand notes for `dot4`/`madd4`, `docs/isa/PARITY.md` GFX live-op rows for dot4/madd4 only |
| 3 BilISA pack8 golden | `bilkrnl-core/src/bilisa/mod.rs` **only** `fixture_pack8_*` / `demo_pack8_spec` (+ tests for them); do **not** change RV32I decode or custom dispatch arms; `policy_store.rs` / `job.rs` **only** BilISA `bilisa_pack8` append after SoftISA + `bilisa_addi42`; `lib.rs` BilISA re-exports; `kernel/src/cli.rs` BilISA blast path for `bilisa_pack8` only (mirror `bilisa_addi42`); `tests/bilisa/golden/pack8_*`, `tests/bilisa/test_pack8_golden.rs` (or extend existing bilisa test crate layout), `docs/isa/PARITY.md` BilISA pack8 fixture section, `docs/CHECKPOINT.md` BilISA golden bullet |

**Registry merge rule:** Final order must be SoftISA then BilISA:
`policy, rev4, rot4, sum4, cmp4, lenN, pack2, bilisa_addi42, bilisa_pack8`.
Task 1 may temporarily leave `bilisa_addi42` as last entry (8 jobs). Task 3 appends `bilisa_pack8` (9 jobs) and must re-check SoftISA names if Task 1 already landed.

**Merge order (controller):** Task 2 → Task 1 → Task 3 → final review.

---

### Task 1: SoftISA `lenN` + `pack2` sealed workloads

**Files:** (see ownership table)

**Interfaces:**
- Consumes: SoftISA ops already in `Vm` (`ld`/`st`/`ldi`/`addi`/`subi`/`jz`/`jmp`/`out`/`weaken`/`halt`); `Cap::IoOutBounded` entry → weaken `Compute`; `chamber_ratify` + `OutPred::ExactBytes`
- Produces: `fixture_lenn_pass_program() -> (u32, Vec<u8>)`, `fixture_lenn_fail_program()`, `demo_lenn_pass_spec()`, `demo_lenn_fail_spec()`, same quartet for `pack2`, PolicyStore names `"lenN"` and `"pack2"`, markers `chamber:lenN:` / `chamber:pack2:`

**Semantics — `lenN` (normative):**
- Sealed `@0` = `N` (`u8`, valid demo uses `N=3`), `@1..@4` = payload bytes (4 sealed payload slots).
- `.entry` past sealed prefix (entry = 5).
- Emit exactly `N` Out bytes: for `i` in `0..N`, `ld @(1+i); out`. Then `weaken Compute`, `Halt`.
- Implementation may use a counter loop or unrolled outs for `N≤4`; must stay within `max_cycles: 256`.
- Pass sealed: `03 41 42 43 00` → ExactBytes(`ABC` = `41 42 43`).
- Fail twin: same program, set `code[0]=0x02` → ExactBytes(`AB` = `41 42`); fail spec ExactBytes(`\x41\x42`).
- Budgets: `max_cycles: 256`, `max_out_bytes: 8`, ceiling `Cap::Compute` (match sum4/cmp4 style).

**Semantics — `pack2` (normative):**
- SoftISA has **no** shift opcode — assemble with loops/`addi` only.
- Sealed `@0` = hi nibble (`0x0A`), `@1` = lo nibble (`0x0B`). `.entry` = 2.
- Result byte = `(hi << 4) | lo` computed without shift ISA: start ACC=0; loop `hi` times doing `addi 16`; then add `lo` (via counter of `addi 1` or direct `ld @1` then combine — if no add-reg, keep running sum in `@2`: after hi*16 in `@2`, copy lo into counter and `addi 1` per tick onto `@2`).
- Pass: sealed `0A 0B` → Out `0xAB`; ExactBytes(`\xab`).
- Fail twin: `code[1]=0x00` → Out `0xA0`; fail spec ExactBytes(`\xa0`).
- Budgets: same as `lenN`.

- [ ] **Step 1: Write failing host e2e tests**

In `tests/system/test_e2e_harness.rs`, add `lenn_pass_ratifies_and_pins_digests` and `pack2_pass_ratifies_and_pins_digests` mirroring `cmp4_pass_ratifies_and_pins_digests`.

- [ ] **Step 2: Run tests — expect FAIL**

```bash
cargo test -p bilkrnl-tests --test test_e2e_harness lenn_pass -- --nocapture
cargo test -p bilkrnl-tests --test test_e2e_harness pack2_pass -- --nocapture
```

- [ ] **Step 3: Implement fixtures + IR + registry + kernel/bilvis**

Follow `cmp4`/`sum4` patterns. Assemble IR with bil1asm; fixture bytes must match IR. Register PolicyStore/`job_list` with SoftISA names contiguous. Wire kernel main + cli SoftISA + bilvis SoftISA.

- [ ] **Step 4: Pin goldens**

```bash
cargo test -p bilkrnl-tests --test test_e2e_harness lenn_ -- --nocapture
cargo test -p bilkrnl-tests --test test_e2e_harness pack2_ -- --nocapture
```

Write `tests/system/golden/{lenN,pack2}_pass.artifact_digest` (and sibling digests if sum4/cmp4 pattern requires). Update `softcpu/PARITY.md` + `verify.sh` greps with exact digests.

- [ ] **Step 5: Verify**

```bash
cargo test -p bilkrnl-core --lib job:: policy_store:: -q
cargo test -p bilkrnl-tests --test test_e2e_harness -q
./scripts/verify.sh --quick
```

Expected: all pass; existing SoftISA goldens unchanged (`git diff --stat tests/system/golden/{policy,rev4,rot4,sum4,cmp4}*` empty).

- [ ] **Step 6: Commit**

```bash
git add <owned files only>
git commit -m "feat: add SoftISA lenN and pack2 sealed chamber workloads"
```

---

### Task 2: XL_GFX `dot4` + `madd4` decode stubs

**Files:**
- Modify: `bilkrnl-core/src/bilisa/xl_gfx.rs`
- Modify: `docs/isa/xl-gfx.md` (freeze operand usage for these two rows; leave other TBD rows alone)
- Modify: `docs/isa/PARITY.md` (note live ops)

**Interfaces:**
- Consumes: existing 16B `GfxDescriptor` load path + `vm.load_word`; frozen funct7 values
- Produces: live decode for `gfx.dot4` and `gfx.madd4` through `BilVm::step`; unknown other funct7 still illegal (except existing `pack_rgba8`)

**Semantics — `gfx.dot4` (normative):**
- Encoding: opcode `0x0B`, funct3 `0`, funct7 `0b0000001`.
- `rs1` = descriptor A addr, `rs2` = descriptor B addr, `rd` = scalar result GPR.
- Require both descriptors: `len_elems ≥ 4`, `width_bytes == 4`; stride `0` means dense `4`.
- Read 4×`f32` from A and 4×`f32` from B (same indexing rules as `pack_rgba8`).
- Compute `sum_i A[i]*B[i]` as `f32`; write `f32::to_bits()` into `x[rd]` (ignore `rd==0`).
- Caps: `>= Cap::Compute` (already enforced by BilVm dispatch / existing GFX policy — do not add Cap variants).

**Semantics — `gfx.madd4` (normative):**
- Encoding: opcode `0x0B`, funct3 `0`, funct7 `0b0000010`.
- Three descriptors: A=`rs1`, B=`rs2`, destination descriptor address in `x[rd]` **before** execute (read dest desc from `x[rd]`, then write results into dest buffer; do **not** treat `rd` as scalar GPR for this op).
- Require A,B,Dst: `len_elems ≥ 4`, `width_bytes == 4`.
- For `i` in `0..4`: `dst[i] = a[i]*b[i] + c[i]` where `c` lanes are the **pre-existing** values in the destination buffer (read-modify-write). Soft-float `f32`.
- Write each result with `store_word` / existing BilVm store helper that updates high-water (use the same path RV32I `SW` uses — if only `store_word` exists on BilVm, call it; do not bypass accounting).

**Preserve:** `pack_rgba8` behavior and its unit tests must keep passing.

- [ ] **Step 1: Failing unit tests** for `dot4` and `madd4` through `BilVm::step`

- [ ] **Step 2: Implement dispatch in `xl_gfx::execute`**

Refactor the single-op match into a `funct7` match; share descriptor load helper.

- [ ] **Step 3: Docs + verify**

```bash
cargo test -p bilkrnl-core --lib bilisa:: -q
cargo test -p bilkrnl-tests --test test_addi42_golden -q
./scripts/verify.sh --quick
```

- [ ] **Step 4: Commit**

```bash
git commit -m "feat: add BilISA XL_GFX dot4 and madd4 stubs"
```

---

### Task 3: BilISA `bilisa_pack8` sealed crucible golden

**Files:** (see ownership table)

**Interfaces:**
- Consumes: live `gfx.pack_rgba8`, `BilVm`, `chamber_ratify`, `PATH_TAG=bilisa`, BKPOL1 PolicyStore pattern from `bilisa_addi42`
- Produces: `fixture_pack8_ebreak() -> (u32, Vec<u8>)`, `demo_pack8_spec()`, PolicyStore/`job_list` name `"bilisa_pack8"`, goldens under `tests/bilisa/golden/pack8_*`, host test, optional monitor blast path

**Fixture layout (normative):**
- Guest image is self-contained: sealed `f32` lanes + 16B descriptor + instruction words, little-endian.
- Lanes (pass): `0.0, 0.5, 1.0, 0.25` → packed RGBA8 expected `0x40_FF_80_00` (R=0, G=0x80, B=0xFF, A=0x40) using existing pack_rgba8 rounding (`clamp` then `*255+0.5`).
- Descriptor at a fixed aligned address inside the image (e.g. offset 64): `base=<lanes_addr>`, `len_elems=4`, `stride_bytes=0`, `width_bytes=4`.
- Code at entry `0`: set `x1` = descriptor addr (via `LUI`/`ADDI` or pre-seeded register is **not** allowed — must be instruction stream), execute `pack_rgba8` into `x5`, then `EBREAK` (`0x00100073`).
- Practical construction: build byte vector in Rust fixture helper (like `fixture_addi42_ebreak`), not a full assembler — document the insn words in comments.
- Caps: `Compute`; budget `max_cycles=64`, `max_out_bytes=8`; exit Halt; `out` empty; `OutPred::ExactBytes(b"")`.
- Unit assert: after `run()`, `x[5] == 0x40ff8000` (or the exact packed constant from the lane formula).

**Registry:** Append `"bilisa_pack8"` after `"bilisa_addi42"`. Final list length 9 if Task 1 landed, else 7 if SoftISA not yet merged — **on integration branch after Task 1, length must be 9** with order listed above.

**Monitor:** Mirror `blast bilisa_addi42` BilVm path for `bilisa_pack8` only.

**Goldens:** `tests/bilisa/golden/pack8_pass.{code_digest,out_digest,artifact_digest}` + host test `test_pack8_golden` (same shape as `test_addi42_golden`). Path tag bilisa — never write under `tests/system/golden/`.

- [ ] **Step 1: Failing golden test** (placeholder digests or missing fixture)

- [ ] **Step 2: Implement fixture + spec + registry + monitor path**

- [ ] **Step 3: Compute and pin digests**

```bash
cargo test -p bilkrnl-tests --test test_pack8_golden -- --nocapture
# or whatever test target name matches the crate layout used for addi42
```

- [ ] **Step 4: Verify**

```bash
cargo test -p bilkrnl-core --lib bilisa:: job:: policy_store:: -q
cargo test -p bilkrnl-tests --test test_addi42_golden -q
cargo test -p bilkrnl-tests --test test_pack8_golden -q
./scripts/verify.sh --quick
```

Expected: green; `addi42` digests unchanged; SoftISA system goldens unchanged.

- [ ] **Step 5: Commit**

```bash
git commit -m "feat: add BilISA bilisa_pack8 pack_rgba8 crucible golden"
```

---

## Merge order (controller)

1. Merge Task 2 (GFX-only) → integration branch.
2. Merge Task 1 (SoftISA lenN/pack2); resolve `job.rs`/`policy_store.rs`/`cli.rs` if needed keeping SoftISA contiguous.
3. Merge Task 3 (BilISA pack8); append `bilisa_pack8`; resolve registry to final 9-name order.
4. Final `./scripts/verify.sh --quick` + whole-branch review.
5. Finish branch (PR) via superpowers:finishing-a-development-branch.
