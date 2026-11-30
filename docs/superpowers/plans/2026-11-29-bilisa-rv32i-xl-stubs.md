# BilISA RV32I completion + XL_GFX/XL_SYS decode stubs

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Bring `BilVm` to the documented V1 RV32I subset, then land first XL_GFX and XL_SYS decode stubs (1–2 ops each) behind frozen custom opcodes — without SoftISA digest churn.

**Architecture:** Three parallel worktree tracks with exclusive ownership. RV32I fills base decode in `bilisa/mod.rs`. XL tracks add sibling modules `xl_gfx.rs` / `xl_sys.rs` and only the matching `custom-*` arms in `BilVm::step`. Caps stay `None < Compute < IoOutBounded` — **do not renumber `Cap`** (would break SoftISA BKPOL1 digests). XL stubs require `Cap::Compute` only; `GfxCompute`/`SysCompute` remain docs-only.

**Tech Stack:** Rust `bilkrnl-core::bilisa`, host tests, ISA markdown.

## Global Constraints

- Do **not** change SoftISA goldens (`tests/system/golden/{policy,rev4,rot4,sum4,cmp4}_*`) or BilISA `addi42` artifact `434ecc7811148e9137fc1fdacb12f79812cdebb061491502b77ca45ac4a94a21`.
- Do **not** change `Cap` discriminant values (`None=0`, `Compute=1`, `IoOutBounded=2`).
- SoftISA remains default sealed path; BilISA stays `PATH_TAG=bilisa`.
- Custom opcodes: GFX `0x0B`/`0x2B`, SYS `0x5B`, UNALLOC `0x7B` (`bilisa-rv32i.md` §6).
- Trust order: load → run → dispose → chamber_ratify → digest.
- `./scripts/verify.sh --quick` must stay green.
- Exclusive file ownership per task (parallel worktrees).
- Commit on task branch only; no push unless asked.
- YAGNI: no RV64/M/A/F/D/C/V; no full SoftWarp/TPU; no Cap enum expansion.

## File ownership (parallel-safe)

| Task | Owns |
|------|------|
| 1 RV32I | `bilkrnl-core/src/bilisa/mod.rs` **except** any `match` arms for opcodes `0x0B`/`0x2B`/`0x5B`/`0x7B`; new tests under `bilisa` module or `bilkrnl-core` tests for RV32I; `docs/isa/bilisa-rv32i.md` status notes only if needed; `docs/isa/PARITY.md` RV32I rows |
| 2 XL_GFX | `bilkrnl-core/src/bilisa/xl_gfx.rs` (create); `bilkrnl-core/src/bilisa/mod.rs` **only** `mod xl_gfx;` + `OP_CUSTOM0/1` arms calling `xl_gfx`; `docs/isa/xl-gfx.md` descriptor freeze; optional `tests/bilisa/` GFX smoke if golden added |
| 3 XL_SYS | `bilkrnl-core/src/bilisa/xl_sys.rs` (create); `bilkrnl-core/src/bilisa/mod.rs` **only** `mod xl_sys;` + `OP_CUSTOM2` arm; `docs/isa/xl-sys.md` descriptor/tile cfg freeze |

Merge conflict on `mod.rs` is expected: keep all of RV32I fill + both `mod` lines + three custom arms.

---

### Task 1: Complete BilISA V1 RV32I in `BilVm`

**Files:**
- Modify: `bilkrnl-core/src/bilisa/mod.rs` (RV32I decode only)
- Modify/create: unit tests in `bilisa/mod.rs` `#[cfg(test)]` or sibling test module
- Modify: `docs/isa/PARITY.md` — note RV32I completeness level
- Do **not** implement XL custom ops (leave `_ => illegal` for unknown; do not add custom arms — Task 2/3 own those)

**Produces:** Full documented V1 subset from `bilisa-rv32i.md` §4 Included table.

**Implement (normative):**
- Branches: `BLT`, `BGE`, `BLTU`, `BGEU` (signed/unsigned)
- Loads: `LB`, `LH`, `LBU`, `LHU` (+ existing `LW`)
- Stores: `SB`, `SH` (+ existing `SW`)
- OP-IMM: `SLTI`, `SLTIU`, `XORI`, `ORI`, `ANDI`, `SLLI`, `SRLI`, `SRAI` (+ existing `ADDI`)
- OP: `SLL`, `SLT`, `SLTU`, `SRL`, `SRA` (+ existing ADD/SUB/XOR/OR/AND)
- Keep `FENCE` as NOP; `ECALL`/`EBREAK` → Halt (document stub)
- Illegal: bad funct, compressed 16-bit fetch (already), shamt>31 for shifts
- Misaligned load/store: follow current stub policy; if none, use fault on non-naturally-aligned half/word (document in test)
- **Preserve** `fixture_addi42_ebreak` golden bytes and ratify behavior

- [ ] **Step 1: Failing tests** for at least: `BLT` taken, `LH`/`SH`, `SLLI`, `SRA`, one illegal funct3

- [ ] **Step 2: Implement decode**

