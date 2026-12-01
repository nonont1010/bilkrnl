# BilISA `bilisa_dotpack` crucible golden

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Land path-tagged BilISA sealed job `bilisa_dotpack` that chains live `gfx.dot4` → SW four lanes → `gfx.pack_rgba8`, pins digests with empty-out ExactBytes, and closes the xl-gfx combo open item (Sha256Eq deferred).

**Architecture:** Mirror `bilisa_pack8`: hand-built LE image in `bilisa/mod.rs`, `demo_dotpack_spec`, PolicyStore/`job_list` append, host golden under `tests/bilisa/`, monitor + bilvis BilVm path, verify gate. No SoftISA churn; no SYS drain.

**Tech Stack:** Rust `bilkrnl-core::bilisa`, `bilkrnl-tests`, UEFI `cli`, `bilvis`, Markdown ISA docs.

**Spec:** `docs/superpowers/specs/2026-11-30-bilisa-dotpack-design.md` (approved).

## Global Constraints

- Do **not** change SoftISA goldens (`tests/system/golden/{policy,rev4,rot4,sum4,cmp4,lenN,pack2}_*`) or BilISA `addi42` / `pack8` digests.
- Do **not** change `Cap` discriminant values.
- SoftISA remains default sealed path; BilISA stays `PATH_TAG=bilisa`.
- `OutPred::ExactBytes(b"")` only — **no** `Sha256Eq` for this job.
- Caps `Compute` only (no `IoOutBounded` / SYS drain).
- Trust order: load → run → dispose → chamber_ratify → digest.
- `./scripts/verify.sh --quick` must stay green.
- Commit on feature branch only; no push unless controller asks.
- YAGNI: no new GFX ops; no SoftISA jobs; no assembler.

---

### Task 1: `bilisa_dotpack` fixture, golden, registry, wiring, docs

**Files:**
- Modify: `bilkrnl-core/src/bilisa/mod.rs` — add `FIXTURE_DOTPACK_PACKED`, `fixture_dotpack_ebreak`, `demo_dotpack_spec`, unit test (do **not** change RV32I/custom dispatch)
- Modify: `bilkrnl-core/src/lib.rs` — re-export `fixture_dotpack_ebreak`
- Modify: `bilkrnl-core/src/job.rs` — append id 9 `bilisa_dotpack` → `[JobHandle; 10]`
- Modify: `bilkrnl-core/src/policy_store.rs` — append name + `demo_dotpack_spec` match
- Modify: `kernel/src/cli.rs` — `do_bilisa_dotpack` + blast branch + help/try strings
- Modify: `tools/bilvis/src/session.rs` — load arm (mirror pack8)
- Modify: `tools/bilvis/tests/bilisa_session_path.rs` — session path test
- Create: `tests/bilisa/golden/dotpack_pass.{code_digest,out_digest,artifact_digest}`
- Create: `tests/bilisa/test_dotpack_golden.rs`
- Modify: `tests/Cargo.toml` — `[[test]]` for `test_dotpack_golden`
- Modify: `scripts/verify.sh` — add `--test test_dotpack_golden` next to pack8
- Modify: `docs/isa/PARITY.md` — fixture section
- Modify: `docs/isa/xl-gfx.md` — open item: combo golden landed; Sha256Eq deferred
- Modify: `docs/CHECKPOINT.md` — done row + registry count 10
- Include already-written: `docs/superpowers/specs/2026-11-30-bilisa-dotpack-design.md` (mark Status Approved) + this plan file on the branch

**Produces:**
- `fixture_dotpack_ebreak() -> (u32, Vec<u8>)`
- `demo_dotpack_spec() -> RatifySpec`
- `FIXTURE_DOTPACK_PACKED: u32 = 0x8080_8080`
- PolicyStore / job name `"bilisa_dotpack"`
- Goldens + verify gate

**Normative image layout (little-endian, entry `0`, length `0xA0` = 160 bytes):**

| Region | Offset | Contents |
|--------|--------|----------|
| code | `0x00..0x3C` | 15× `u32` insns (see below), then pad zeros to `0x40` |
| desc A | `0x40` | `base=0x70`, `len_elems=4`, `stride_bytes=0`, `width_bytes=4` |
| desc B | `0x50` | `base=0x80`, same shape |
| desc P | `0x60` | `base=0x90`, same shape (pack source; filled at runtime) |
| lanes A | `0x70` | `f32` `1.0, 0.0, 0.0, 0.0` |
| lanes B | `0x80` | `f32` `0.5, 0.0, 0.0, 0.0` |
| lanes P | `0x90` | 16 zero bytes initially; SW writes `0.5` bits ×4 |

