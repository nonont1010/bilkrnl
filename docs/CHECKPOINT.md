---
status: COMPLETE for this session; bil-softcpu-rtl#23 merged (PE 2x2 PASS @ 26.43 MHz)
next: optionally break PE 4x4 FF->MULT18X18D->CCU2C path (24.10 MHz) or try seeds 2-3; sim-only until ULX3S-85F ordered
depends: [bil-softcpu-rtl]
---

# Checkpoint — bilkrnl — 2026-12-03

**Status (as of 2026-12-03, historical):** IN PROGRESS — needs resume · Soft-emu + RTL sim arc green on `main`; **no physical board** · **Branch tip:** `origin/main` @ `f3b44ed` (bilkrnl) · sibling `origin/main` @ `a7e8f0e` (bil-softcpu-rtl)  
**Working tree note:** Primary checkout may still be on stale `docs/fpga-devboard-spike`; resume from `main`. Many leftover worktrees exist under `/home/bill/src/os/bilkrnl-*` and `bil-softcpu-rtl-*` (safe to prune after verifying merges).

## Resume here (2026-12-26 session 3; supersedes older "Resume here" sections)

- **`nextpnr-ecp5` (`--85k`, CABGA381, spd6, `--freq 25`, seed 1, `OUT_DEPTH=256 MAX_PAGES=1`) on `bil-softcpu-rtl` `main` @ `fb84f21`:**
  - PE 2×2: **24.07 MHz** (FAIL at 25.00 MHz, up from 22.18 MHz). Critical path still `u_mem.g_bank[3].bank.0.0.DOB0` (`5.83 ns` `DP16KD` `NOREG` clk-to-q) → bank mux → `u_core` decode/EX → `u_mem`.
  - PE 4×4: canceled after 300s (iter 149k, overuse 421, still routing).
- **Non-speculative IF/ID register stage (`bil-softcpu-rtl` branch `fix/pipe-if-id`, uncommitted edit to `rtl/bil_bilisa_core.sv`):**
  - Replaced `hold_valid_q` / `hold_insn_q` with registered `id_insn_q` (2-phase `C_IF` refill prefetching `pc_q+4`; `C_EX` prefetches `pc_q+8` or re-reads `pc_q+4` on `load_hazard_stall`; `store_hits_if` extended to cover `pc_q+4` and `pc_q+8`). Full latch zeroize on `!rst_n` / `init_i`.
  - **All 8 Verilator BilISA sim targets PASS:** `bilisa-parity` 4156/4156, `bilisa-xl-sweep` 446/446, `bilisa-parity-scalar` 4156/4156, `bilisa-parity-bram` 4156/4156, `bilisa-xl-sweep-bram` 446/446, `bilisa-parity-pipe-bram` 4156/4156, `bilisa-bridge-parity` 5079/5079, `bilisa-wb-parity` 5080/5080.
  - **`nextpnr-ecp5` (same flags, seed 1):**
    - PE 2×2: **26.43 MHz — PASS at 25.00 MHz** (`IFID_PE2_EXIT=0`; 12,366 LUT4, 1,333 CCU2C, 21 DP16KD, 9 MULT18X18D, 6,275 FF).
    - PE 4×4: **24.10 MHz — FAIL at 25.00 MHz** (-0.90 MHz; 13,527 LUT4, 1,564 CCU2C, 21 DP16KD, 21 MULT18X18D, 6,539 FF). Critical path shifted off `DP16KD` to FF → `MULT18X18D` + `CCU2C` chain (15.32 ns logic, 26.16 ns routing).
