# Threat Model, the Crucible Lifecycle, and Capability Ratchets

Chapter 0 states the thesis: do not trust a run because it halted. This chapter turns that into mechanism. It names who is trusted, walks the lifecycle one stage at a time as the code implements it, and ends with a ledger of which guarantees are enforced by types, which by calling convention, and which only by a test.

## Who is trusted

`bilkrnl` is a `no_std` UEFI application for `aarch64`, run under QEMU. The logic that matters for trust lives in one library crate, `bilkrnl-core`, which the kernel and the host tests both compile. The same Rust source therefore decides a digest at boot and in `cargo test`.

| Trusted | Not trusted |
|---|---|
| The UEFI boot environment and the `bilkrnl` image | Guest bytecode, including its data |
| `bilkrnl-core`: interpreters, lifecycle, ratification | Guest RAM after a run |
| The `RatifySpec` the operator wrote | A run that "looked fine" |
| Pinned digests checked into the repository | A second implementation, until it matches the first |
| The host CPU and hypervisor (accepted risk) | |

The last row is the important admission. The guest machine has no branch predictor, cache or speculative path, but it is interpreted by a program running on a speculative CPU. The repository lists host timing channels as an accepted risk and does not claim to close them ([`PURPOSE.md`](../PURPOSE.md), [`EVIDENCE.md`](../EVIDENCE.md)).

### Why a custom kernel

A micro-VM monitor such as Firecracker isolates a guest *kernel*. The object `bilkrnl` isolates is smaller: the semantics of a bytecode. That needs control over three things a general kernel does not offer: a flat guest address space of a declared size, a defined moment at which guest state is destroyed, and a single narrow surface through which anything leaves the guest.

## The unit of work

A job has four parts.

1. **Code and sealed data**, in one byte string. The guest has no separate input channel; its inputs are bytes inside the image, so they are covered by `code_digest`.
2. **Initial capabilities.**
3. **A resource budget**: `max_cycles`, `max_out_bytes`, `max_mem_pages` (a page is 4,096 bytes; the ceiling is 256 pages, 1 MiB).
4. **A ratification spec**, written by whoever wants to consume the result, not by the guest.

The guest produces an `EnclaveResult`: an exit reason, the output bytes, the cycle count, the memory high-water mark in pages, SHA-256 digests of the code and of the output, and the capability level at exit.

## The lifecycle

The order is `load → run → dispose → ratify → digest`.

![Blast chamber](../assets/examples/blast-chamber.svg)

*Figure: the lifecycle sequence.*

### Load

`EnclaveSlot` holds at most one enclave. Loading while one is `Loaded` or `Ran` fails with `LoadError::Busy`. Construction validates the image against its budget: a zero or over-ceiling page count, or code larger than the arena, is refused; an entry point outside the code is refused. Guest memory is allocated zeroed, the code is copied to address 0, and `code_digest` is taken from the code bytes before anything runs.

That last point matters because SoftISA code is writable. Several sealed workloads patch their own instructions while running. The digest identifies what was *loaded*, not what memory held later.

### Run

`run` executes until the guest halts, faults, or exhausts its cycle budget. There are exactly three exit reasons:

| Exit | Meaning |
|---|---|
| `Halt` | The guest executed its halt instruction |
| `BudgetExceeded` | The next instruction would exceed `max_cycles` |
| `Fault(kind)` | A typed architectural fault |

A second `run` returns `AlreadyRan`. A `run` after `dispose` returns `Disposed`.

### Dispose

`dispose` zeroizes guest state and moves the slot to `Disposed`. It is idempotent. Both slot types keep the live virtual machine after `run`, so what gets overwritten is the memory and output buffer the guest actually used.

**BilISA (`BilIsaEnclaveSlot`).** `dispose` calls `BilVm::zeroize`, which overwrites memory and the output buffer, clears the 32 registers, the program counter, capabilities, accounting and accelerator state, and then snapshots every one of those fields into a `BilResidue` that tests inspect.

