---
last_mapped_commit: a4ca9aa24e2170dc99a1ebabdf0e3fb29d9a79d2
last_mapped_at: 2026-12-01
---
# Structure

**Mapped:** 2026-12-01.

```text
bilkrnl-core/     Caps, SoftISA Vm (isa.rs), image, enclave, chamber, budget, digest,
                  attestation, job (JobHandle), policy_store, bilisa/ (BilVm + xl_gfx + xl_sys)
kernel/           UEFI guest: main (boot demos), serial (+read_line), softcpu_mmio, cli (+monitor)
softcpu/          Host MMIO sim (Rust) + qemu/ (C bil_isa.c, bil-softcpu device) + DEVICE.md/PARITY.md
tools/bil1asm/    Host BIL1 assembler / lowerer; examples/<job>_{pass,fail}.bil1.ir
tools/bilvis/     Host visualizer (bilisa_addi42 mode, BKPOL1 digest)
tests/            unit/ security/ integration/ parity/ bilisa/ system/ perf/ torture/
specs/bil/        Formal chamber / SoftISA sketches (host CI, optional)
scripts/          verify.sh, run-qemu.sh, ratify-gate.sh, build-qemu-bil-softcpu.sh, render-graphics.py
docs/             Hub, SOFTISA*, CHECKPOINT, roadmap/, isa/, adr/, intent/, research/, superpowers/{plans,specs}/
```

## Naming

- Sealed SoftISA workloads: `fixture_<name>_pass_program`, `demo_<name>_pass_spec`, marker `chamber:<name>:`
- BilISA jobs: `bilisa_<name>` (`addi42`, `pack8`, `dotpack`); `PATH_TAG=bilisa`; next contract `bilisa/2`
- SoftCPU opt-in: `SOFTCPU=1`; stock path = interpreter