- **Working tree state:**
  - `bil-softcpu-rtl`: `fix/pipe-if-id` merged as [bil-softcpu-rtl#23](https://github.com/nonont1010/bil-softcpu-rtl/pull/23) (`main` @ `c8c870c`).
  - `bilkrnl`: `main` (this checkpoint PR).
  - Build-host scratch dirs (leave or clean): `~/bilisa-pnr-fb84f21`, `~/bilisa-pnr-ifid`. Nothing running in background.
- **Next:** Optionally trim/register the PE 4×4 `FF → MULT18X18D → CCU2C` path (or test seeds 2–3) to close 25 MHz on PE 4×4 too. Sim-only until ULX3S-85F is ordered.

## Resume here (2026-12-26 session 2; supersedes older "Resume here" sections)

- **Merged to `main`:**
  - `bilkrnl#75` (`1eb41d5`): versioned digests (`BKART1V2`, `BKART3`, `BKPOL2`, `bilisa_dotpack_bound_digest`), local-only `no_std` RFC 2104 HMAC-SHA256 `AttestationQuote`, local CI gate (`scripts/local-ci.sh [--strict|--full]`, `.githooks/pre-commit`, `.githooks/pre-push`, explicit skip count in `verify.sh`). `./scripts/local-ci.sh` passed (142/142 core tests, 6/6 `bil`, 3/3 Lean, 0 skipped).
  - `bil-softcpu-rtl#21` (`a503994`): cherry-picked `.github/CODE_OF_CONDUCT.md` and `.github/CONTRIBUTING.md` from `bsommers/bil-softcpu-rtl`.
  - `bil-softcpu-rtl#22` (`fb84f21`): tariff-invariant BRAM-to-EX critical-path trims (`bil_bilisa_mem.sv`, `bil_bilisa_acct.sv`, `bil_bilisa_core.sv`). All 8 Verilator BilISA sim targets passed (`bilisa-wb-parity` 5080/5080); Yosys `ecp5-synth` (`check -assert`, `OUT_DEPTH=256 MAX_PAGES=1`): PE 2×2 **11,922 LUT4** (was 12,776), 1,334 CCU2C, 6,276 FF; PE 4×4 **12,861 LUT4** (was 13,046), 1,555 CCU2C, 6,540 FF.
- **Later the same day:** `bilkrnl#77` (GitHub Actions) and `#78` (C digest bodies, `bilisa2_dotpack`) merged; see HANDOFF "session 3". The RTL next step below is unchanged.
- **Housekeeping done:** removed merged worktree `../bil-softcpu-rtl-timing` and all stale merged local branches in both repos (only `main` remains locally in each).
- **Decisions (user, verbatim):** "1,2,3 - local only as much as possible., 4- yes continue optimizing doing some research on what is holding us back. ; 5 - sim only for now. I still have to order the board. ; 6 - yes cherry pick and removed merged worktree and stales"
- **Next:** run `nextpnr-ecp5` on build host against `bil-softcpu-rtl` `main` @ `fb84f21` (not installed locally). If still <25 MHz on `-6` silicon, add an IF/ID stage in `bil_bilisa_core.sv` (`PIPE_SCALAR=1`) to break the `5.83 ns` `DP16KD` `NOREG` -> decode -> EX -> commit chain.
- **Untracked (leave alone):** `graphify-out/` in both checkouts.

## Resume here (2026-12-26; supersedes older "Resume here" sections)

- bilkrnl #70 to #74 and bil-softcpu-rtl #20 are merged. Details and open findings: HANDOFF "Checkpoint 2026-12-26".
- `./scripts/verify.sh` churns `assets/` and `docs/assets/`; restore with `git checkout -- assets docs/assets`.
- `graphify-out/` in both checkouts is untracked and not from this work.

## Resume here (2026-12-25; supersedes older "Resume here" sections)

- **RTL:** `../bil-softcpu-rtl-timing`, branch `fix/top-timing`, two commits over `d127a8b`, pushed; PR nonont1010/bil-softcpu-rtl#20 open, not merged. Untracked `sim/build-bilisa-pipe-bram/`, `synth/build-bilisa-fpga/` are build output. Results: HANDOFF "Checkpoint 2026-12-25". Nothing left running on the build host.
- **Book:** branch `docs/book`, pushed; PR #70 open, not merged. 13 chapters and appendices in `docs/book/`, about 100 PDF pages; outputs committed in `docs/book/dist/`; index links added in `docs/index.html`. Rebuild: `./scripts/build-book.sh` (fails if `docs/book/generated-*.md` are stale). Pages serves it only after merge to `main`.
- **Baseline:** `./scripts/verify.sh` ALL GREEN on 2026-12-25 (kernel sources `8d54051`); it churns `assets/` and `docs/assets/`, restore with `git checkout -- assets docs/assets`.
- **Open:** SoftISA dispose zeroizes a clone; two `bil verify` refutations; `ADR-0003` and `bilisa-rv32i.md` are stale in places.
- **Seen, not merged:** fork `bsommers/bil-softcpu-rtl` `main` has two commits dated 2026-12-23 (CODE_OF_CONDUCT.md `f13e1af`, CONTRIBUTING.md `b0603ab`) on an old base.

## Resume here (2026-12-19, tree-mux verified locally; needs nextpnr-ecp5 on build host)

- **Done (uncommitted in `../bil-softcpu-rtl-timing` on `fix/top-timing` @ `51b95f6`):**
  - `rtl/bil_bilisa_top.sv` balanced binary mux tree (`rd_node[1:2*OUT_DEPTH-1]`) replaces linear `always_comb` loop over `outb` (0 `UNOPTFLAT` warnings in Verilator 5.054; 0 `sv2v` warnings).
  - All 8 Verilator sim targets passed (`OUT_DEPTH=4096`):
    - `bilisa-parity`: 4156/4156 ok
    - `bilisa-xl-sweep`: 446/446 ok
    - `bilisa-parity-scalar`: 4156/4156 ok
    - `bilisa-parity-bram`: 4156/4156 ok
    - `bilisa-xl-sweep-bram`: 446/446 ok
    - `bilisa-parity-pipe-bram`: 4156/4156 ok
    - `bilisa-bridge-parity`: 5079/5079 ok
    - `bilisa-wb-parity`: 5080/5080 ok
  - Local `sv2v 0.0.13` + Yosys 0.71+post `ecp5-synth` (`check -assert`) passed for `OUT_DEPTH=256`:
    - PE 2×2: `12,776` LUT4, `1,343` CCU2C, `21` DP16KD, `6,278` TRELLIS_FF (`23,697` cells)
    - PE 4×4: `13,046` LUT4, `1,558` CCU2C, `21` DP16KD, `21` MULT18X18D, `528` L6MUX21, `1,916` PFUMX, `128` TRELLIS_DPR16X4, `6,542` TRELLIS_FF (`23,767` cells)
- **Blocked / remaining:** `nextpnr-ecp5` is not installed locally (only `nextpnr-ice40`). Build host is unnamed in repo files. Run `ecp5-pnr` on the build host in separate copies (with `synth/build*` removed) for `pe` in `2 4`:
  `make -C synth ecp5-pnr TOP=bil_bilisa_fpga_top MAX_PAGES=1 OUT_DEPTH=256 XL_M_MAX=16 XL_N_MAX=16 XL_K_MAX=64 XL_ARRAY=1 XL_BRAM=1 XL_PE_R=$pe XL_PE_C=$pe PIPE_SCALAR=1 ECP5_DEVICE=--85k ECP5_FREQ=25`
  Compare `synth/build-bilisa-fpga/pnr-ecp5.log` fmax against baseline `15.47 / 13.70 MHz` and `51b95f6` `15.12 / 14.96 MHz` (2×2 / 4×4, seed 1).
- **Working tree state (uncommitted):**
  - `bilkrnl`: `M docs/CHECKPOINT.md`, `M docs/HANDOFF.md`, `?? docs/book/`
  - `../bil-softcpu-rtl-timing` (`fix/top-timing` @ `51b95f6`): `M rtl/bil_bilisa_top.sv`, `?? sim/build-bilisa-pipe-bram/`, `?? synth/build-bilisa-fpga/` (other `sim/build-*` dirs are gitignored).
- Nothing running in background. No commits/pushes made.

## Resume here (2026-12-13, handoff: tree-mux change; superseded by 2026-12-19)

- User (latest): "yes, make the tree change and rerun on [build host]", then "checkpoint. I am going to switch agents". **The change is not started.**
- Where: repo `bil-softcpu-rtl`, worktree `../bil-softcpu-rtl-timing`, branch `fix/top-timing` @ `51b95f6` (clean, local only, not pushed, no PR; base `d127a8b`).
- Change: in `rtl/bil_bilisa_top.sv` ("out buffer" block, ~lines 207-218) replace the `always_comb` for-loop read of `outb` with a balanced mux tree, about 8 levels for `OUT_DEPTH` 256 (must work for any power of two >= 4), no added latency. Sketch: generate-built heap `rd_node[1:2*OUT_DEPTH-1]`, leaves = `outb`, node `n` selects on `out_raddr[OUT_AW-$clog2(n+1)]`. Verilator may warn UNOPTFLAT on that form. The block's comment says a bare array read was avoided because of sv2v/Yosys sensitivity problems.
- Then on the build host (see user instructions; export the oss-cad-suite PATH): copy the worktree there, run `make -C sim` for `bilisa-parity`, `-parity-scalar`, `-parity-bram`, `-xl-sweep`, `-xl-sweep-bram`, `-parity-pipe-bram`, `-bridge-parity`, `-wb-parity`; then for PE 2 and 4, in separate copies with `synth/build*` removed:
  `make -C synth ecp5-pnr TOP=bil_bilisa_fpga_top MAX_PAGES=1 OUT_DEPTH=256 XL_M_MAX=16 XL_N_MAX=16 XL_K_MAX=64 XL_ARRAY=1 XL_BRAM=1 XL_PE_R=$pe XL_PE_C=$pe PIPE_SCALAR=1 ECP5_DEVICE=--85k ECP5_FREQ=25`
  Timing log: `synth/build-bilisa-fpga/pnr-ecp5.log`; `make` exits 2 when timing fails even though routing completed.
- Compare fmax with: baseline 15.47 / 13.70 MHz; after `51b95f6` 15.12 / 14.96 MHz (2x2 / 4x4, seed 1).
- Nothing is running. Uncommitted: `docs/CHECKPOINT.md`, `docs/HANDOFF.md` in bilkrnl (commit/push only if asked).

## Resume here (2026-12-13, BilISA + XL size check; supersedes older "Resume here" sections)

- User: "yes, run the size check on [build host] with XL array and BilISA".
- Done: results in HANDOFF "Checkpoint 2026-12-13". Fits (about 19-21% of 84k); fmax 15.47 / 13.70 MHz, fails 25 MHz, passes 12 MHz. Build trees kept in a scratch directory `bilisa-size` on the build host.
- Baseline: `verify.sh --quick` on fresh clone of bilkrnl `8d54051` exit 0 (one SKIP: `bil` CLI not found).
- These HANDOFF and CHECKPOINT edits are uncommitted; no commit or PR was requested.
- Then user: "yes, try the timing fix and re-run both builds". Commit `51b95f6` on bil-softcpu-rtl branch `fix/top-timing` (worktree `../bil-softcpu-rtl-timing`), local only, not pushed. 8 BilISA sim targets pass; fmax 2x2 15.47 -> 15.12, 4x4 13.70 -> 14.96 MHz (seed 1).
- Next limit: linear read mux over `outb` (`rtl/bil_bilisa_top.sv` ~lines 213-217, 256 entries). Not changed yet.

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
