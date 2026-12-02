# BilISA V1 — RV32I-compatible base

[← Documentation hub](../README.md)

**Doc status:** Phase 1 research datasheet · **ISA posture:** RISC-V–compatible, **not** certified or trademark-branded  
**ADR:** [`adr/0001-bilisa-rv-crucible.md`](../adr/0001-bilisa-rv-crucible.md)

---

## 1. Purpose and status

**BilISA** is the staged strategic ISA for Crucible sealed workloads: an **RV32I-compatible** 32-bit integer base, with **XL_GFX** and **XL_SYS** customs confined to the RISC-V **custom** opcode quadrants (see [§7](#7-custom-opcode-reservation)). This document defines **V1 = RV32I subset only**; extension op sketches live in [`xl-gfx.md`](xl-gfx.md) and [`xl-sys.md`](xl-sys.md) (Phase 2–3).

| Claim | Posture |
|-------|---------|
| Instruction semantics (V1) | Match published **RV32I** behavior for the included mnemonics |
| Product naming | **BilISA** (project brand); describe as “RISC-V–compatible research BilISA” |
| Certification / logo | None; no “official RISC-V” or ratified-profile claims unless membership + conformance are pursued later |
| Default sealed path | **[`SOFTISA.md`](../SOFTISA.md)** (ACC/`u8` PC, 11 opcodes, **BIL1**) remains the sealed default until a BilISA Crucible path reaches **PARITY-class** digests |

*(Licensing and trademark notes in ADR and [`2a-bilisa-crucible.md`](../roadmap/2a-bilisa-crucible.md) are informational, not legal advice.)*

---

## 2. Crucible trust order

Isolation substrate: **Crucible** (alias: blast chamber). Trust is **not** granted on halt alone.

```
load → run → dispose → crucible_ratify → digest
```

| Stage | Role |
|-------|------|
| **load** | Copy sealed image + policy (`max_cycles`, `max_out_bytes`, caps ceiling, mem budget) into the guest arena |
| **run** | Interpret until `Halt`, budget fault, or architectural trap |
| **dispose** | Tear down mutable guest state; freeze attested fields (`out`, digests, exit tag, cycles, caps_at_exit) |
| **crucible_ratify** | `RatifySpec`: allowed exits, ceilings, caps monotonicity, **OutPred** |
| **digest** | `artifact_digest` over exit + cycles + `out` + `code_digest` + `out_digest` (path-tagged; see [§7](#7-digests--outpred-v1)) |

BilISA does not relax dispose-before-ratify. Host escape via guest “syscall” encodings is out of scope for V1 (illegal or chamber-defined fault).

---

## 3. Machine model

Direct, sequential execution: one architectural commit per instruction retire (no branch speculation in the reference model).

| Resource | V1 model | Notes |
|----------|----------|-------|
| **GPRs** | `x0`–`x31`, `x0` hard-wired **zero** | RV32I calling convention applies to demos; ABI doc deferred |
| **PC** | `u32` | Current instruction address; 4-byte aligned fetches for 32-bit instructions |
| **RAM** | Little-endian linear byte array | Load/store width LE; misaligned access policy = **RV32I** (allowed at byte/halfword/word granularity per spec) |
| **Cycles** | `u64` architectural tariff budget | V1 charges a deterministic flat tariff of `1` before cap/fetch; see [§6](#6-architectural-time) |
| **`out`** | Bounded byte FIFO | `max_out_bytes`; overflow → architectural fault |
| **Caps** | `Cap` poset (Crucible) | Same weaken-only ratchet as SoftISA: `None < Compute < IoOutBounded`; see [SOFTISA.md — Capability ratchet](../SOFTISA.md#capability-ratchet) |

![BilISA CPU model: architectural state, accounting, XL tile state and Crucible trust order](../assets/examples/bilisa-cpu-model.svg)

*Figure 1 — `BilVm` machine model. Every access feeds the same `BudgetAccount` (first and last byte → page high-water); `sys.drain_acc` is the only writer of `out` and needs `IoOutBounded`. See also the [graphics gallery](BILISA-GRAPHICS.md).*

**Endianness:** all multi-byte quantities in RAM and instruction immediates are **little-endian** (RISC-V default).

**Image container (V1 demos):** reuse **BIL1** header semantics where possible until a BilISA-specific image magic is specified in Phase 5; entry must point at a 4-byte-aligned code region. Details TBD in crucible loader stub — this datasheet does not freeze a second header until PARITY fixtures exist.

---

## 4. V1 RV32I subset

V1 implements the **RV32I** base integer ISA only. Mnemonics and encodings follow the public RISC-V specification for the operations listed below.

### Included (V1)

| Class | Mnemonics |
|-------|-----------|
| **U-type** | `LUI`, `AUIPC` |
| **J-type** | `JAL` |
| **I-type (jump/load/immediate)** | `JALR`; `LB`, `LH`, `LW`, `LBU`, `LHU`; `ADDI`, `SLTI`, `SLTIU`, `XORI`, `ORI`, `ANDI`; `SLLI`, `SRLI`, `SRAI` |
| **S-type** | `SB`, `SH`, `SW` |
| **B-type** | `BEQ`, `BNE`, `BLT`, `BGE`, `BLTU`, `BGEU` |
| **R-type** | `ADD`, `SUB`, `SLL`, `SLT`, `SLTU`, `XOR`, `SRL`, `SRA`, `OR`, `AND` |
| **Synchronization** | `FENCE` (I/O `fence` subset as RV32I; `fence.tso` / `pause` = **illegal** unless added explicitly) |
| **System (minimal)** | `ECALL` and `EBREAK` both retire as **Halt** in the V1 stub (no host syscall); M1 / `bilisa/2` will make `ECALL` a typed fault |

### Explicitly excluded (V1)

| Extension | Reason |
|-----------|--------|
| **M** | Integer multiply/divide/rem |
| **A** | Atomics (`LR`/`SC`, `AMO*`) |
| **F** / **D** | Single/double float |
| **C** | Compressed (`RVC`) 16-bit instructions |
| **V** | Vector |
| **Zicsr** / **Zifencei** | CSR and `fence.i` (no PC/CSR model in V1 crucible stub) |
| **RV64** | `*W` ops, 64-bit registers, `LD`/`SD`, upper XLEN |
| **H** | Hypervisor |
| **B** (bitmanip), **K** (crypto), **P** (packed SIMD), etc. | Standard and semi-standard extensions not in RV32I base |

Any encoding reserved for the above or for unallocated **custom** quadrants decodes as **illegal instruction** in V1 (see [§5](#5-encoding--illegal-instruction)).

---

## 5. Encoding and illegal-instruction

### Strict-decode profile (V1)

BilISA V1 names its decoding policy the **Strict-decode profile (V1)**. Any encoding not explicitly defined by the V1 table decodes to `IllegalOpcode`, including `pause`, noncanonical `SYSTEM` encodings, unknown custom function fields, and encodings from excluded extensions. This is an intentional stricter-than-loose-compatible policy: reserved or undefined encodings are never accepted as NOPs or aliases.

- **Instruction length:** 32 bits, little-endian in memory (`inst[7:0]` at `PC`).
- **Illegal instruction:** any 32-bit word that is not a listed V1 RV32I encoding, any **16-bit** fetch pattern (compressed not supported), any opcode routed to unallocated custom space (§7), and any excluded extension opcode.
- **Undefined `funct3`/`funct7`/`opcode` combinations:** illegal (do not treat as NOP).
- **Writes to `x0`:** no architectural register write (RV32I rule).
- **`JALR` LSB of target:** cleared to 0 per RISC-V.
- **Shift immediate encodings:** `SLLI`/`SRLI`/`SRAI` shamt range per RV32I; illegal shamt → illegal instruction (implementation choice must match goldens).
- **PC alignment:** `JAL`/`branch` targets follow RV32I; PC-on-fault reporting is implementation-defined but stable per fixture.

Reference bit patterns: use the canonical RISC-V instruction encoding chapters; this repo does not duplicate opcode hex tables in V1.

---

## 6. Architectural time

Architectural time follows [ADR-0002](../adr/0002-architectural-time-tariff.md): `cycles` is a deterministic tariff counter, not wall-clock or implementation timing. Every V1 step follows the normative order **charge → cap → fetch → decode → execute**. The V1 tariff is flat `1` per instruction, including instructions that subsequently fault.

![BilISA target microarchitecture: in-order core, retire-time accounting, post-commit XL engines, base+bound SRAM, MICRORESET](../assets/examples/bilisa-microarchitecture.svg)

*Figure 3 — **Target model, not shipped RTL** (ADR-0002 + [3A research](../research/2026-11-30-bilisa-crucible-isa-microarch.md)). Physical speedups (pipelining, banking, array width) may change wall time but never tariff `cycles`, `out`, or digests.*

---

## 7. Custom-opcode reservation

Custom BilISA extensions use only the RISC-V **custom-0 … custom-3** primary-opcode quadrants (`inst[6:0]` in the ratified unprivileged encoding map). Hex values in the table below are the RISC-V unprivileged **custom-*** major opcodes; BilISA assigns **owners** for compatible research use — not RVI certification or trademark claims.

In the V1 `BilVm`, custom space is **not** all-illegal: `gfx.pack_rgba8` (custom-0) and `sys.cfg_tile` / `sys.pulse_mac` / `sys.drain_acc` (custom-2) are live. Every other custom-0..3 encoding (unknown `funct3`/`funct7`, all of custom-1 and custom-3) remains **illegal**.

![BilISA ISA map: RV32I base, custom-0 XL_GFX, custom-1 AME reserve, custom-2 XL_SYS, custom-3 future control](../assets/examples/bilisa-isa-map.svg)

*Figure 2 — Opcode map. Solid = decoded by `BilVm` today (`dot4`/`madd4`/`pack_rgba8`, `cfg_tile`/`pulse_mac`/`drain_acc`); dashed = reserved/empty; custom-3 (`bil.weaken`, `bil.out`) is an M1 / `bilisa/2` target only.*

### Allocation table (frozen)

| Quadrant | `opcode[6:0]` (binary) | Hex (`inst[6:0]`) | Owner | V1 behavior |
|----------|------------------------|-------------------|-------|-------------|
| **custom-0** | `0001011` | `0x0B` | **XL_GFX** | `pack_rgba8` live (`funct3=0`, `funct7=0b0000101`); all else illegal; see [`xl-gfx.md`](xl-gfx.md) |
| **custom-1** | `0101011` | `0x2B` | **AME collision reserve** | Illegal and intentionally empty because draft AME also uses opcode `0x2B`; never XL_GFX overflow |
| **custom-2** | `1011011` | `0x5B` | **XL_SYS** | `cfg_tile` / `pulse_mac` / `drain_acc` live (`funct3=0`); all else illegal; `drain_acc` needs `IoOutBounded`; see [`xl-sys.md`](xl-sys.md) |
| **custom-3** | `1111011` | `0x7B` | **Future Crucible control reserve** | Illegal |

Rules:

1. No XL_GFX / XL_SYS opcode ships in the RV32I V1 interpreter without an update to this table.
2. Do not repurpose standard RV32I encodings for customs.
3. **funct3 / funct7 / immediate layouts** for XL ops are **not** fixed here — see Encoding sections in [`xl-gfx.md`](xl-gfx.md) and [`xl-sys.md`](xl-sys.md).
4. XL_GFX growth remains on custom-0 under new `funct7` assignments, or may use a future custom-3 allocation; it must not use custom-1.

Older RISC-V manuals associated custom-2/custom-3 with RV128 encoding lore. Current guidance reserves all four custom major opcodes for non-standard extensions. BilISA therefore uses custom-2 for XL_SYS and reserves custom-3 for future Crucible control.

---

## 8. Digests / OutPred (V1)

Crucible artifacts remain comparable to SoftISA framing (`code_digest`, `out_digest`, `artifact_digest`) but **verification paths must be tagged** so SoftISA goldens and BilISA goldens never silently alias.

| Field | BilISA V1 policy |
|-------|------------------|
| `code_digest` | SHA-256(sealed **code** bytes only, not header) |
| `out_digest` | SHA-256(`out`) |
| `artifact_digest` | Same composition as SoftISA (`exit_tag ‖ cycles ‖ out ‖ code_digest ‖ out_digest`) |
| Path tag | Fixtures, CI greps, and [`PARITY.md`](PARITY.md) siblings keyed **`bilisa/`** vs **`softisa/`** |

**OutPred (V1 demos):** default **`ExactBytes`** — ratify compares disposed `out` to a constant byte sequence (same pattern as [`SOFTISA-GUIDE.md`](../SOFTISA-GUIDE.md) workloads). **Sha256Eq** / **LenLe** are reserved for XL_GFX / XL_SYS tensor outputs (ADR-0001); not required for RV32I-only smoke tests.

Until BilISA PARITY exists, production sealed jobs and verify gates remain on the SoftISA path.

---

## 9. SoftISA comparison (V1)

| Dimension | SoftISA (sealed default) | BilISA V1 (Crucible research) |
|-----------|--------------------------|----------------------------------|
| **Registers** | `ACC` (`u8`) | `x0`–`x31` (32-bit) |
| **PC** | `u32`, byte-oriented fetch | `u32`, 32-bit instruction fetch |
| **Addressing** | `u16` absolute in 11 opcodes | RISC-V load/store / branch / `AUIPC`+`JALR` |
| **Opcode count** | 11 + `Weaken` + host-trap range | Full RV32I listed set (§4) |
| **Image** | **BIL1**, max 64 KiB code | BIL1-compatible staging; BilISA magic TBD |
| **Caps** | `None < Compute < IoOutBounded` | Same poset at Crucible boundary |
| **Chamber boundary** | `chamber_ratify` + dispose gate | Identical trust order; Crucible naming preferred |
| **Verify default** | `softcpu/PARITY.md`, in-tree goldens | Experimental; no churn on SoftISA greps |

---

## 10. Future RV64 path

The sealed V1 base remains RV32I. Any RV64 evolution is a separate `bilisa64/` path with separate fixtures and digests, not an in-place widening of `bilisa/`. XL descriptors are frozen as **`u32` arena offsets**, so their memory representation remains stable across RV32 and any future RV64 host-register model.

---

## 11. Non-goals

- Full **RV64GC**, **V**, privileged multi-hart, or hypervisor profiles.
- In-tree FPGA / RTL mandatory for BilISA day one.
- Replacing SoftISA goldens or BIL1 demos without dual-path policy.
- Vulkan-class GPU stack, driver model, or Google TPU clone (**XL_SYS** is a dataflow sketch, not third-party IP).
- Disney / **TRON** trademarks; neon “grid” aesthetic only (see intent doc).

### Related documents

| Doc | Link |
|-----|------|
| ADR-0001 (BilISA + Crucible + XL_*) | [`../adr/0001-bilisa-rv-crucible.md`](../adr/0001-bilisa-rv-crucible.md) |
| Roadmap Phase 0–5 | [`../roadmap/2a-bilisa-crucible.md`](../roadmap/2a-bilisa-crucible.md) |
| SoftISA datasheet (default body) | [`../SOFTISA.md`](../SOFTISA.md) |
| XL_GFX sketch (Phase 2) | [`xl-gfx.md`](xl-gfx.md) |
| XL_SYS sketch (Phase 3) | [`xl-sys.md`](xl-sys.md) |

---

*V1 is documentation-only until Phase 4–5 interpreter stub and first sealed BilISA crucible fixture exist.*