**SoftISA (`EnclaveSlot`).** `dispose` calls `Vm::zeroize` on the live machine.

Two further paths would otherwise leave guest data in freed memory. A slot or machine dropped without `dispose` is zeroized as it drops. An output buffer that outgrows its allocation is wiped before the old one is released. The zeroing uses volatile writes so that the compiler does not remove it as a dead store.

> **History.** While this book was being written, the SoftISA slot was found to copy guest memory after `run` and to zero only the copy. The older zeroization test read that copy, so it passed. `tests/integration/test_dispose_live_mem.rs` now inspects every block at the moment it is freed, and fails on the old code.

### A test that could not fail

The SoftISA defect is worth a closer look, because the lifecycle had a zeroization test throughout, and the test passed.

TC-14 ran a job, disposed of it, asked the slot for the disposed memory through `disposed_mem`, and asserted that every byte was zero. The bytes it got back were zero. They were the bytes `dispose` had just overwritten: a copy made after the run. Nothing in the test could observe the buffer the interpreter had written to, because by then that buffer belonged to the allocator again. Any implementation that handed the probe a buffer of zeros would have passed, including one that did no zeroization at all.

The replacement test does not ask the slot anything. It installs its own global allocator, which inspects each block at the moment it is freed. Two conditions count as a leak: a block the size of guest memory that holds any non-zero byte, and a block of any size that holds a marker sequence. The guest *computes* the marker at run time, so it cannot be confused with a copy of the program.

```text
watch on
  run      -> guest writes its marker into the output buffer
  dispose  -> buffers overwritten, then released
watch off
every block freed in between is checked before it goes back to the heap
```

The same watch then found two further leaks that no probe would have reached: earlier allocations of an output buffer that had grown, and the buffers of a slot dropped without `dispose`.

Three points carry over to other zeroization claims:

- A probe should observe the original storage, or the moment of release. A snapshot taken by the code under test is that code's own report.
- A new test for a defect should be run against the old code and seen to fail.
- Run it in release mode as well. A compiler may delete a write to memory that is about to be freed.

The test's reach has limits. It sees heap blocks only, not registers or stack spills, and only the paths that the test programs drive.

Neither slot clears the `EnclaveResult` handed back to the caller. That is intended: it is the job's output.

### Ratify

`chamber_ratify(result, spec)` applies five checks in a fixed order. The first failure wins and is reported as a typed rejection.

| Order | Check | Rejection |
|---:|---|---|
| 1 | The exit reason is in `allowed_exits` (fault kinds must match exactly, payload included) | `ExitNotAllowed` |
| 2 | `cycles ≤ max_cycles` | `CyclesOverBudget` |
| 3 | `out.len() ≤ max_out_bytes` | `OutTooLarge` |
| 4 | `caps_at_exit ≤ required_caps_ceiling` | `CapCeilingViolated` |
| 5 | The output predicate holds | `OutPredicateFailed` |

The output predicate is one of `ExactBytes`, `Sha256Eq`, `LenLe(n)` or `Any`.

The spec's limits are independent of the image's budget. The budget stops the machine; the spec judges the result. A job can stay inside its budget and still be rejected.

`chamber_ratify` takes a result by reference. It cannot know whether the enclave that produced it was disposed, and its documentation says the caller must have done so. **Dispose-before-ratify is therefore a calling convention**, followed by the one-shot helpers `blast` and `bil_blast`, not a property the type system enforces. The model in [`specs/bil/enclave_chamber.bil`](../../specs/bil/enclave_chamber.bil) checks the intended order on an abstract state machine; it does not check the Rust.

### Digest

A ratified result carries `artifact_digest`, the SHA-256 of a byte string built from the result. SoftISA and first-generation BilISA use:

```text
exit_tag(1) ‖ cycles(8, LE) ‖ out_len(4, LE) ‖ out ‖ code_digest(32) ‖ out_digest(32)
```

