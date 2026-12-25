# BilISA (`bilisa` and `bilisa/2`): RV32I-Compatible Crucible Execution

SoftISA shows that the lifecycle works. It cannot run a compiler's output or a matrix multiply. **BilISA** is the second instruction set: the RV32I base integer ISA, so that existing knowledge and tools apply, with Crucible's own operations placed in the encoding space RISC-V reserves for custom extensions. The repository describes it as RISC-V *compatible* research work. It claims no certification and no trademark.

## Two paths, one interpreter

"Path tag" is the repository's term for a named, separately pinned behaviour. BilISA has two sealed ones, both served by `BilVm`.

| Behaviour | `bilisa` (first generation) | `bilisa/2` |
|---|---|---|
| `EBREAK` | Halt | Halt |
| `ECALL` | Halt | Fault `EnvCall` |
| `custom-3` Crucible control | Illegal | Live |
| Illegal encoding reports | `IllegalOpcode(opcode)` | `IllegalInsn(word)` |
| Digest framing | Same as SoftISA | `BKART2` |

The first path is frozen as it was. When the design needed `ECALL` to fault and a way to produce output, those went into a new path rather than changing the meaning of an old digest. This pattern recurs throughout the project: **never change what a sealed identifier means; mint a new one.**

![BilISA CPU model](../assets/examples/bilisa-cpu-model.svg)

## Machine state

| State | Description |
|---|---|
| `x0`–`x31` | 32-bit registers; `x0` reads zero and ignores writes |
| `pc` | 32 bits; instruction fetch must be 4-byte aligned |
| Memory | Little-endian, `max_mem_pages × 4096` bytes; code loaded at 0 |
| `out` | Bounded byte stream |
| Capability, budget | As in Chapter 1 |
| Accelerator state | Tile configuration, staging and accumulators (Chapter 6) |

Misaligned loads and stores are permitted and behave as little-endian byte accesses. Only an out-of-range access faults. The page high-water mark is updated from both the first and the last byte of every access, so a word that straddles a page boundary counts both pages.

## The base instructions

The included set is RV32I:

| Class | Instructions |
|---|---|
| Upper immediate | `LUI`, `AUIPC` |
| Jumps | `JAL`, `JALR` |
| Branches | `BEQ`, `BNE`, `BLT`, `BGE`, `BLTU`, `BGEU` |
| Loads | `LB`, `LH`, `LW`, `LBU`, `LHU` |
| Stores | `SB`, `SH`, `SW` |
| Immediate arithmetic | `ADDI`, `SLTI`, `SLTIU`, `XORI`, `ORI`, `ANDI`, `SLLI`, `SRLI`, `SRAI` |
| Register arithmetic | `ADD`, `SUB`, `SLL`, `SLT`, `SLTU`, `XOR`, `SRL`, `SRA`, `OR`, `AND` |
| Other | `FENCE` (a no-op here), `ECALL`, `EBREAK` |

No M, A, F, D or C extension, no CSRs, no `fence.i`.

### Strict decode

Every encoding not defined above is illegal. This is stricter than RISC-V requires, and it is a security decision. A decoder that silently treats a reserved encoding as a no-op gives two implementations freedom to differ, and a difference between two bodies is exactly what the whole verification strategy is built to detect. So `FENCE` with a non-zero `fm` field, `PAUSE`, and any `SYSTEM` word other than the exact `ECALL` and `EBREAK` encodings are all illegal.

On a fault `pc` is left pointing at the faulting instruction.

## Where the extensions live

RISC-V reserves four major opcodes for non-standard use. BilISA assigns each one an owner.

| Quadrant | Opcode | Owner | Under `bilisa/2` |
|---|---|---|---|
| `custom-0` | `0x0B` | `XL_GFX` | `gfx.dot4`, `gfx.madd4`, `gfx.pack_rgba8` (Chapter 5) |
| `custom-1` | `0x2B` | **Intentionally empty** | Illegal |
| `custom-2` | `0x5B` | `XL_SYS` | Tile operations (Chapter 6) |
| `custom-3` | `0x7B` | Crucible control | `bil.weaken`, `bil.out`, `bil.out_buf` |

`custom-1` is left empty because a draft RISC-V matrix extension proposal (AME) also uses opcode `0x2B`. Keeping it unused costs nothing now and avoids a collision later.

![BilISA ISA map](../assets/examples/bilisa-isa-map.svg)

*Figure: the opcode map as first frozen (the `bilisa` path). Under `bilisa/2`, `custom-3` is live and all three `XL_GFX` operations decode.*

## Crucible control operations

These three instructions give a RISC-V guest what SoftISA's `out` and `weaken` give an accumulator machine. All use `funct3 = 000` and `rd = x0`.

| Mnemonic | `funct7` | Semantics |
|---|---|---|
| `bil.weaken cap` | `0000001` | Lower the capability; `cap` is in the `rs2` field and `rs1` must be `x0` |
| `bil.out rs1` | `0000010` | Append the low byte of `rs1`; `rs2` must be `x0` |
| `bil.out_buf rs1, rs2` | `0000011` | Append `rs2` bytes starting at address `rs1` |

`bil.weaken Compute` encodes as `0x0210007B`.

