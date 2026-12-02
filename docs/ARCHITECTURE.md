# Architecture

> **Naming:** **Crucible** is the primary isolation substrate name (ADR-0001); **blast chamber** is the alias. APIs stay `chamber_*` / `blast` until an explicit rename. See [`glossary/CRUCIBLE.md`](glossary/CRUCIBLE.md).

![System architecture](assets/examples/architecture.svg)

Standalone Mermaid / draw.io / ASCII: [`diagrams/`](diagrams/README.md). SoftISA layers: ![SoftISA bodies](assets/examples/softisa.svg)

## Layers

| Layer | Path | Role |
|-------|------|------|
| Host | QEMU `virt` aarch64 + AAVMF | Speculative GP CPU (accepted) |
| SoftCPU (opt-in) | `-device bil-softcpu` | C SoftISA body over MMIO (`SOFTCPU=1`) |
| Boot | `kernel/` UEFI app | `bilkrnl: ready`, sealed blasts, serial CLI |
| Core | `bilkrnl-core/` | Caps, SoftISA oracle, enclave, chamber (`no_std`) |
| Host protocol sim | `softcpu` crate | MMIO register seam (**wraps `Vm`**) |
| Verify | `scripts/verify.sh` | Tiered gates + docs refresh |
| Specs (host) | `specs/bil/` + [bsommers/bil](https://github.com/bsommers/bil) | Model-check invariants (not in UEFI TCB) |

## Data flow

```mermaid
flowchart LR
  host[QEMU_KVM_Host] --> uefi[UEFI_Boot]
  uefi --> krnl[bilkrnl_TCB]
  krnl --> load[EnclaveLoad]
  load --> isa[SoftISA_Step]
  isa --> dispose[Dispose_Zero]
  dispose --> chamber[BlastChamber_Ratify]
  chamber --> ok[RatifiedArtifact]
  chamber --> bad[ChamberReject]
```

Source: [`diagrams/architecture.mmd`](diagrams/architecture.mmd).

## Core contracts

### `BytecodeImage` (`BIL1`)

32-byte header: magic `BIL1`, entry `u32`, code length, cap byte, `max_cycles`, `max_out_bytes`, `max_mem_pages`, then code bytes. Encode/decode in `bilkrnl-core::image`. Full layout: [`SOFTISA.md`](SOFTISA.md#bil1-image-header).

### SoftISA (`isa::Vm` + `bil_isa.c`)

Full opcode map, header, and digest framing: [`SOFTISA.md`](SOFTISA.md). Programmer workflow: [`SOFTISA-GUIDE.md`](SOFTISA-GUIDE.md).

- Linear RAM sized by `max_mem_pages * 4096` (ceiling 1 MiB).
- Acc + PC; opcodes `Halt/Nop/LoadImm/Load/Store/AddImm/SubImm/Jmp/Jz/Out/Weaken`.
- `0xE0..=0xEF` → `FaultKind::HostEscapeAttempt` (no host side effects).
- Every `step` charges one cycle; budget overrun → `ExitReason::BudgetExceeded`.
- **1C body:** C port `softcpu/qemu/bil_isa.c` (digest parity via `test-isa`).
- **Host `softcpu` crate:** MMIO protocol only (wraps `Vm`) — not a second SoftISA.

### Enclave lifecycle

`EnclaveSlot`: single-flight. Phases `Loaded` → `Ran` → `Disposed`. Second `load` while busy → `LoadError::Busy`. `dispose` is idempotent; `run` after dispose → `RunError::Disposed`. `blast()` = load→run→dispose. State diagram: [`diagrams/enclave_lifecycle.mmd`](diagrams/enclave_lifecycle.mmd). BilISA has the same lifecycle as a separate type, `bilisa::slot::BilIsaEnclaveSlot` (adds a `BilResidue` post-dispose probe; manifest in [`isa/bilisa-rv32i.md`](isa/bilisa-rv32i.md) §8.2); SoftISA's `EnclaveSlot` is unchanged.

### Blast chamber (2C)

`chamber_ratify(result, RatifySpec)` checks allowed exits, cycle/out ceilings, caps ceiling (`caps_at_exit ≤ required_caps_ceiling`), and `OutPred` (`ExactBytes` / `Sha256Eq` / `LenLe` / `Any`). Success yields `artifact_digest` over exit tag + cycles + out + digests.

Boot markers: `chamber:` (policy), `chamber:rev4:`, `chamber:rot4:`, `chamber:sum4:`.

### Capability poset

`None < Compute < IoOutBounded`. `CapPoset::weaken` only; strengthen → `RatchetViolation`. EFI caps are not in the enum for V1.

## Surfaces (uniform)

| Surface | Adapter |
|---------|---------|
| Core commands | `enclave_load/run/dispose`, `chamber_ratify`, `blast` |
| Serial CLI | `kernel/src/cli.rs` — help + `blast` parity |
| SoftCPU MMIO | `kernel/src/softcpu_mmio.rs` — MAGIC probe / DTB backup |
| Host harness | `tests/` + `scripts/verify.sh` |
| Docs / Pages | `docs/index.html`, rendered assets |

Skipped V1: HTTP/MCP/GUI (no userspace network stack).

## 1C soft-CPU

QEMU C SoftISA + MMIO device landed (opt-in `SOFTCPU=1`); host Rust crate remains an MMIO protocol wrap of `Vm`. RTL deferred. Tracked in [`roadmap/1c-softcpu.md`](roadmap/1c-softcpu.md). Layer honesty: [`../softcpu/README.md`](../softcpu/README.md).

## Formal specs via bil (Bounded Invariant Logic)

[bsommers/bil](https://github.com/bsommers/bil) is the host-side proof language for these contracts (`system` model-check, WP verify, optional Verus emit). See [`roadmap/bil-integration.md`](roadmap/bil-integration.md) and [`specs/bil/enclave_chamber.bil`](../specs/bil/enclave_chamber.bil). **bil is never linked into the UEFI kernel.**
