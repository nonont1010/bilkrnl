# M4 gap — BilISA RTL `tariff_id=2` / XL_SYS

> Sibling: `/home/bill/src/os/bil-softcpu-rtl` · exclusive BilISA RTL ownership

**Goal:** Extend out-of-tree BilISA RTL so `tariff_id=2` (XL pulse + int8 tile) runs and matches bilkrnl `v2t2_*` digests / C `bil_bilisa.c`. SoftISA suites stay green. Stock bilkrnl `verify.sh` never requires RTL.

**Exit:**
1. `make -C sim bilisa-parity` includes `v2t2_*` (named tensor + key fixtures as capacity allows) green.
2. SoftISA `make -C sim parity` + `make -C synth` still green.
3. `docs/bilisa-status.md` updated (honest: DPI optional).
4. Branch + PR on sibling; bilkrnl hub note only if needed (separate small PR).

## Constraints
- Work in a **dedicated worktree** (`feat/bilisa-m4-xl-tariff2`); do not touch SoftISA core/mmio/synth SoftISA top except docs cross-links.
- Prefer reuse of C semantics in `../bilkrnl/softcpu/qemu/bil_bilisa.c` (tariff 2 tile ops).
- Optional DPI per-retire lockstep is nice-to-have; end-state digests are the gate.
- Use `gh` as `nonont1010` for push/PR.

## Tasks
1. Worktree from sibling `main`; scaffold XL_SYS tile state + pulse tariff accounting in `bil_bilisa_{core,acct,top}.sv`.
2. Accept `tariff_id=2` at `begin`; ingest `v2t2_*` via `tools/gen_bilisa_vectors.py`.
3. Green `bilisa-parity` on new vectors; SoftISA parity/synth unchanged.
4. Docs + PR.