The ordering rules in `bil.out_buf` are worth stating precisely, because each is observable through the digest:

1. Capability is checked first (`MissingCap`).
2. A length of zero does nothing: no charge beyond the instruction, no bounds check.
3. Output budget is charged **before** the bounds check, so when a request is both too long and out of range the result is `OutOverflow`.
4. The append is all-or-nothing.

## The workloads again, in RISC-V

The seven SoftISA jobs exist as `bilisa2_*` ports with the same sealed payloads and the same expected bytes. Because they are different programs, their `cycles`, `code_digest` and artifact digest all differ, and only the output matches. Appendix C tabulates both. The policy gate takes 15 SoftISA steps and 9 RISC-V instructions; `pack2`, which needed 178 steps to emulate a shift, takes 8.

This program is the whole `bilisa2_policy` gate as executed (Appendix W has the full listing):

```text
addi   x1, x0, 256        ; address of the sealed data
lbu    x5, 0(x1)          ; candidate byte
addi   x6, x0, 42         ; first accepted constant
beq    x5, x6, +36        ; taken
addi   x2, x1, 1          ; address of "PASS\n"
addi   x3, x0, 5
bil.out_buf x2, x3
bil.weaken 1              ; drop to Compute
ebreak
```

## The `BI32` image

BilISA images use their own container so that a SoftISA image can never be mistaken for one.

| Offset | Size | Field |
|---:|---:|---|
| 0 | 4 | Magic `BI32` |
| 4 | 4 | `entry` |
| 8 | 4 | `code_len` |
| 12 | 1 | Path tag: 0 = `bilisa`, 1 = `bilisa/2` |
| 13 | 1 | Initial capability |
| 14 | 2 | Reserved, must be zero |
| 16 | 8 | `max_cycles` |
| 24 | 4 | `max_out_bytes` |
| 28 | 2 | `max_mem_pages` |
| 30 | 2 | Padding, must be zero |
| 32 | `code_len` | Code, at most 64 KiB |

Reserved bytes are checked, not ignored. Neither the `BIL1` magic nor the `BI32` magic decodes as a valid RV32I word, so feeding a sealed image to the raw loader faults instead of executing a header.

Many fixtures and all the sealed jobs are loaded as **raw** code blobs without a header. In that case `code_digest` covers the raw bytes, which include the sealed data.

## `BKART2`: binding the machine into the digest

```text
"BKART2\0" ‖ isa_id(4) ‖ isa_version(2) ‖ tariff_id(2) ‖ fault_kind(2)
           ‖ exit_tag(1) ‖ cycles(8) ‖ out_len(4) ‖ out
           ‖ code_digest(32) ‖ out_digest(32)
```

All integers are little-endian; the total is `94 + out_len` bytes. `isa_id` is 2, `isa_version` is 2.

| Code | Fault |
|---:|---|
| 0 | None (halt or budget) |
| 1 | `IllegalOpcode` |
| 2 | `PcOob` |
| 3 | `MemOob` |
| 4 | `HostEscapeAttempt` |
| 5 | `MissingCap` |
| 6 | `OutOverflow` |
| 7 | `EnvCall` |
| 8 | `IllegalInsn` |

The code is bound; its payload is not. Two different illegal words fault with the same code, and are distinguished only because the word is part of the hashed image.

What the header buys is non-aliasing. A SoftISA artifact, a `bilisa/2` artifact under the flat tariff and a `bilisa/2` artifact under the tensor tariff can never produce the same digest, even for identical output, because the framing or the identifiers differ.

The dump of the policy gate's `BKART2` bytes is in Appendix W: `42 4b 41 52 54 32 00`, then `02 00 00 00`, `02 00`, `01 00`, `00 00`, `00`, nine cycles, five output bytes, and two digests.

## The lifecycle, typed

`BilIsaEnclaveSlot` mirrors the SoftISA slot with two improvements: it zeroizes the live machine (Chapter 1), and it records a post-dispose residue that names every field. The manifest a second implementation must clear is:

1. the whole memory arena;
2. the output buffer;
3. all 32 registers;
4. `pc`;
5. capabilities (to `None`);
6. the accounting counters;
7. all accelerator state, including staged operands and accumulators.

Configuration that is part of the job's identity, such as budget, path, tariff and code digest, is deliberately retained.

## What BilISA does not yet do

It is not the product default. The boot demo runs SoftISA; BilISA jobs run from the monitor and in tests. ADR-0003, dated 2026-12-02 and still marked *Proposed*, lists what stood between BilISA and the default at that time. One item on its list, `XL_GFX` in the C implementation, has since been ported ([`PARITY.md`](../isa/PARITY.md)), so the ADR's table is out of date on that row. The others, a full differential against outside simulators for the custom operations, live soft-CPU execution of BilISA from the kernel, and an operator migration guide, should be re-assessed before the question is reopened.

Some statements in [`bilisa-rv32i.md`](../isa/bilisa-rv32i.md) have also been overtaken by the code: that only `gfx.pack_rgba8` is live on `custom-0` (three operations are), that the Rust interpreter does not yet canonicalize NaNs (it does, in `xl_gfx.rs`), and the closing line that V1 is documentation only. Where this book and that datasheet differ, the source files are the authority.
