---
status: PAUSED, nothing in progress; VexRiscv sim green; bil-softcpu-rtl#19 merged; no board yet
next: order the ULX3S-85F (user decision)
depends: [bil-softcpu-rtl]
---

# Checkpoint — bilkrnl — 2026-12-03

**Status (as of 2026-12-03, historical):** IN PROGRESS — needs resume · Soft-emu + RTL sim arc green on `main`; **no physical board** · **Branch tip:** `origin/main` @ `f3b44ed` (bilkrnl) · sibling `origin/main` @ `a7e8f0e` (bil-softcpu-rtl)  
**Working tree note:** Primary checkout may still be on stale `docs/fpga-devboard-spike`; resume from `main`. Many leftover worktrees exist under `/home/bill/src/os/bilkrnl-*` and `bil-softcpu-rtl-*` (safe to prune after verifying merges).

## Resume here (2026-12-12, VexRiscv sim run; supersedes older "Resume here" sections)

- VexRiscv LiteX guest reran green on bil-softcpu-rtl `3a90506` (includes PR #18): `litex-vex-magic` OK; `litex-vex-chamber` OK, 52 records, 605 checks/mode, negative control fails as expected.
- [bil-softcpu-rtl#19](https://github.com/nonont1010/bil-softcpu-rtl/pull/19) (`LVX_BUILD` fix) merged: rtl `main` @ `d127a8b`; its worktree and local branch removed. No open work from this session. Remote branch `fix/lvx-build-var` left in place.
- This checkpoint is in [bilkrnl#69](https://github.com/nonont1010/bilkrnl/pull/69) (branch `docs/checkpoint-vexriscv-sim`). If it is merged, switch to `main` and pull; if still open, it awaits the user's merge decision.
- LiteX packages for a remote sim run: the local `bil-softcpu-rtl/.venv-litex` site-packages via `PYTHONPATH`.

## Resume here (2026-12-12, earlier; supersedes older "Resume here" sections)

- `main` @ `3a393f1`; PRs #67 and #68 (ULX3S-85F size check) merged; no open work.
- Baseline: `verify.sh --quick` on a fresh clone of `3a393f1` exited 0 (one SKIP: `bil` CLI not found).
- Seed 3 nextpnr run was killed (not converging); nothing left running.
- This checkpoint edit was uncommitted at the time.

## Resume here (2026-12-10)

- BilISA QEMU device (bilkrnl#65) and the RTL residue fix (bil-softcpu-rtl#17) are done and merged.
- Next: ULX3S order + `synth_ecp5` size check (HANDOFF). Nothing else is in progress.

## 1. Goal & Context

Advance BilISA Crucible past SoftISA-default FPGA wait: soft-emulation (RV32 + draft RV64 + draft XL), RTL sim (DPI, bridges, XL array, LiteX), Spike/QEMU live differentials — without requiring ULX3S silicon yet. SoftISA remains product default (ADR-0003 Proposed). Stock `verify.sh` never requires FPGA/RTL/Spike/QEMU.

## 2. Done this arc (2026-12-03) — with evidence

### bilkrnl (`main` @ `f3b44ed`)

| Landed | PR | Proof |
|--------|-----|-------|
| Native custom-3 host interceptor | [#34](https://github.com/nonont1010/bilkrnl/pull/34) | `BILISA_SPIKE_NATIVE=1 BILISA_SPIKE_ALL=1 ./scripts/bilisa-spike-diff.sh` → 20/20 |
| `bilisa64/draft` Rust soft-emu (`BKART64D`) | [#35](https://github.com/nonont1010/bilkrnl/pull/35) | `cargo test -p bilkrnl-core --lib bilisa64` → 6/6 |
| C `bil_bilisa64` lockstep | [#36](https://github.com/nonont1010/bilkrnl/pull/36) | `make -C softcpu/qemu test-bilisa64` (in `--quick`) |
| DRAFT XL_SYS `tariff_id=0xD002` Rust+C | [#37](https://github.com/nonont1010/bilkrnl/pull/37) | `test_bilisa_xl_draft_c`; sealed `tariff_id=2` frozen |
| Spike live (`~/tools/bilisa-spike`) | [#38](https://github.com/nonont1010/bilkrnl/pull/38) | sealed 7/7 + native Spike cross-check |
| QEMU live (`~/tools/bilisa-qemu`) | [#39](https://github.com/nonont1010/bilkrnl/pull/39) | `BILISA_QEMU_SEALED=1 BILISA_QEMU_ALL=1` → **7/7 PASS** |

### bil-softcpu-rtl (`main` @ `a7e8f0e`)

| Landed | PR | Proof |
|--------|-----|-------|
| DPI per-retire lockstep vs `bil_bilisa_step` | [#9](https://github.com/nonont1010/bil-softcpu-rtl/pull/9) | `make -C sim bilisa-dpi` → LOCKSTEP OK |
| BilISA CSR host bridge | [#10](https://github.com/nonont1010/bil-softcpu-rtl/pull/10) | `make -C sim bilisa-bridge-parity` |
| XL 4×4 PE array (`XL_ARRAY`, tariff-neutral) | [#11](https://github.com/nonont1010/bil-softcpu-rtl/pull/11) | `bilisa-parity` + `bilisa-xl-sweep` |
| Wishbone + CPU-less LiteX sim SoC | [#12](https://github.com/nonont1010/bil-softcpu-rtl/pull/12) | `make -C sim wb-all` / `litex-sim` |

**Open PRs:** none on either repo.

### Prior (still true)

- 3A M0–M5 partial: SoftISA Phase A–C sim/synth; BilISA BRAM/Yosys; ECP5-45F P&R @12 MHz ([rtl#8](https://github.com/nonont1010/bil-softcpu-rtl/pull/8)); board research → prefer **ULX3S-85F** ([bilkrnl#33](https://github.com/nonont1010/bilkrnl/pull/33)).
- ADR-0002 Accepted (architectural tariff ≠ wall clock / FPGA MHz).
- SoftISA default; sealed digests frozen under `bilisa` / `bilisa/2` / SoftISA.

## 3. Durable decisions / corrections

- **M6 ~2027-Q3** = sealed product ADR for `bilisa64/` / `bilisa+rvv` after standards settle — **not** a ban on soft-emu. Soft-emu may proceed under draft tags (`bilisa64/draft`, XL `0xD002`).
- **Systolic encodings:** do not churn sealed `tariff_id=2`; new ops soft-emu under draft tags. PE array is µarch (ADR-0002) — must not change BKART2 cycles.
- **Best board ahead:** ULX3S ECP5-**85F** (not HX8K long-term; Tang Nano Gowin-only).
- **Ubuntu `spike` apt** = SPIFFE tool, not riscv-isa-sim — use `~/tools/bilisa-spike`.
- **QEMU package:** `qemu-system-riscv` (not only `qemu-system-misc`) for `qemu-system-riscv32`.
- **LiteX:** CPU-less sim SoC only; `bus_timeout=None` required for SoftISA BEGIN/ZEROIZE stalls. No VexRiscv/Linux/board claim.
- PRs/merges as **nonont1010** (`gh auth switch --user nonont1010`); bsommers is read-only on these repos.

## 4. Failed / blocked / caveats

- No physical FPGA board yet → on-silicon / constrained pins still open.
- True in-tool Spike/QEMU **custom-3 execute** (patched TCG/extension) still optional; native path is host interceptor + sealed NOP-shim vs real Spike/QEMU.
- XL array can be **slower** in wall-clock than scalar; architectural tariff unchanged.
- Bridge BilISA wrap may still use scalar tile (`XL_ARRAY` not always exposed through bridge).
- `verify.sh` regenerates docs graphics — revert `assets/` / `docs/assets/` before commit.

## 5. Authorizations

- Permitted: commit/push/merge to nonont1010 bilkrnl + bil-softcpu-rtl; force-with-lease on feature branches after rebase; install user-local tools under `~/tools/`.
- SoftISA remains default unless ADR-0003 flip Accepted.
- Do not claim board/on-silicon success.

## 6. Next steps (pick one)

1. **Resume hygiene:** `cd /home/bill/src/os/bilkrnl && git checkout main && git pull && ./scripts/verify.sh --quick`
2. **Board path:** order ULX3S-85F; then LiteX+VexRiscv guest MAGIC on silicon.
3. **Soft-emu depth:** VexRiscv LiteX guest in sim; or expand `bilisa64` beyond smoke; or draft XL → sealed only with new tariff_id + goldens.
4. **Cleanup:** prune stale worktrees (`git worktree list`).

## Resume

```bash
cd /home/bill/src/os/bilkrnl && git checkout main && git pull && ./scripts/verify.sh --quick
cargo test -p bilkrnl-core --lib bilisa64 -q
make -C softcpu/qemu test-bilisa test-bilisa64
BILISA_QEMU_SEALED=1 BILISA_QEMU_ALL=1 ./scripts/bilisa-qemu-diff.sh
BILISA_SPIKE_SEALED=1 ./scripts/bilisa-spike-diff.sh
# sibling:
cd /home/bill/src/os/bil-softcpu-rtl && git checkout main && git pull
make -C sim bilisa-dpi bilisa-parity wb-all
# docs: docs/roadmap/3a-bilisa-crucible-evolution.md · docs/isa/PARITY.md · docs/research/2026-12-03-fpga-devboard-spike.md
# sibling docs: docs/litex-sim.md · docs/bilisa-m5.md
```


## Resume here (2026-12-11, size check)

- ULX3S-85F size check of an RV64 core (stand-in: CVA6 rv64im, no FPU, from a scratch clone): Yosys `synth_ecp5` gives 18.7k LUT4 + 788 carry cells (about 20.3k of 84k, 24%), 6.6k FF, 16 of 156 multipliers; cache RAMs were blackboxed, so treat it as a floor. nextpnr placement agrees (20,431 / 83,640 COMB); pre-route fmax 29.2 MHz.
- Routing was still converging when the session paused; the post-route frequency is not recorded yet.
- Nothing from this check is committed in this repo. Next: record the final numbers in `docs/HANDOFF.md` once routing finishes.
