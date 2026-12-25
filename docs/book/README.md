# The bilkrnl and Crucible Book

*Execution without inherited trust* — about 100 pages.

| Format | File |
|---|---|
| PDF | [`dist/bilkrnl-book.pdf`](dist/bilkrnl-book.pdf) |
| HTML (one self-contained page) | [`dist/bilkrnl-book.html`](dist/bilkrnl-book.html) |
| LaTeX (figures in `dist/figures/`) | [`dist/bilkrnl-book.tex`](dist/bilkrnl-book.tex) |
| Pandoc source (all chapters in one file) | [`dist/bilkrnl-book.md`](dist/bilkrnl-book.md) |

## Chapters

0. [Background and purpose](00-background-and-purpose.md)
1. [Threat model and lifecycle](01-threat-model-and-lifecycle.md)
2. [SoftISA and the kernel](02-softisa-and-the-kernel.md)
3. [BilISA](03-bilisa.md)
4. [Architectural time and parity](04-architectural-time-and-parity.md)
5. [`XL_GFX`](05-xl-gfx.md)
6. [`XL_SYS`](06-xl-sys.md)
7. [`bilisa64/draft`](07-bilisa64-draft.md)
8. [Formal methods](08-formal-methods.md)
9. [QEMU devices and the hardware bridge](09-devices-and-bridge.md)
10. [RTL and FPGA](10-rtl-and-fpga.md)
11. [Scaling and design space](11-scaling-and-design-space.md)
12. [Critique and roadmap](12-critique-and-roadmap.md)

Appendices: [A. Reference](appendix-a-reference.md) · [B. Verification ledger](appendix-b-ledger.md) · [C. Job ledger](generated-job-ledger.md) · [D. Running and extending](appendix-d-running.md) · [E. Job listings](generated-job-listings.md) · [F. The trusted core in code](generated-source-excerpts.md) · [G. Glossary](appendix-g-glossary.md) · [W. Worked example](generated-worked-example.md)

## Building

```bash
./scripts/build-book.sh
```

Needs `cargo`, `pandoc`, `xelatex`, Chrome or Chromium, and the DejaVu fonts. The files named `generated-*.md` come from [`tools/book-gen`](../../tools/book-gen/src/main.rs); do not edit them. To regenerate them after a code change:

```bash
CARGO_TARGET_DIR=target/book-gen cargo run -q --manifest-path tools/book-gen/Cargo.toml -- .
```

The build stops if they are stale.
