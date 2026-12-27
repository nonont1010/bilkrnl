# Appendix A: Encoding and Register Reference

A lookup table. The source files named in each section are authoritative.

## A.1 SoftISA opcodes (`bilkrnl-core/src/isa.rs`)

| Byte | Operation | Operand | Effect |
|---:|---|---|---|
| `0x00` | Halt | — | Stop |
| `0x01` | Nop | — | — |
| `0x02` | LoadImm | `imm8` | `ACC ← imm8` |
| `0x03` | Load | `u16` | `ACC ← mem[u16]` |
| `0x04` | Store | `u16` | `mem[u16] ← ACC` |
| `0x05` | AddImm | `imm8` | `ACC ← ACC + imm8` |
| `0x06` | SubImm | `imm8` | `ACC ← ACC − imm8` |
| `0x07` | Jmp | `u16` | `PC ← u16` |
| `0x08` | Jz | `u16` | If `ACC = 0`, `PC ← u16` |
| `0x09` | Out | — | Append `ACC`; needs `IoOutBounded` |
| `0x0A` | Weaken | `imm8` | Lower capability |
| `0xE0`–`0xEF` | Reserved | — | Fault `HostEscapeAttempt` |

## A.2 `BIL1` image header (32 bytes, little-endian)

| Offset | Size | Field |
|---:|---:|---|
| 0 | 4 | `"BIL1"` |
| 4 | 4 | `entry` |
| 8 | 4 | `code_len` (at most 65,536) |
| 12 | 1 | Initial capability |
| 13 | 3 | Reserved (written as zero) |
| 16 | 8 | `max_cycles` |
| 24 | 4 | `max_out_bytes` |
| 28 | 2 | `max_mem_pages` (at least 1) |
| 30 | 2 | Padding |

The `BI32` header for BilISA is in Chapter 3.

## A.3 Capabilities

| Value | Name | Permits |
|---:|---|---|
| 0 | `None` | Nothing |
| 1 | `Compute` | Execution |
| 2 | `IoOutBounded` | Execution and bounded output |

## A.4 Artifact byte strings

Each artifact digest is SHA-256 over the string shown. Integers are little-endian. Exit tags: 0 halt, 1 budget exceeded, 2 fault.

| Path | Bytes | Length |
|---|---|---:|
| SoftISA and `bilisa` | `exit_tag(1) ‖ cycles(8) ‖ out_len(4) ‖ out ‖ code_digest(32) ‖ out_digest(32)` | 77 + `out_len` |
| `bilisa/2` | `"BKART2\0" ‖ isa_id(4) ‖ isa_version(2) ‖ tariff_id(2) ‖ fault_kind(2) ‖ exit_tag(1) ‖ cycles(8) ‖ out_len(4) ‖ out ‖ code_digest ‖ out_digest` | 94 + `out_len` |
| `bilisa64/draft` | `"BKART64D" ‖ isa_id(4) ‖ isa_version(2) ‖ xlen(2) ‖ tariff_id(2) ‖ fault_kind(2) ‖ exit_tag(1) ‖ cycles(8) ‖ out_len(4) ‖ out ‖ code_digest ‖ out_digest` | 97 + `out_len` |

The policy digest is `SHA-256("BKPOL1\0" ‖ name ‖ 0 ‖ max_cycles ‖ max_out ‖ caps)`. `BKPOL2` appends the allowed exits and the output predicate.

Versioned artifact framings, both over the same trailing fields (`exit_tag`, `cycles`, `out_len`, `out`, `code_digest`, `out_digest`):

```text
BKART1V2\0 ‖ isa_id u32 ‖ isa_version u16 ‖ fault_kind u16 ‖ fault_detail u32 ‖ …
BKART3\0   ‖ isa_id u32 ‖ isa_version u16 ‖ tariff_id u16 ‖ fault_kind u16 ‖ fault_detail u32 ‖ …
```

## A.5 RISC-V custom instructions

All BilISA custom operations use `funct3 = 000`.

| Opcode | `funct7` | Mnemonic | Availability |
|---|---|---|---|
| `0x0B` custom-0 | `0000001` | `gfx.dot4` | All tariffs |
| | `0000010` | `gfx.madd4` | All tariffs |
| | `0000101` | `gfx.pack_rgba8` | All tariffs |
| `0x2B` custom-1 | — | Unallocated | Illegal |
| `0x5B` custom-2 | `1000001` | `sys.cfg_tile` | Tariffs 1 (stub), 2, `0xD002` |
| | `1000010` | `sys.load_row_a` | 2, `0xD002` |
| | `1000011` | `sys.load_col_b` | 2, `0xD002` |
| | `1000100` | `sys.pulse_mac` | 1 (stub), 2, `0xD002` |
| | `1000101` | `sys.drain_acc` | 1 only |
| | `1000110` | `sys.store_slice_c` | 2, `0xD002` |
| | `1000111` | `sys.sync_tile` | `0xD002` |
| | `1001000` | `sys.zero_tile` | `0xD002` |
| | `1001001` | `sys.halt_tile` | `0xD002` |
| | `1001010` | `sys.atomic_add_c` | `0xD002` |
| | `1001011` | `sys.pulse_run` | `0xD002` |
| `0x7B` custom-3 | `0000001` | `bil.weaken` | `bilisa/2` and RV64 draft |
| | `0000010` | `bil.out` | `bilisa/2` and RV64 draft |
| | `0000011` | `bil.out_buf` | `bilisa/2` and RV64 draft |

On the RV64 draft, `custom-2` under tariff 1 is illegal.

## A.6 Device registers

The SoftISA MMIO map is in Chapter 9 and, in full, in [`softcpu/DEVICE.md`](../../softcpu/DEVICE.md). The device's presence word at offset 0 is `0x314C4942`.

| `STATUS` | Phase |
|---:|---|
| 0 | Idle or zeroed |
| 1 | Loading |
| 2 | Loaded |
| 3 | Running |
| 4 | Halted or done |
| 5 | Faulted |
| 6 | Disposed |
