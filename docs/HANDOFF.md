---
status: IN PROGRESS — needs resume
next: `cd /home/bill/src/os/bilkrnl && git checkout main && git pull && ./scripts/verify.sh --quick`
depends: [bil-softcpu-rtl]
---

# Handoff — 2026-12-03 (session 2)

Read [`docs/CHECKPOINT.md`](CHECKPOINT.md) for the full arc; this file records what landed after it.

## Landed this session (both merged as nonont1010, no CI on either repo)

| Repo | PR | What | Proof |
|------|----|------|-------|
| bil-softcpu-rtl | [#14](https://github.com/nonont1010/bil-softcpu-rtl/pull/14) → `main` @ `6a3a05a` | VexRiscv LiteX sim guest (`soc/vex-chamber-fw`) drives SoftISA (14 vec, RUN+STEP) + BilISA (24 named) BEGIN/RUN/digest/ZEROIZE vs goldens; mailbox LOG port; harness re-checks raw values from `.vec` | `make -C sim litex-vex-chamber` → OK, 52 records, 605 checks/mode; neg control 3 fails; harness mutation caught |
| bilkrnl | [#42](https://github.com/nonont1010/bilkrnl/pull/42) → `main` @ `49ed933` | `bilisa64/draft` custom-3 (`bil.weaken/out/out_buf`) Rust+C, C out channel, cross-XLEN chamber differential (14 workloads identical on RV32/RV64), fixtures 60 named + 320 corpus + `caps_exit` column (re-blessed, draft) | `cargo test -p bilkrnl-core --lib bilisa64` 10/10; `make -C softcpu/qemu test-bilisa64` 3070/3070; `verify.sh --quick` OK |
| bilkrnl | [#43](https://github.com/nonont1010/bilkrnl/pull/43) → `main` @ `59c1b45` | GitHub Pages docs hub: `docs/docs.html` (76 docs, raw + download per doc), `docs/view.html?p=<repo path>` full GFM render (footnotes, Mermaid, anchors, TOC, front matter), every .md link opens in viewer; `scripts/gen-docs-manifest.py --check` in verify; fixed broken User manual link | live https://nonont1010.github.io/bilkrnl/docs.html ; headless Chromium on om1 |

Rtl#13 (VexRiscv MAGIC probe) had also merged before this session started (not in CHECKPOINT.md).

## Decisions (user, this session)
- "go with option 1; then option 2" (option 1 = Vex guest BEGIN/RUN/digest; option 2 = deepen `bilisa64/draft`).
- "yes, push both, open PRs and merge" — executed; that approval is spent.
- "documenation hub on github pages - need to show FULL rendered Markdown and link for raw Markdown"; "any markdown links need to fully render faithful markdowns with raw option button available too for downloads"; "commit and push. update github pages" — done (#43 merged, Pages built 59c1b45).
- "use linux system om1 whereever possible for tasks" — saved as memory `use-om1-for-tasks`; scratch clone `om1:~/work/bilkrnl-docs` (never touch om1 `~/src/os/*`, dirty user work).

## Draft rules introduced (unsealed, documented in roadmap)
`bil.out` = low 8 bits of 64-bit reg; `bil.out_buf` `len > u32::MAX` ⇒ `OutOverflow` (no charge); 64-bit `ptr` untruncated (`MemOob`); `len=0` no-op; custom-0/1/2 still illegal.

## Caveats
- `litex-vex-chamber` ~2.5 min; needs LiteX venv + pythondata-cpu-vexriscv + `~/tools/bilisa-spike` riscv gcc (SKIPs otherwise).
- Repo-wide rustfmt/clippy debt pre-exists (not enforced by verify.sh); don't mass-reformat.
- `gh` default account is bsommers; `gh auth switch --user nonont1010` before PRs.
- `verify.sh` regenerates `assets/` + `docs/assets/` — `git checkout -- assets docs/assets` before commit.

## Next (pick one)
1. Board: order ULX3S-85F (user decision).
2. Vex guest: BilISA 256-case corpus / error-path cases from the guest; or XL_ARRAY through the bridge.
3. `bilisa64/draft`: XL on RV64, or M extension; or wire RV64 into Spike/QEMU diff.
4. Commit this HANDOFF via a docs PR (not yet pushed; uncommitted on bilkrnl main).
5. Docs hub follow-ups: math/emoji not rendered (docs' `$` are shell vars); `.planning/` excluded from hub by design.
