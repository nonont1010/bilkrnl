---
status: IN PROGRESS — needs resume
next: `cd /home/bill/src/os/bilkrnl && git checkout main && git pull && ./scripts/verify.sh --quick`
depends: [bil-softcpu-rtl]
---

# Handoff — 2026-12-03 (session 2) + 2026-12-04

Read [`docs/CHECKPOINT.md`](CHECKPOINT.md) for the full arc; this file records what landed after it.

## Landed this session (all merged as nonont1010, no CI on either repo)

| Repo | PR | What | Proof |
|------|----|------|-------|
| bil-softcpu-rtl | [#14](https://github.com/nonont1010/bil-softcpu-rtl/pull/14) → `main` @ `6a3a05a` | VexRiscv LiteX sim guest (`soc/vex-chamber-fw`) drives SoftISA (14 vec, RUN+STEP) + BilISA (24 named) BEGIN/RUN/digest/ZEROIZE vs goldens; mailbox LOG port; harness re-checks raw values from `.vec` | `make -C sim litex-vex-chamber` → OK, 52 records, 605 checks/mode; neg control 3 fails; harness mutation caught |
| bilkrnl | [#42](https://github.com/nonont1010/bilkrnl/pull/42) → `main` @ `49ed933` | `bilisa64/draft` custom-3 (`bil.weaken/out/out_buf`) Rust+C, C out channel, cross-XLEN chamber differential (14 workloads identical on RV32/RV64), fixtures 60 named + 320 corpus + `caps_exit` column (re-blessed, draft) | `cargo test -p bilkrnl-core --lib bilisa64` 10/10; `make -C softcpu/qemu test-bilisa64` 3070/3070; `verify.sh --quick` OK |
| bilkrnl | [#43](https://github.com/nonont1010/bilkrnl/pull/43) → `main` @ `59c1b45` | GitHub Pages docs hub: `docs/docs.html` (76 docs, raw + download per doc), `docs/view.html?p=<repo path>` full GFM render (footnotes, Mermaid, anchors, TOC, front matter), every .md link opens in viewer; `scripts/gen-docs-manifest.py --check` in verify; fixed broken User manual link | live https://nonont1010.github.io/bilkrnl/docs.html ; headless Chromium on om1 |
| bilkrnl | [#45](https://github.com/nonont1010/bilkrnl/pull/45) → `main` @ `a2f9fa7` | `bilisa64/draft` Spike/QEMU reference differential (`scripts/bilisa64-ref-diff.sh`, `softcpu/qemu/ref64_diff/`): 60 named + 320 corpus unmodified behind out-of-arena trap shim; x1..x31, mepc, mcause/mtval, arena bytes, digest vs Rust golden; deviations DEV-JALIGN / DEV-FENCE XFAIL (`docs/isa/PARITY.md`) | om1: Spike 204/0 fail/11 xfail/165 skip; QEMU 11.1.2 141/0/11/228; inject control fails; shared Rust+C SRAW mutation caught while lockstep 3070/3070 |
| bilkrnl | `feat/bilisa64-rv64m` (2026-12-04) | `bilisa64/draft` **RV64M**: `MUL*`/`DIV*`/`REM*` + `*W` forms in Rust (`mext64`/`mext32`) and C, RISC-V results (no traps), flat 1-cycle draft tariff; `OP-32` `funct7=1` `funct3∈{1,2,3}` illegal; 6 named `d64_m_*` (replace `d64_mext_mul`), M ops in the tame corpus, fixtures re-blessed (65 named + 320); Spike `rv64im`, QEMU `rv64i,m=true` | unit 11/11; lockstep 3110/3110; Spike 208/0/12 xfail/165 skip, QEMU 145/0/12/228; all `d64_m_*` PASS on both; shared Rust+C `REM x/0` mutation caught by both refs while lockstep 3110/3110; inject control fails |

Rtl#13 (VexRiscv MAGIC probe) had also merged before this session started (not in CHECKPOINT.md).

## Decisions (user, this session)
- "go with option 1; then option 2" (option 1 = Vex guest BEGIN/RUN/digest; option 2 = deepen `bilisa64/draft`).
- "yes, push both, open PRs and merge" — executed; that approval is spent.
- "documenation hub on github pages - need to show FULL rendered Markdown and link for raw Markdown"; "any markdown links need to fully render faithful markdowns with raw option button available too for downloads"; "commit and push. update github pages" — done (#43 merged, Pages built 59c1b45).
- "go with option 3" (wire RV64 into Spike/QEMU diff); "yes, push, open PR and merge" — done (#45); approval spent.
- 2026-12-04: "do 3; then do push/PR/merge as needed" — picked RV64M for option 3 (outside reference available in Spike/QEMU).
- "use linux system om1 whereever possible for tasks" — saved as memory `use-om1-for-tasks`; scratch clones `om1:~/work/bilkrnl-docs`, `om1:~/work/bilkrnl-rv64` (never touch om1 `~/src/os/*`, dirty user work).

## Draft rules introduced (unsealed, documented in roadmap)
`bil.out` = low 8 bits of 64-bit reg; `bil.out_buf` `len > u32::MAX` ⇒ `OutOverflow` (no charge); 64-bit `ptr` untruncated (`MemOob`); `len=0` no-op; custom-0/1/2 still illegal.

## Caveats
- `litex-vex-chamber` ~2.5 min; needs LiteX venv + pythondata-cpu-vexriscv + `~/tools/bilisa-spike` riscv gcc (SKIPs otherwise).
- `bilisa64-ref-diff.sh` is opt-in (not in verify); on om1 Spike needs `~/tools/boost/lib` (script adds it; or `. ~/tools/bil-env.sh`).
- Repo-wide rustfmt/clippy debt pre-exists (not enforced by verify.sh); don't mass-reformat.
- `gh` default account is bsommers; `gh auth switch --user nonont1010` before PRs.
- `verify.sh` regenerates `assets/` + `docs/assets/` — `git checkout -- assets docs/assets` before commit.

## Next (pick one)
1. Board: order ULX3S-85F (user decision).
2. Vex guest: BilISA 256-case corpus / error-path cases from the guest; or XL_ARRAY through the bridge.
3. `bilisa64/draft`: ~~M extension~~ (done 2026-12-04); XL on RV64, or A/C next.
4. RV64 ref-diff follow-ups: compare budget exits vs reference instret; Spike page-crossing misaligned access; QEMU arena-exact RAM to stop skipping MemOob/PcOob.
5. Docs hub follow-ups: math/emoji not rendered (docs' `$` are shell vars); `.planning/` excluded from hub by design.
