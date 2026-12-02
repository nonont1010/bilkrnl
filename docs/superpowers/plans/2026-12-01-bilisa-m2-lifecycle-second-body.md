# 3A M2 — BilISA lifecycle + second body

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or executing-plans.

**Goal:** Give BilISA SoftISA-class dispose lifecycle and a second (C) body so `bilisa/2` digests are independently reproducible; land TC-14-style residue coverage.

**Architecture:** Add `BilIsaEnclaveSlot` (or generalize `EnclaveSlot`) for `BilVm` single-flight load→run→dispose with `zero_probe`. Keep SoftISA `EnclaveSlot` behavior unchanged. Port a **C** `bil_bilisa.c` that matches Rust on **`bilisa/2` SoftISA-port workloads** (RV32I + custom-3 control + BKART2). XL_GFX/SYS may decode as illegal in C for M2 if unused by those goldens. Spike/QEMU differential is best-effort / harness stub if timeboxed.

**Tech Stack:** Rust `bilkrnl-core`, C under `softcpu/qemu/` (or `bilisa/c/`) + `make test-bilisa`, Markdown ISA/PARITY/CHECKPOINT.

## Global Constraints

- SoftISA goldens + Cap discriminants + V1 `bilisa/` goldens **frozen**.
- `bilisa/2` goldens under `tests/bilisa/golden/v2_*` must still match after lifecycle wiring (digest framing unchanged).
- custom-1 stays illegal; SoftISA remains default sealed path (do **not** flip product default).
- Stock `./scripts/verify.sh --quick` green after code tasks.
- Exclusive file ownership; commit on task branch; no push unless asked.
- YAGNI: no FPGA; no non-flat XL tariff; no RV64/RVV; no SoftISA sunset.

## Exit gate

1. BilISA path uses typed dispose lifecycle (`Disposed` + `zero_probe`); TC-14-style residue test green.
2. C body agrees with Rust on `bilisa/2` SoftISA-port digests (seven pass workloads minimum; fail twins as capacity allows).
3. State manifest documented (enumerated zeroize fields).
4. Docs/CHECKPOINT: M2 Done or honest partial with remaining Spike/QEMU noted.

## File ownership

| Task | Owns |
|------|------|
| 1 Slot + residue | `bilkrnl-core/src/enclave.rs` and/or new `bilkrnl-core/src/bilisa/slot.rs`; kernel `cli.rs` BilISA blast only; tests for residue |
| 2 State manifest + retire trace | `docs/isa/bilisa-rv32i.md` / PARITY; optional `BilVm` retire log behind test cfg |
| 3 C body + harness | `softcpu/qemu/bil_bilisa.c` (+ headers/Makefile target) **or** `bilisa/c/` if cleaner; do **not** break `bil_isa.c` SoftISA tests |
| 4 Digest lockstep | Host test or `make test-bilisa` comparing C vs Rust on `v2_*` pass fixtures |
| 5 Spike/QEMU (optional) | Docs + stub script OR minimal RV32I subset harness; defer full if blocked |
| 6 Hub closeout | CHECKPOINT, 3a roadmap, milestone index, PARITY EnclaveSlot note |

**Merge order:** 1 → 2 → 3 → 4 → 5 → 6.

---

### Task 1: BilISA `EnclaveSlot` + TC-14 residue

- Mirror SoftISA `load`/`run`/`dispose`/`disposed_mem` for `BilVm` (`new` / `new_v2` as needed).
- Kernel BilISA / `bilisa2_*` blasts should go through the slot (dispose before ratify) instead of ad-hoc `run`+`zeroize` only.
- Test: after dispose, mem/out/regs/xl tile probe all zero (enumerate in test); cannot run again without reload.

- [ ] Implement + tests  
- [ ] `cargo test -p bilkrnl-core` / quick verify  
- [ ] Commit `feat(bilisa): EnclaveSlot lifecycle + TC-14 residue for BilVm`

---

### Task 2: State manifest + optional retire trace

- Document normative zeroize list (mem, out, x[], pc, caps, account, xl_sys, …).
- Optional: `BilVm` per-retire trace under `#[cfg(test)]` or feature for future DPI — YAGNI if it blocks; at least a doc hook.

- [ ] Docs (+ minimal trace if cheap)  
- [ ] Commit `docs(bilisa): state manifest for M2 dispose`

---

### Task 3–4: C `bil_bilisa.c` + digest agreement

- Port enough of `bilisa/2` to run SoftISA-port images: RV32I subset BilVm uses, custom-3 weaken/out/out_buf, ECALL→EnvCall, EBREAK Halt, BKART2 artifact digest (match `bilisa/digest.rs`).
- Harness: feed fixture bytes from Rust tests or golden code digests; compare artifact/out/code digests.
- Wire into `verify.sh` as `make -C … test-bilisa` (quick-safe if no extra deps).

- [ ] C body + harness green on ≥7 pass workloads  
- [ ] Commit `feat(bilisa): C bil_bilisa second body lockstep for bilisa/2`

---

### Task 5: Spike/QEMU differential (timeboxed)

- If blocked on toolchain: document deferred + acceptance criteria; do not fail M2 closeout solely on this if Tasks 1–4 + C lockstep land.
- If easy: script comparing a tiny RV32I bilisa2 image vs Spike.

- [ ] Land or explicitly defer in CHECKPOINT  
- [ ] Commit accordingly  

---

### Task 6: Hub closeout

- Mark M2 Done (or partial) in CHECKPOINT / 3a; next → M3 or deferred Spike.
- Update PARITY “no EnclaveSlot” wording.

- [ ] Commit `docs: mark 3A M2 lifecycle/second-body status`

---

## Parallel tracks (other agents — do not touch this branch’s BilISA slot/C files)

- Diagrams: custom-3 LIVE in `bilisa_isa_map.py` / architecture caption.
- Sibling SoftISA RTL PARITY vectors (`bil-softcpu-rtl`).
- Optional: NaN canonicalisation in `xl_gfx.rs` only (exclusive file).