The exit tag is `0` for halt, `1` for budget exceeded and `2` for any fault. **The fault kind is not bound** in this format: two runs that differ only in *why* they faulted, with equal cycles, output and code, share a digest. The `bilisa/2` format (Chapter 3) adds the fault kind, along with the ISA identifier and tariff.

Versioned framings bind the fault kind and its payload, and leave the sealed digests above as they are: `BKART1V2` for SoftISA (`artifact_digest_v2`) and `BKART3` for BilISA (`bilisa_artifact_digest_v3`). Rust and the C bodies are pinned to the same vectors; the hardware model computes only the sealed framings. The monitor prints the versioned digest on a second line after `RATIFIED`.

The digest is a fingerprint, not a signature. Nothing in the repository signs it with a device key, so it shows *which* computation a party claims to have run, not *who* ran it. A verifier who wants assurance re-runs the sealed image and compares.

## Capabilities

The capability set is a three-element chain:

```text
None (0)  <  Compute (1)  <  IoOutBounded (2)
```

`Compute` is needed to execute any instruction, halt included. `IoOutBounded` is needed to append to the output. A guest may move down the chain and never up. No capability names a host pointer, an EFI service or a system call, so there is nothing for a guest to acquire.

Two consequences follow.

- A guest that weakens to `None` faults on its next instruction. A well-behaved job drops to `Compute` and then halts.
- A spec whose ceiling is `Compute` accepts only guests that gave up output before halting. The sealed demo jobs use exactly this: emit, weaken, halt.

![Capability ratchet](../assets/examples/cap-ratchet.svg)

In SoftISA the range `0xE0..=0xEF` is reserved for opcodes shaped like host requests. Executing one faults with `HostEscapeAttempt` and has no effect outside the guest.

## Budgets

The interpreter charges a cycle **before** it looks at the instruction. An instruction that faults has still been paid for, and a run that exceeds its budget records the over-limit count. Output is charged before bytes are appended, so an overflowing emission appends nothing. Page accounting notes the highest page touched; an access beyond `max_mem_pages` faults with `MemOob`.

`cycles` is not a clock. Chapter 4 explains why that decision carries so much of the design.

## The test cases

The repository numbers its acceptance cases `TC-01` to `TC-16`. The ones that bear on this chapter:

| Case | Claim tested |
|---|---|
| TC-01, TC-02 | The booted kernel ratifies; the serial CLI yields the same digest |
| TC-03 to TC-05 | Cycle, output and memory budgets fail closed |
| TC-06 | Malformed images give a typed error |
| TC-08 | Host-shaped opcodes cannot escape |
| TC-09 | Capabilities only weaken |
| TC-10, TC-14 | Dispose is idempotent; the probe buffer is zero (see the status note above) |
| TC-11 | A second load is refused |
| TC-12 | A killed QEMU does not report a clean halt |
| TC-16 | An outside consumer can gate on the serial digest |

The full `./scripts/verify.sh`, including the QEMU boot, the optional soft-CPU device and the kill test, passed on 2026-12-25 while this chapter was written.

## What is enforced how

| Property | Mechanism | Strength |
|---|---|---|
| One enclave at a time | Slot state machine | Enforced per slot object; two slot objects are two enclaves |
| No run after dispose | Slot state machine | Enforced |
| Capabilities only weaken | `CapPoset::weaken` | Enforced for guest instructions |
| Budgets | Charge-before-execute | Enforced |
| Guest memory zeroed, BilISA | `zeroize` on the live machine | Enforced and probed |
| Guest memory zeroed, SoftISA | `zeroize` on the live machine | Enforced; freed blocks checked by test |
| Dispose before ratify | Order inside `blast` / `bil_blast` | Convention |
| Host side channels | None | Accepted risk |

A design that claims hostile-workload isolation needs to keep this table honest. It is more useful than any diagram of the lifecycle, because it says where to look for the next defect.
