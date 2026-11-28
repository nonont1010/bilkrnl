---
last_mapped_commit: 6c58a15dd42ca021a26d614734222b09333ac03b
last_mapped_at: 2026-11-28
---
# Structure

**Mapped:** 2026-11-28 (fast onboard)

```text
bilkrnl-core/     Caps, SoftISA Vm, image, enclave, chamber (shared TCB contracts)
kernel/           UEFI guest: boot demos, serial, softcpu_mmio, cli
softcpu/          Host MMIO sim + qemu/ C SoftISA + DEVICE/PARITY docs
tools/bil1asm/    Host BIL1 assembler / lowerer
tests/            Unit, security, integration, system e2e + goldens
specs/bil/        Formal chamber / SoftISA sketches (host CI)
scripts/          verify, qemu run, graphics, ratify-gate
docs/             Hub, SoftISA datasheet/guide, roadmap, CHECKPOINT
docs/roadmap/     Milestone notes (1C softcpu, next-arc, bil-integration, …)
```

## Naming

- Sealed workloads: `fixture_<name>_pass_program`, `demo_<name>_pass_spec`, marker `chamber:<name>:`
- SoftCPU opt-in: `SOFTCPU=1`; stock path = interpreter
