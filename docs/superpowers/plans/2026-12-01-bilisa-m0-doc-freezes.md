# 3A M0 — Doc hygiene & freezes

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or executing-plans. Checkbox steps for tracking.

**Goal:** Land M0 with **no behavior / golden changes**: accept ADR-0002, align ISA docs with the live V1 stub, freeze custom-1 as AME-collision-reserved, name the strict-decode profile, and clear stale naming (RVM23, fused madd4, xl. vs gfx.).

**Architecture:** Three parallel doc tracks with exclusive ownership. Code under `bilkrnl-core` is **read-only** unless a track explicitly needs a comment-only constant for path tags (prefer deleting fictional `bilisa+xl_*` tags from docs rather than inventing new PATH_TAG values in V1).

**Tech Stack:** Markdown ISA/ADR/roadmap; existing `BilVm` as normative oracle for V1 wording.

## Global Constraints

- Do **not** change SoftISA or BilISA V1 goldens (`tests/system/golden/*`, `tests/bilisa/golden/*`).
- Do **not** change Rust/C execution semantics, Cap discriminants, or `verify.sh` gates beyond doc greps if any.
- SoftISA remains default sealed path; BilISA stays `PATH_TAG=bilisa` only for V1.
- custom-1 (`0x2B`) remains **illegal** in V1; document AME draft collision as reason to keep it empty.
- M1 will change `ECALL`→fault later — M0 docs must describe **current stub**: both `ECALL` and `EBREAK` → Halt (match PARITY / code).
- `./scripts/verify.sh --quick` must stay green; revert PNG churn.
- Exclusive file ownership; commit on task branch only; no push unless asked.
- YAGNI: no `bil.weaken`/`bil.out`, no tariff versioning in code, no RV64 interpreter.

## File ownership (parallel-safe)

| Task | Owns |
|------|------|
| 1 ADR + bilisa-rv32i | `docs/adr/0002-architectural-time-tariff.md` (→ **Accepted**); `docs/isa/bilisa-rv32i.md` only |
| 2 XL docs | `docs/isa/xl-gfx.md`, `docs/isa/xl-sys.md` only |
| 3 Parity / hub / roadmap | `docs/isa/PARITY.md`, `docs/CHECKPOINT.md` (M0 done bullet + durable decision for ADR-0002), `docs/roadmap/3a-bilisa-crucible-evolution.md` (M0 status), `docs/roadmap/2a-bilisa-crucible.md` (custom-1 note if needed), `docs/superpowers/plans/2026-11-30-bilisa-crucible-milestones.md` (check M0 stubs), `docs/glossary/CRUCIBLE.md` only if one-line ADR-0002 pointer needed |

**Merge order:** Task 1 → Task 2 → Task 3 (docs-only; conflicts unlikely).

---

### Task 1: Accept ADR-0002 + freeze `bilisa-rv32i.md`

**Normative doc changes (exact intent):**
1. ADR-0002: **Status: Accepted** · Accepted date 2026-12-01; link 3A M0 complete.
2. `bilisa-rv32i.md`:
   - **System:** Document V1 stub: exact words `ECALL`/`EBREAK` retire as **Halt** (no host syscall); note M1/`bilisa/2` will make `ECALL` a typed fault — do not change code.
   - Replace `xl.pack_rgba8` with `gfx.pack_rgba8` where misnamed.
   - **Strict-decode profile (V1):** name it; undefined encodings (incl. `pause`/noncanonical SYSTEM) → `IllegalOpcode`; cite as intentional stricter-than-loose-compatible policy.
   - **Architectural time:** short section pointing at ADR-0002; charge order charge→cap→fetch→decode→execute; V1 tariff flat 1.
   - **custom-1:** illegal; reserved empty due to draft AME opcode `0x2B` collision risk; GFX growth stays on custom-0 funct7 or future custom-3 — not custom-1.
   - **custom-2/3:** note older manuals’ RV128 lore vs current “custom reserved for non-standard”; BilISA uses them for XL_SYS / future Crucible control.
   - **Future: RV64:** paragraph — sealed base stays RV32I; any RV64 is separate `bilisa64/` path + digests; freeze XL descriptors as 32-bit arena offsets.
   - No “RVM23”; if profiles mentioned, **RVM30 (draft)**.

- [ ] **Step 1:** Edit ADR + bilisa-rv32i  
- [ ] **Step 2:** `rg` sanity; no code edits  
- [ ] **Step 3:** Commit `docs: accept ADR-0002 and freeze bilisa-rv32i M0 wording`

---

### Task 2: XL_GFX / XL_SYS doc freezes

**Normative:**
1. `gfx.madd4`: **not** fused — two roundings (`a*b` then `+c`) matching Rust oracle; pin RNE / no contraction for future ports.
2. Descriptor OOB: spell exact rule — any load/store of descriptor fields or lane `base + i*stride` (stride 0 → width) outside guest mem / failing `len_elems≥4`/`width_bytes==4` → `MemOob` (or existing fault); document addresses touched.
3. custom-1: reinforce **illegal + AME collision reserve** (not “GFX overflow to allocate soon”).
4. `bilisa+xl_gfx` / `bilisa+xl_sys` path tags: **delete as live PATH_TAG claims** or mark “documentation aspiration; V1 uses `PATH_TAG=bilisa` only” — do not invent new code tags in M0.
5. Align `gfx.` naming; XLEN-neutral 32-bit arena offsets for descriptor pointers (freeze TBD → **u32 offsets**).

- [ ] **Step 1:** Edit xl-gfx.md + xl-sys.md  
- [ ] **Step 2:** Commit `docs: freeze XL_GFX/XL_SYS M0 semantics and custom-1 reserve`

---

### Task 3: PARITY, checkpoint, 3A status

**Normative:**
1. PARITY: confirm ECALL/EBREAK Halt; add one-line ADR-0002 / strict-decode / architectural-time pointers; note custom-1 AME reserve.
2. CHECKPOINT: M0 done evidence; durable decision ADR-0002 Accepted; next → M1.
3. `3a-bilisa-crucible-evolution.md`: mark M0 **Done** with commit placeholder for controller to fill; keep M1 as next.
4. Milestone plan checkboxes for M0.1/M0.2.
5. Optional one-line in 2a follow-on that M0 started/done.

- [ ] **Step 1:** Edit hub docs  
- [ ] **Step 2:** Commit `docs: mark 3A M0 complete in checkpoint and parity`

---

## Controller verify (after merge)

```bash
./scripts/verify.sh --quick
git diff --stat origin/main -- tests/system/golden tests/bilisa/golden   # empty
```
