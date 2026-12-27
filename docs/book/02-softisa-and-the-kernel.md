# SoftISA (`BIL1`) and the Shipped Kernel

SoftISA is the instruction set the product boots with. It is deliberately small: small enough that two independent interpreters and a hardware description can be compared byte for byte, and small enough that a reader can hold all of it in mind. [ADR-0003](../adr/0003-softisa-default-vs-bilisa.md) keeps it the default.

## Machine state

| State | Width | Initial |
|---|---|---|
| `ACC`, the accumulator | 8 bits | 0 |
| `PC` | 32 bits | the image's entry |
| Linear memory | `max_mem_pages × 4096` bytes, at most 1 MiB | code at 0, rest zero |
| Output buffer | at most `max_out_bytes` | empty |
| Capability | one of three | from the image |

One register, one memory, one output stream. There is no stack, no flags register and no call instruction. The model is in the family of early 8-bit processors, which is why the repository calls it "6502-style"; it is not 6502-compatible.

![SoftISA](../assets/examples/softisa.svg)

## The instruction set

Instructions are one to three bytes, fetched from the same memory the guest can write.

| Opcode | Mnemonic | Bytes | Effect |
|---|---|---:|---|
| `0x00` | `halt` | 1 | Exit `Halt` |
| `0x01` | `nop` | 1 | None |
| `0x02` | `ldi imm8` | 2 | `ACC ← imm8` |
| `0x03` | `ld addr16` | 3 | `ACC ← mem[addr]` |
| `0x04` | `st addr16` | 3 | `mem[addr] ← ACC` |
| `0x05` | `addi imm8` | 2 | `ACC ← ACC + imm8`, wrapping |
| `0x06` | `subi imm8` | 2 | `ACC ← ACC − imm8`, wrapping |
| `0x07` | `jmp addr16` | 3 | `PC ← addr` |
| `0x08` | `jz addr16` | 3 | If `ACC = 0`, `PC ← addr` |
| `0x09` | `out` | 1 | Append `ACC`; needs `IoOutBounded` |
| `0x0A` | `weaken cap` | 2 | Lower the capability |
| `0xE0`–`0xEF` | (reserved) | 1 | Fault `HostEscapeAttempt` |
| anything else | | 1 | Fault `IllegalOpcode` |

Eleven opcodes. Multi-byte operands are little-endian. Data addresses are 16 bits, so loads and stores reach the first 64 KiB of the arena even when more pages are granted.

A jump whose target is outside memory faults with `PcOob` when taken. An untaken `jz` does not check its target. `weaken` to a value that is not a capability faults with `IllegalOpcode`; an attempt to strengthen faults with `MissingCap`.

### One step

```text
charge 1 cycle        → BudgetExceeded if over max_cycles
caps ≥ Compute?       → else MissingCap
fetch opcode          → PcOob if outside memory
0xE0..=0xEF?          → HostEscapeAttempt
decode and execute
```

This order is the contract. The C implementation and the hardware must produce the same cycle count on a faulting run, so the position of the charge is as much part of the ISA as the meaning of `addi`.

## Programming without a second register

With one 8-bit register and no register-to-register compare, ordinary tasks take unusual shapes. The sealed workloads are a useful catalogue.

| Job | Task | Technique | Cycles |
|---|---|---|---:|
| `policy` | Accept one of three candidate bytes | Load, subtract each constant, `jz` | 15 |
| `rev4` | Emit four sealed bytes reversed | Four fixed loads | 10 |
| `rot4` | Emit them rotated left by one | Four fixed loads | 10 |
| `sum4` | Wrapping sum of four bytes | Add by counting loops in two scratch bytes | 150 |
| `cmp4` | Compare two 4-byte strings | **Self-modification**: store `A[i]` into the immediate of a `subi` | 24 |
| `lenN` | Emit a length-prefixed payload | Count the length byte down in place | 22 |
| `pack2` | `(hi << 4) \| lo` | No shift: add 16 `hi` times, then 1 `lo` times | 178 |

Each job has a negative twin that changes only sealed data and must produce different output. The twins matter: a predicate that accepts both would be testing nothing.

