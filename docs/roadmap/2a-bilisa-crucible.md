# 2A — BilISA / Crucible / XL_GFX / XL_SYS

**Status:** In progress (ADR Accepted)  
**ADR:** [`adr/0001-bilisa-rv-crucible.md`](../adr/0001-bilisa-rv-crucible.md)  
**Glossary:** [`glossary/CRUCIBLE.md`](../glossary/CRUCIBLE.md)  
**Depends on:** SoftISA sealed path remains green (`./scripts/verify.sh --quick`)

## RISC-V reuse (summary)

- **Yes**, you can implement and extend RISC-V-shaped ISAs: the ISA is an open standard; no fee to implement.
- Put **custom** GPU/systolic ops in **custom opcode spaces**; don’t break the extension framework if you want to say “RISC-V compatible.”
- **Trademark:** “RISC-V” name/logo for commercial products needs RVI membership; non-commercial research use of the name is allowed under brand guidelines. Spell **RISC-V**. Don’t claim official certification casually.
- Spec text is typically CC BY 4.0 if you republish excerpts — attribute.
- This is **not legal advice**; see https://riscv.org/about/faq/ and https://riscv.org/about/brand-guidelines/

## Phases

| Phase | Outcome | Status |
|-------|---------|--------|
| 0 | ADR accepted; glossary: Crucible ↔ blast chamber | **Done** — [`glossary/CRUCIBLE.md`](../glossary/CRUCIBLE.md) |
| 1 | BilISA RV32I subset doc (regs, ops map, vs SoftISA) | **Done** — [`isa/bilisa-rv32i.md`](../isa/bilisa-rv32i.md) |
| 2 | XL_GFX sketch (ops, caps, out digests) | **Done (draft)** — [`isa/xl-gfx.md`](../isa/xl-gfx.md) |
| 3 | XL_SYS sketch (tile pulse, mem ports, out digests) | **Done (draft)** — [`isa/xl-sys.md`](../isa/xl-sys.md) |
| 4 | Host interpreter stub + bilvis mode (optional) | **Done** — `bilkrnl_core::bilisa::BilVm` + bilvis job `bilisa_addi42` |
| 5 | First sealed BilISA crucible fixture + golden | **Done** — `tests/bilisa/golden/addi42_*` + `docs/isa/PARITY.md` |

SoftISA remains stock verify default; BilISA golden is path-tagged and also gated in `verify.sh --quick`.

## Non-goals

Full RV64GC, real GPU driver stack, Google TPU clone, in-tree FPGA for BilISA day one.
