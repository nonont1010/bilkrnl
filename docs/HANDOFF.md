---
status: IN PROGRESS — needs resume
next: `cd /home/bill/src/os/bilkrnl && git checkout main && git pull && ./scripts/verify.sh --quick`
depends: [bil-softcpu-rtl]
---

# Handoff — 2026-12-03 (session 2) + 2026-12-04 + 2026-12-05

Read [`docs/CHECKPOINT.md`](CHECKPOINT.md) for the full arc; this file records what landed after it.

## Landed this session (all merged as nonont1010, no CI on either repo)

| Repo | PR | What | Proof |
|------|----|------|-------|
| bil-softcpu-rtl | [#14](https://github.com/nonont1010/bil-softcpu-rtl/pull/14) → `main` @ `6a3a05a` | VexRiscv LiteX sim guest (`soc/vex-chamber-fw`) drives SoftISA (14 vec, RUN+STEP) + BilISA (24 named) BEGIN/RUN/digest/ZEROIZE vs goldens; mailbox LOG port; harness re-checks raw values from `.vec` | `make -C sim litex-vex-chamber` → OK, 52 records, 605 checks/mode; neg control 3 fails; harness mutation caught |
| bilkrnl | [#42](https://github.com/nonont1010/bilkrnl/pull/42) → `main` @ `49ed933` | `bilisa64/draft` custom-3 (`bil.weaken/out/out_buf`) Rust+C, C out channel, cross-XLEN chamber differential (14 workloads identical on RV32/RV64), fixtures 60 named + 320 corpus + `caps_exit` column (re-blessed, draft) | `cargo test -p bilkrnl-core --lib bilisa64` 10/10; `make -C softcpu/qemu test-bilisa64` 3070/3070; `verify.sh --quick` OK |
| bilkrnl | [#43](https://github.com/nonont1010/bilkrnl/pull/43) → `main` @ `59c1b45` | GitHub Pages docs hub: `docs/docs.html` (76 docs, raw + download per doc), `docs/view.html?p=<repo path>` full GFM render (footnotes, Mermaid, anchors, TOC, front matter), every .md link opens in viewer; `scripts/gen-docs-manifest.py --check` in verify; fixed broken User manual link | live https://nonont1010.github.io/bilkrnl/docs.html ; headless Chromium on the Linux host |
| bilkrnl | [#45](https://github.com/nonont1010/bilkrnl/pull/45) → `main` @ `a2f9fa7` | `bilisa64/draft` Spike/QEMU reference differential (`scripts/bilisa64-ref-diff.sh`, `softcpu/qemu/ref64_diff/`): 60 named + 320 corpus unmodified behind out-of-arena trap shim; x1..x31, mepc, mcause/mtval, arena bytes, digest vs Rust golden; deviations DEV-JALIGN / DEV-FENCE XFAIL (`docs/isa/PARITY.md`) | Linux host: Spike 204/0 fail/11 xfail/165 skip; QEMU 11.1.2 141/0/11/228; inject control fails; shared Rust+C SRAW mutation caught while lockstep 3070/3070 |
| bilkrnl | [#47](https://github.com/nonont1010/bilkrnl/pull/47) → `main` @ `e85b97d` | `bilisa64/draft` **RV64M**: `MUL*`/`DIV*`/`REM*` + `*W` forms in Rust (`mext64`/`mext32`) and C, RISC-V results (no traps), flat 1-cycle draft tariff; `OP-32` `funct7=1` `funct3∈{1,2,3}` illegal; 6 named `d64_m_*` (replace `d64_mext_mul`), M ops in the tame corpus, fixtures re-blessed (65 named + 320); Spike `rv64im`, QEMU `rv64i,m=true` | unit 11/11; lockstep 3110/3110; Spike 208/0/12 xfail/165 skip, QEMU 145/0/12/228; all `d64_m_*` PASS on both; shared Rust+C `REM x/0` mutation caught by both refs while lockstep 3110/3110; inject control fails |
| bilkrnl | [#48](https://github.com/nonont1010/bilkrnl/pull/48) → `main` @ `dfa364e` | XL on RV64: XL_GFX (`custom-0`, every tariff) + XL_SYS int8 tile v2 (`custom-2`, `BilVm64::new_tariff2`, BKART64D `tariff_id` 2); Rust engines generic over new `xl_host::XlHost` (shared with `bilisa/2`), independent C port (`bil_bilisa64_init_tariff`); draft XLEN rules: untruncated 64-bit operands (`≥2^32` ⇒ MemOob), sign-extended 32-bit results; `tests/bilisa64/fixtures/xl.txt` (923); ref-diff SKIPs XL | sealed RV32 suites unchanged; cross-XLEN per-instruction lockstep 910/910 sealed XL fixtures agree (4929 XL ops, 0 base divergences); C lockstep 10495/10495; 3 mutations caught; Spike 208 / QEMU 145 pass unchanged |
| bilkrnl | [#49](https://github.com/nonont1010/bilkrnl/pull/49) → `main` @ `594a5fb` | `bilisa64/draft` **RV64A + RV64C**: `LR`/`SC`/`AMO*` `.W`/`.D` (misaligned ⇒ `MemOob`, exact-address reservation) and all non-F/D RV64C parcels (IALIGN 16, reserved ⇒ `IllegalInsn(parcel)`) in Rust (`amo`, `expand_c`) and C (`exec_amo`, independent `c_expand`); 47 named `d64_a_*`/`d64_c_*` + 160 A/C corpus; `cexpand.txt` table digest; `DEV-JALIGN` retired; ref-diff `rv64imac` (misaligned atomic accepts access fault; QEMU SKIPs value-defined SC) | spec test `bilisa64_ac_named_semantics`; C lockstep 12155/12155; Spike 406/0 fail/3 xfail, QEMU 282/0/3; shared `AMOMAXU` mutation caught by both refs while lockstep green; inject control fails |
| bilkrnl | [#51](https://github.com/nonont1010/bilkrnl/pull/51) → `main` @ `cb1097b` | `bilisa64/draft` **`0xD002` systolic draft on RV64**: `xl_sys/draft.rs` generic over `XlHost`, `BilVm64::new_xl_draft`, BKART64D `tariff_id` `0xD002`; C `BILISA64_TARIFF_XL_DRAFT` (`sync/zero/halt_tile`, `atomic_add_c`, `pulse_run`); 400-case RV32 draft corpus + 7 `d64x_draft_*` edges in `xl.txt` | cross-XLEN 1310/1310 agree (400 draft), 0 base divergences; C lockstep 15411/15411; C surcharge + Rust `atomic_add_c` mutations caught |
| bilkrnl | [#52](https://github.com/nonont1010/bilkrnl/pull/52) → `main` @ `21722de` | RV64 ref-diff **XL legs**: freestanding RV64 XL interceptor (`softcpu/qemu/ref64_diff/xl_intercept/`, checked-in blob `xl_intercept_blob.h`, `gen_blob.sh [--check]` with `riscv-none-elf-gcc`) behind the trap shim; reference FPU for `gfx.*` f32, reference memory for every byte, XL MemOob ⇒ `mcause` 24; `xl.txt` (1330, tariffs 1/2/`0xD002`) fed to the harness; Spike `rv64imafc`, QEMU `f=true`, guest `mstatus.FS` off | Linux host: Spike 1457 pass / 0 fail / 3 xfail / 462 skip, QEMU 1333 / 0 / 3 / 586 (1051 of 1330 XL pass on both); inject control fails; shared Rust+C bugs, lockstep 15411/15411 each: `atomic_add_c` subtracts ⇒ 107 FAIL per ref, `pack_rgba8` truncates ⇒ 35 FAIL per ref |
| bilkrnl | [#53](https://github.com/nonont1010/bilkrnl/pull/53) → `main` @ `b368fa5` | HANDOFF: build-host name replaced with neutral wording (4 spots). Commit also swept in assets regenerated by `verify.sh` (3 SVGs lost captions) | `verify.sh --quick` OK |
| bilkrnl | [#54](https://github.com/nonont1010/bilkrnl/pull/54) → `main` @ `77255fe` | Restores `assets/` + `docs/assets/` from `21722de` (undoes the #53 sweep) | `git diff 21722de` = HANDOFF only |
| bilkrnl | [#55](https://github.com/nonont1010/bilkrnl/pull/55) → `main` @ `fe84f16` | FPGA research doc: build-host name scrubbed; repo-wide search finds none left | docs only |
| bilkrnl | [#56](https://github.com/nonont1010/bilkrnl/pull/56) → `main` @ `ab5f622` | FPGA research doc §12: boards for RV64 + XL systolic (ULX3S-85F recommended, Arty A7-100T step up; Wukong / Tang 138K / Acorn / Colorlight compared, late-2026 prices), est. ~35–60k LUT4 for an RV64+XL core (no RV64 RTL yet), QEMU → `litex_server` bridge plan | `gen-docs-manifest.py --check` OK; docs only |

Rtl#13 (VexRiscv MAGIC probe) had also merged before this session started (not in CHECKPOINT.md).

## Decisions (user, this session)
- "go with option 1; then option 2" (option 1 = Vex guest BEGIN/RUN/digest; option 2 = deepen `bilisa64/draft`).
- "yes, push both, open PRs and merge" — executed; that approval is spent.
- "documenation hub on github pages - need to show FULL rendered Markdown and link for raw Markdown"; "any markdown links need to fully render faithful markdowns with raw option button available too for downloads"; "commit and push. update github pages" — done (#43 merged, Pages built 59c1b45).
- "go with option 3" (wire RV64 into Spike/QEMU diff); "yes, push, open PR and merge" — done (#45); approval spent.
- 2026-12-04: "do 3; then do push/PR/merge as needed" — picked RV64M for option 3 (outside reference available in Spike/QEMU).
- 2026-12-04: "do XL on RV64; then push/PR/merge as needed" — GFX + tariff-2 tile, shared Rust engine; `0xD002` deferred.
- 2026-12-04: "do XL in Spike/QEMU legs; then push/PR/merge as needed" — interceptor written in C, compiled once and checked in (harness stays toolchain-free); XL MemOob reported as custom `mcause` 24.
- 2026-12-04: "do 0xD002 on RV64; then push/PR/merge as needed" — same Rust draft engine via `XlHost` + independent C port; draft ops illegal under RV64 tariffs 1/2.
- 2026-12-04: "do A/C on RV64; then push/PR/merge as needed" — RV64A + RV64C always on in the draft (no profile gate); `SC` reservation rule follows Spike (exact address, either width).
- 2026-12-05: "remove the [build host] mention from HANDOFF" / "scrub the research doc too" — done (#53, #55); keep the build host unnamed in published files.
- 2026-12-05: "take another pass at the boards I can order … best FPGA to let me test the 64 bit and systolic extensions. and connect up with a QEMU or other interface"; "fold it into the research doc" — done (#56). Purchase itself is still the user's call.
- Run Linux builds and tests on the build host in scratch clones (never in its working checkouts); details in local agent memory, not here.

## Draft rules introduced (unsealed, documented in roadmap)
`bil.out` = low 8 bits of 64-bit reg; `bil.out_buf` `len > u32::MAX` ⇒ `OutOverflow` (no charge); 64-bit `ptr` untruncated (`MemOob`); `len=0` no-op; custom-0/1/2 still illegal.

## Caveats
- `litex-vex-chamber` ~2.5 min; needs LiteX venv + pythondata-cpu-vexriscv + `~/tools/bilisa-spike` riscv gcc (SKIPs otherwise).
- `bilisa64-ref-diff.sh` is opt-in (not in verify); on the build host Spike needs `~/tools/boost/lib` (script adds it; or `. ~/tools/bil-env.sh`).
- Repo-wide rustfmt/clippy debt pre-exists (not enforced by verify.sh); don't mass-reformat.
- `gh` default account is bsommers; `gh auth switch --user nonont1010` before PRs.
- `verify.sh` regenerates `assets/` + `docs/assets/` — `git checkout -- assets docs/assets` before commit.

## Next (pick one)
1. Board: order ULX3S-85F (user decision; see research doc §12). Before/after: Yosys `synth_ecp5` size check of the first RV64 core (overflow 84k LUT4 ⇒ Arty A7-100T / Tang 138K).
2. Vex guest: BilISA 256-case corpus / error-path cases from the guest; or XL_ARRAY through the bridge.
3. `bilisa64/draft`: ~~M extension~~, ~~XL on RV64~~, ~~A/C~~, ~~`0xD002`~~, ~~XL in the Spike/QEMU legs~~ (done 2026-12-04); nothing further queued (item 4 has the ref-diff follow-ups) (native custom-0/2 interceptor).
4. RV64 ref-diff follow-ups: compare budget exits vs reference instret; Spike page-crossing misaligned access; QEMU arena-exact RAM to stop skipping MemOob/PcOob.
5. Docs hub follow-ups: math/emoji not rendered (docs' `$` are shell vars); `.planning/` excluded from hub by design.
6. ~~QEMU ↔ board bridge vs Verilator~~ (done 2026-12-05: `docs/qemu-board-bridge.md`, `scripts/bilisa-board-bridge.sh`; QEMU `bil-softcpu,backend=host:port` ↔ Verilator MMIO server, SoftISA only). `litex_server` shim done 2026-12-06 (sim-proven, bil-softcpu-rtl `tools/litex_mmio_shim.py`). Remaining: a real board; BilISA QEMU device done 2026-12-10 (`-device bil-bilisa`); no RV64 RTL core.

## Checkpoint 2026-12-06 (QEMU ↔ board bridge)
- Done and merged: bil-softcpu-rtl#15 (`e1d74c5`, TCP MMIO server) + bilkrnl#58 (`cbdd564`, `backend=` device property, `bil_mmio_link`, link test, qtest differential, `scripts/bilisa-board-bridge.sh`, `docs/qemu-board-bridge.md`). Sim only.
- Proof: `./scripts/bilisa-board-bridge.sh` → link 437 checks, qtest diff 532 checks, both negative controls fail as required.
- State: `main` clean at `cbdd564` after pull; asset churn restored.
- Next: ULX3S order + `synth_ecp5` size check; BilISA QEMU device.
- Gotcha: qtest drivers must not pipe QEMU stderr (fills and hangs); never `pkill -f` a pattern that appears in your own command line.

## Checkpoint 2026-12-10 (BilISA QEMU device)
- Branch `feat/bilisa-qemu-device` (off `main` @ `7761ac6`).
- Done: `softcpu/qemu/bil-bilisa.c` + build/FDT wiring; `bridge_diff/qtest_bilisa_diff.py`; stage 4 of `scripts/bilisa-board-bridge.sh`; `docs/qemu-board-bridge.md`.
- Proof: 56 pinned fixtures on the C model; protocol transcript and 280 vectors identical to the Verilator RTL; injected fault caught. Sim only.
- RTL residue defect found by this work: fixed in bil-softcpu-rtl#17 (`6f2cdf5`).
- Next: ULX3S order + `synth_ecp5` size check.

## Checkpoint 2026-12-11 (ULX3S-85F size check)
- Stand-in core: CVA6 rv64im, no FPU, scratch clone (not in this repo). No bilkrnl RV64 RTL exists yet.
- Yosys `synth_ecp5`: 18.7k LUT4 + 788 carry cells (about 20.3k of 84k, 24%), 6.6k FF, 16 of 156 multipliers. Cache RAMs were blackboxed, so this is a floor.
- nextpnr-ecp5 (`--85k`, CABGA381, out-of-context, 25 MHz target): placement 20,431 of 83,640 COMB. Post-route fmax 37.13 MHz (seed 2) and 38.82 MHz (seed 4), both PASS at 25 MHz. Seed 3 was killed after about 442k routing iterations without converging (overuse still fluctuating); it has no post-route number.
- Conclusion: the RV64 core fits ULX3S-85F with wide margin, so the 84k overflow fallback (Arty A7-100T / Tang 138K) is not needed for the core alone. XL array and BilISA blocks are not included.
- Next: ULX3S order (user decision).

## Checkpoint 2026-12-13 (ULX3S-85F size check: BilISA + XL array)
- Source: bil-softcpu-rtl `d127a8b`, `bil_bilisa_fpga_top`, XL 16x16x64 (`XL_ARRAY=1 XL_BRAM=1 PIPE_SCALAR=1`), `MAX_PAGES=1 OUT_DEPTH=256`, `--85k` CABGA381 speed 6, 25 MHz target, seed 1.
- PE 2x2: 13,686 LUT4 + 1,287 carry cells (about 16.3k of 84k, 19%), 6.2k FF, 21 DP16KD, 9 multipliers. Fmax 15.47 MHz (FAIL at 25 MHz).
- PE 4x4: 14,909 LUT4 + 1,518 carry cells (about 17.9k, 21%), 6.4k FF, 21 DP16KD, 21 multipliers. Fmax 13.70 MHz (FAIL at 25 MHz).
- Both exceed the repo's 12 MHz ECP5 goal. One seed; routing estimate, not hardware.
- Critical paths are in `rtl/bil_bilisa_top.sv`: the artifact offset adders / `out_raddr` mux (2x2) and the zeroize-verify compare on `zmem_q` (4x4). About three quarters of each delay is routing.
- Sum with the CVA6 floor (not integrated, caches excluded): about 38k of 84k LUT4 (46%), 37 of 156 multipliers with PE 4x4.


### Timing fix attempt (2026-12-13)

bil-softcpu-rtl `51b95f6` (branch `fix/top-timing`, not pushed) registers the artifact offsets and wipe-check compares. Eight BilISA sim targets pass. Fmax (seed 1, 25 MHz target): PE 2x2 15.47 -> 15.12 MHz, PE 4x4 13.70 -> 14.96 MHz; both still fail 25 MHz and pass 12 MHz. The slowest path now runs through the output-buffer read, a 256-entry linear mux over `outb` in `rtl/bil_bilisa_top.sv`.

## Checkpoint 2026-12-25 (tree mux measured)
- bil-softcpu-rtl `fix/top-timing`: the out-buffer read is now a balanced mux tree. Committed on top of `51b95f6`; pushed as PR nonont1010/bil-softcpu-rtl#20 (not merged). The book is PR #70 (not merged).
- Sim on the build host (Verilator 5.055): 8 BilISA targets exit 0 (4156/4156 x4, 446/446 x2, bridge 5079/5079, wb 5080/5080).
- nextpnr-ecp5 (same configuration and flags as 2026-12-13): PE 2x2 22.18 MHz (seed 1); PE 4x4 22.28 / 23.01 / 21.76 MHz (seeds 1 / 2 / 3). All FAIL at 25 MHz, pass 12 MHz.
- Resources: PE 2x2 15,896 TRELLIS_COMB, 6,278 FF, 21 DP16KD, 9 multipliers; PE 4x4 17,432, 6,542, 21, 21 (of 83,640 / 83,640 / 208 / 156).
- Critical paths (seed 1) now start at a guest-memory block RAM read (5.83 ns clock-to-out): 2x2 15.25 ns logic + 29.85 ns routing, 4x4 16.15 + 28.74.
- Book: `docs/book/` (build with `scripts/build-book.sh`). Open findings are listed in its chapter 12; the main one is that the SoftISA `EnclaveSlot` zeroizes a clone, not the live VM (code reading, no test yet).
- `bil verify` (not part of `verify.sh`) refutes guard totality in `enclave_chamber.bil` and `softisa_step.bil`; cause unconfirmed.


## Checkpoint 2026-12-26 (open findings fixed, PRs merged)
- Merged to `main`: bilkrnl #71 (SoftISA dispose), #72 (output-buffer growth, drop without dispose), #73 (`bil verify` in the gate), #74 (datasheet, ADR-0003 note), then #70 (book). bil-softcpu-rtl #20 (timing).
- Still open, each needs a design decision: digests do not bind fault kind, numeric result (`bilisa_dotpack`) or output predicate; attestation is unsigned; no CI. RTL still misses 25 MHz; no physical board.

## Checkpoint 2026-12-26 session 2 (local-only digests/attest/CI, RTL BRAM-to-EX trim, housekeeping)
- Merged to `main`:
  - `bilkrnl#75` (`1eb41d5`): additive `BKART1V2` (`artifact_digest_v2`), `BKART3` (`bilisa_artifact_digest_v3`), `bilisa_dotpack_bound_digest`, `BKPOL2` (`policy_digest_v2`), local-only `no_std` RFC 2104 HMAC-SHA256 `AttestationQuote` (constant-time verify, nonce+key_id, RFC 4231 test), `scripts/local-ci.sh [--strict|--full]`, `.githooks/pre-commit` & `pre-push`, explicit skip counter in `verify.sh`. Proof: `./scripts/local-ci.sh` PASS (142/142 core unit tests, 6/6 `bil`, 3/3 Lean, 0 skipped).
  - `bil-softcpu-rtl#21` (`a503994`): cherry-picked `.github/CODE_OF_CONDUCT.md` and `.github/CONTRIBUTING.md` from `bsommers/bil-softcpu-rtl`.
  - `bil-softcpu-rtl#22` (`fb84f21`): removed IF unaligned byte rotation (`bil_bilisa_mem.sv`), simplified `ok_a`/`ok_b` (`bil_bilisa_acct.sv`), precomputed XL tariff-2 surcharges at `cfg_tile` (`bil_bilisa_core.sv`). Proof: 8/8 Verilator BilISA sim targets PASS (`bilisa-wb-parity` 5080/5080); Yosys `ecp5-synth` (`check -assert`): PE 2×2 11,922 LUT4 (-854), PE 4×4 12,861 LUT4 (-185). Post-route fmax pending `nextpnr-ecp5` on build host.
- Cleaned up: removed merged worktree `../bil-softcpu-rtl-timing` and deleted all stale merged local branches in both repos.
- Board status: sim-only pending user ULX3S-85F order.

## Checkpoint 2026-12-26 session 3 (C digest bodies, dotpack job, GitHub Actions)
- Merged: `bilkrnl#78` (C bodies and pinned vectors for `BKART1V2` / `BKART3`; job `bilisa2_dotpack`; monitor prints versioned digests; book updated; removed the unused `bilisa_dotpack_bound_digest`), `bilkrnl#77` (`.github/workflows/verify.yml`, green on `main`).
- #77 adds hosted CI although session 2 recorded "local only as much as possible"; the user approved GitHub Actions afterwards. The repo is public. To return to local-only, delete the workflow file.
- `bil` is pinned in the workflow to `45787a4`, the last revision that builds without the unpublished `bilz` crate.
- Open: ratification, attestation log and goldens still use the earlier framings; RTL computes only those; attestation is shared-key HMAC only.