**Instruction stream (exact words):**

```text
0x00  lui  x1, 0                 0x000000b7
0x04  addi x1, x1, 0x40          0x04008093   ; x1 = desc A
0x08  lui  x2, 0                 0x00000137
0x0c  addi x2, x2, 0x50          0x05010113   ; x2 = desc B
0x10  dot4 x6, x1, x2            0x0220830b   ; funct7=0000001 custom-0
0x14  lui  x3, 0                 0x000001b7
0x18  addi x3, x3, 0x90          0x09018193   ; x3 = pack lane base
0x1c  sw   x6, 0(x3)             0x0061a023
0x20  sw   x6, 4(x3)             0x0061a223
0x24  sw   x6, 8(x3)             0x0061a423
0x28  sw   x6, 12(x3)            0x0061a623
0x2c  lui  x1, 0                 0x000000b7
0x30  addi x1, x1, 0x60          0x06008093   ; x1 = desc P
0x34  pack_rgba8 x5, x1          0x0a00828b   ; funct7=0000101
0x38  ebreak                     0x00100073
```

**Expected after `run()`:**
- `exit == Halt`, `out` empty, `cycles == 15`
- `vm.x[6] == 0.5f32.to_bits()`
- `vm.x[5] == 0x8080_8080` (`FIXTURE_DOTPACK_PACKED`)
- `demo_dotpack_spec`: `allowed_exits=[Halt]`, `max_cycles=64`, `max_out_bytes=8`, `required_caps_ceiling=Compute`, `out_predicate=ExactBytes(b"")`

**Registry order (10):**  
`policy, rev4, rot4, sum4, cmp4, lenN, pack2, bilisa_addi42, bilisa_pack8, bilisa_dotpack`

- [ ] **Step 1: Failing golden test**

Add `tests/bilisa/test_dotpack_golden.rs` mirroring `test_pack8_golden.rs` (assert packed + digests + ratify). Register in `tests/Cargo.toml`. Placeholder golden files of `00…` or omit files so the test fails.

Run:
```bash
cargo test -p bilkrnl-tests --test test_dotpack_golden -- --nocapture
```
Expected: FAIL (missing fixture / digests).

- [ ] **Step 2: Implement fixture + unit test in `bilisa/mod.rs`**

Build the 160-byte image exactly as the layout table. Export `demo_dotpack_spec`. Unit test `fixture_dotpack_runs_halt_x5_packed_x6_dot` asserts cycles/GPRs/ratify.

- [ ] **Step 3: Registry + lib export + cli + bilvis**

Append PolicyStore/`job_list`; wire `do_bilisa_dotpack`; bilvis load + session test; update try/help strings to include `bilisa_dotpack`.

- [ ] **Step 4: Pin digests**

Run the golden test; write real hex digests to `tests/bilisa/golden/dotpack_pass.*`. Cross-check empty `out_digest` equals SHA-256 of empty (same as pack8/addi42 out digest `e3b0c442…`).

- [ ] **Step 5: Docs + verify gate**

Update PARITY, xl-gfx open item, CHECKPOINT. Add `test_dotpack_golden` to `verify.sh`. Mark design spec Status: Approved.

- [ ] **Step 6: Verify**

```bash
cargo test -p bilkrnl-core --lib bilisa:: -q
cargo test -p bilkrnl-core --lib job:: -q
cargo test -p bilkrnl-core --lib policy_store:: -q
cargo test -p bilkrnl-tests --test test_addi42_golden -q
cargo test -p bilkrnl-tests --test test_pack8_golden -q
cargo test -p bilkrnl-tests --test test_dotpack_golden -q
cargo test -p bilvis -q
./scripts/verify.sh --quick
# revert PNG-only churn from verify if any:
git checkout -- assets/logo.png docs/assets/ 2>/dev/null || true
```

Expected: all green; `git diff --stat` on protected SoftISA/`addi42`/`pack8` goldens empty.

- [ ] **Step 7: Commit**

```bash
git add <owned files>
git commit -m "feat: add BilISA bilisa_dotpack dot4+pack_rgba8 crucible golden"
```

---

## Controller notes

Single-task plan (one implementer + task review + final review). After approval, finish branch (PR) via superpowers:finishing-a-development-branch.
