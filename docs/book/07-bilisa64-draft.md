# `bilisa64/draft`: A 64-Bit Sibling

RV32 is enough for the sealed jobs, but most current toolchains and most interesting software assume 64 bits. The project's response is a **sibling**, not a widening: `bilisa64/draft` has its own path tag, its own digest framing and its own fixtures, and nothing about the sealed 32-bit paths changes because it exists.

## What "draft" commits to

Nothing. The source file says so in its first paragraph: encodings, fault mapping and framing may change without a version bump. The version field inside its digests is `0`, and a future sealed `bilisa64/` must use 1 or higher.

The point of building it now is to meet the semantic questions early, while answers are free to change. The decision to freeze anything is scheduled for a review the roadmap calls **M6**, around the third quarter of 2027, which will write a go or no-go decision record. Until then the roadmap explicitly allows software emulation under draft tags.

## What is implemented

| Group | Contents |
|---|---|
| RV64I | 64-bit registers and `pc`, the `*W` forms, `LWU`, `LD`, `SD`, 6-bit shift amounts |
| RV64M | Multiply, divide, remainder and `*W` forms; division by zero and signed overflow return the RISC-V values and do not trap |
| RV64A | `LR`/`SC`/`AMO*` in `.W` and `.D` |
| RV64C | Every compressed form except those for floating point |
| Crucible control | `bil.weaken`, `bil.out`, `bil.out_buf` |
| Accelerators | `XL_GFX` under every tariff; `XL_SYS` tile under tariff 2 and `0xD002` |

With RV64C, instruction alignment is 2 bytes rather than 4.

The interpreter is `BilVm64` in Rust, with an independent C port in `bil_bilisa64.c`. There is no RV64 RTL, and no RV64 QEMU device.

## Rules that only exist at 64 bits

Widening registers raises questions that RV32 never had to answer.

**Addresses are not truncated.** A register used as a pointer is read in full. A value of `2³²` or more faults `MemOob`, exactly as a load from that address would. Truncating would have been easier and would have let two different register values name the same memory, which is the kind of silent aliasing strict decode exists to prevent.

**32-bit results are sign-extended.** A `dot4` or `pack_rgba8` result written to a 64-bit register follows the RISC-V convention for word results.

**`bil.out_buf` lengths.** A length above `u32::MAX` cannot fit any output budget, so it is `OutOverflow` with nothing charged. A length of zero ignores the pointer entirely.

**Atomics on one hart.** There is only one thread, so atomics are ordinary read-modify-write operations. The one subtlety is `SC`: it succeeds if it targets the exact address of the last `LR`, at either width. This follows Spike. QEMU models `SC` as a compare-and-swap on the loaded value, so its answer can differ after an intervening store, and the differential skips those cases. Misaligned atomics fault.

## `BKART64D`

```text
"BKART64D" ‖ isa_id(4) ‖ isa_version(2) ‖ xlen(2) ‖ tariff_id(2) ‖ fault_kind(2)
           ‖ exit_tag(1) ‖ cycles(8) ‖ out_len(4) ‖ out
           ‖ code_digest(32) ‖ out_digest(32)
```

`isa_id` is 3, `isa_version` 0, `xlen` 64. The magic is eight bytes where `BKART2` uses seven, and the header before `out` is 33 bytes. The explicit `xlen` field means the register width is part of what is attested.

## Testing an ISA you are still inventing

The draft has more outside evidence than the sealed paths, because standard references implement standard RV64.

**Fixtures.** `tests/bilisa64/fixtures/` holds named cases, a corpus, a table digest for compressed-instruction expansion and the accelerator cases. The C body replays them. Compressed instructions were checked exhaustively: 49,152 sixteen-bit parcels, of which the table marks 10,601 reserved.

**Cross-width lockstep.** All 910 sealed `bilisa/2` accelerator fixtures and the 400 draft-tile cases run on the 32-bit and 64-bit machines side by side, one instruction at a time. After every step the exit, `pc`, cycle count and every memory byte must match, and each 64-bit register must equal the sign extension of its 32-bit counterpart.

**Reference differential.** `scripts/bilisa64-ref-diff.sh` runs the unmodified images on Spike and on `qemu-system-riscv64` behind a trap shim. For the accelerator words, which no simulator knows, a small freestanding RV64 program on the reference performs the operation using the reference's own floating-point unit and memory. The recorded results of 2026-12-04:

| Reference | Pass | Fail | Expected difference | Skipped |
|---|---:|---:|---:|---:|
| Spike 1.1.1-dev | 1457 | 0 | 3 | 462 |
| QEMU 11.1.2 | 1333 | 0 | 3 | 586 |

These numbers are quoted from [`PARITY.md`](../isa/PARITY.md); the differential was not re-run for this chapter. The skips are cases with no reference analogue, such as Crucible budget and capability exits.

The single documented deviation is that `FENCE` with a non-zero `fm` field, and `PAUSE`, are illegal in the draft but legal on the references. It is strict decode again, and it is listed rather than hidden.

The harness was also shown to catch bugs that lockstep cannot. A shared signed-right-shift error, a shared `remainder by zero` error and a shared unsigned-maximum atomic error each left the Rust and C bodies in perfect agreement and failed against Spike and QEMU. That result is the best single argument in the project for keeping an outside reference.

## Open questions before any freeze

- Which of the vector, matrix and packed-SIMD extensions settle upstream, and whether any should displace a custom one.
- Whether `custom-1` stays empty once the matrix proposals are final.
- A tariff that prices 64-bit and accelerator work more honestly than one unit.
- RV64 hardware. A size check with a third-party RV64 core (Chapter 10) suggests it fits the target FPGA, but no BilISA RV64 core has been written.