- [ ] **Step 3: Verify**
```bash
cargo test -p bilkrnl-core --lib bilisa:: -q
cargo test -p bilkrnl-tests --test test_addi42_golden -q
./scripts/verify.sh --quick
```

- [ ] **Step 4: Commit** `feat: complete BilISA V1 RV32I decode in BilVm`

---

### Task 2: XL_GFX decode stub (`pack_rgba8` + descriptor)

**Files:**
- Create: `bilkrnl-core/src/bilisa/xl_gfx.rs`
- Modify: `bilkrnl-core/src/bilisa/mod.rs` — `pub mod xl_gfx;` (or `mod xl_gfx`) + arms for opcode `0x0B` (and `0x2B` → illegal/unalloc for V1 stub)
- Modify: `docs/isa/xl-gfx.md` — freeze **16-byte little-endian descriptor**

**Descriptor V1 (normative — use exactly):**
```text
offset 0  u32 base
offset 4  u32 len_elems
offset 8  u32 stride_bytes   // 0 means dense = width
offset 12 u32 width_bytes    // bytes per element
```
`rs1` = guest address of descriptor A; `rs2` = descriptor B or unused; `rd` = descriptor Dst or scalar result GPR when noted.

**Ops for this stub (only these two):**
1. `gfx.pack_rgba8` — funct7=`0b0000101`, opcode `0x0B`, funct3=`0`: read 4×`f32` from desc A (len_elems≥4, width=4, stride=0→4); pack to one `u32` RGBA8 (saturate 0..1 → 0..255, R in bits 0–7, G 8–15, B 16–23, A 24–31); write `u32` to `x[rd]` (ignore dst descriptor). Soft-float: use Rust `f32` bit patterns from LE RAM.
2. Unknown GFX funct7 → `FaultKind::IllegalOpcode`.

Require `caps >= Cap::Compute`. Charge 1 cycle (already charged by BilVm before dispatch).

**Fixture/test:** unit test builds descriptors + one `pack_rgba8` insn in a tiny BilVm program (ADDI/LUI/SW to build state OR preloaded mem) → assert rd. Prefer calling through `BilVm::step` once arm is wired.

- [ ] **Step 1: Doc descriptor freeze**

- [ ] **Step 2: Failing test for pack_rgba8**

- [ ] **Step 3: Implement xl_gfx + wire custom-0 arm**

- [ ] **Step 4: Verify** `cargo test -p bilkrnl-core --lib bilisa:: -q` and `./scripts/verify.sh --quick`

- [ ] **Step 5: Commit** `feat: add XL_GFX pack_rgba8 decode stub`

---

### Task 3: XL_SYS decode stub (minimal pulse)

**Files:**
- Create: `bilkrnl-core/src/bilisa/xl_sys.rs`
- Modify: `bilkrnl-core/src/bilisa/mod.rs` — `mod xl_sys;` + opcode `0x5B` arm
- Modify: `docs/isa/xl-sys.md` — freeze **tile cfg** blob

**Tile cfg V1 (normative — 16 bytes LE at address in `rs1` for `sys.cfg_tile`):**
```text
offset 0  u16 M
offset 2  u16 N
offset 4  u16 K
offset 6  u16 accum_w_bits   // must be 32 for V1 stub
offset 8  u32 a_base
offset 12 u32 reserved0
```
Keep in `BilVm`-adjacent state inside `XlSysState` stored on `BilVm` **or** in thread-local module state keyed by test — prefer adding `pub xl_sys: XlSysState` field on `BilVm` (Task 3 owns adding the field + `Default` in `BilVm::new`). If that conflicts with Task 1 editing `BilVm::new`, Task 3 only adds `xl_sys: XlSysState::default()` line and the field.

**Ops (only these three):**
1. `sys.cfg_tile` — funct7=`0b1000001`: load cfg from `rs1`; reset pulse_ctr=0; set configured=true
2. `sys.pulse_mac` — funct7=`0b1000100`: if !configured → fault; pulse_ctr += 1; **stub MAC**: add `mem[a_base]` as u32 into internal `acc` (single scalar stub, not full MxNxK)
3. `sys.drain_acc` — funct7=`0b1000101`: write `acc` as LE u32 into `out` (charge out budget via existing BilVm out path — pass `&mut BilVm` or out slice); require Compute

Unknown SYS funct → illegal. custom-3 still illegal at BilVm level.

- [ ] **Step 1: Doc tile cfg freeze**

- [ ] **Step 2: Failing tests** cfg→pulse→drain

- [ ] **Step 3: Implement + wire custom-2**

- [ ] **Step 4: Verify** bilisa tests + verify.sh --quick

- [ ] **Step 5: Commit** `feat: add XL_SYS cfg/pulse/drain decode stub`

---

## Merge order (controller)

1. Merge Task 1 (RV32I) first.
2. Merge Task 2 (GFX) — resolve `mod.rs`.
3. Merge Task 3 (SYS) — resolve `mod.rs` / `BilVm` fields.
4. Final verify + whole-branch review.
