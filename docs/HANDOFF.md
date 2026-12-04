---
status: IN PROGRESS — needs resume
next: `cd /home/bill/src/os/bilkrnl && git checkout main && git pull && ./scripts/verify.sh --quick`
depends: [bil-softcpu-rtl]
---

# Handoff — 2026-12-03

Read and verify [`docs/CHECKPOINT.md`](CHECKPOINT.md) first (merged via #40).

**One-liner:** Soft-emu + RTL sim arc green on both mains; no board; next is pull `main` + `--quick`, then ULX3S / VexRiscv LiteX / soft-emu depth.

**Shrink keep:** goal soft-emu+RTL without board; ULX3S-85F preferred; M6=sealed ADR not soft-emu ban; draft tags `bilisa64/draft` + XL `0xD002`; tools `~/tools/bilisa-{spike,qemu}`; SoftISA default; next `git checkout main && git pull && ./scripts/verify.sh --quick`.