`cmp4` deserves attention. Because code and data share memory, a program can compute its own immediates. That is legal here and harmless to isolation, since the only thing a guest can damage is its own arena. It does mean that static analysis of a SoftISA image cannot assume the code bytes are what execute, and that `code_digest` identifies the loaded image only.

## The `BIL1` image

A sealed image is a 32-byte header followed by code.

| Offset | Size | Field |
|---:|---:|---|
| 0 | 4 | Magic `BIL1` |
| 4 | 4 | `entry` |
| 8 | 4 | `code_len` |
| 12 | 1 | Initial capability |
| 13 | 3 | Reserved |
| 16 | 8 | `max_cycles` |
| 24 | 4 | `max_out_bytes` |
| 28 | 2 | `max_mem_pages` |
| 30 | 2 | Padding |
| 32 | `code_len` | Code and sealed data |

Code is at most 64 KiB. The budget travels inside the image, and the consumer's `RatifySpec` is applied separately. Appendix W shows the 93 bytes of the sealed `policy` image and every one of the fifteen steps that follow.

## The boot sequence

The kernel is small enough to summarize completely.

1. Print `bilkrnl: ready` on the serial port.
2. Probe for the soft-CPU MMIO device and report `softcpu: probed` or `softcpu: absent`.
3. Run the seven sealed jobs in turn. For each, build the image, execute it on the device if present and otherwise on the in-kernel interpreter, apply the job's `RatifySpec`, and print `chamber:<job>: RATIFIED <64 hex digits>` or `REJECT`.
4. Run `policy` once more through the command-line path (`cli: RATIFIED`), which must produce the same digest.
5. With the optional `monitor` feature, offer an interactive prompt (`help`, `blast`, `jobs`, `log`, `quit`).
6. Shut down.

The serial lines are the product's output surface. `scripts/ratify-gate.sh` shows the intended consumer: a program outside the machine that reads the log, extracts the digest and compares it with the one it expects. It trusts nothing else about the boot.

## Policy and the attestation log

`PolicyStore` maps a job name to its `RatifySpec` and to a *policy digest*: SHA-256 over `BKPOL1`, the name, the cycle ceiling, the output ceiling and the capability ceiling. The output predicate and the allowed exits are not part of that digest, so two policies that differ only in expected bytes share it. A consumer who needs to know exactly what was accepted should pin the artifact digest, which binds the output.

`policy_digest_v2` (`BKPOL2`) adds the allowed exits and the output predicate with its payload. The attestation log still records `BKPOL1`; the monitor prints the `BKPOL2` value beside each ratified job.

`AttestationLog` is a fixed array of 32 records, each holding an image digest, policy digest, artifact digest and decision. When full it drops new records and keeps the earliest. It lives in memory and does not survive a reboot.

## Three bodies, one behaviour

The same SoftISA contract has three executable implementations.

| Body | Source | Where it runs |
|---|---|---|
| Rust | `bilkrnl-core/src/isa.rs` | Kernel and host tests; the reference |
| C | `softcpu/qemu/bil_isa.c` | A host test harness, and inside QEMU as `-device bil-softcpu` |
| SystemVerilog | `bil-softcpu-rtl` (separate repository) | Verilator simulation |

They agree on a set of pinned vectors in `softcpu/PARITY.md`: the seven jobs plus halt, budget, host-escape, output-overflow and out-of-bounds cases. Agreement is checked by digest, so it covers exit tag, cycle count, output bytes and code identity together.

There is also a Rust crate named `softcpu` that speaks the device's register protocol. It wraps the same `Vm`, so it tests the protocol and is *not* an independent implementation. The repository says so explicitly, and the distinction is worth keeping: two bodies that share code agree by construction.

## Why keep something this small

SoftISA cannot do useful numerical work, and nothing suggests it will. Its value is as a fixed point. It was the first contract to have pinned digests, a second body and a hardware body. When BilISA added registers, accelerators and new digest framing, SoftISA's goldens did not move, which gave every change a regression check that could not drift along with the code under test.
