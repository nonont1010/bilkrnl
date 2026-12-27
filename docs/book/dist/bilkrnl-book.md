# Chapter 0. Background and Purpose

**Document Role:** Book Charter & Chapter 0 Foundation  
**Target Scope:** 100–150 page engineering monograph covering `bilkrnl`, Crucible, SoftISA, BilISA, `XL_GFX` / `XL_SYS`, `bilisa64/draft`, formal verification (`bil` & Lean 4), hardware/RTL bridges, and scaling plans  
**Baseline Repository State:** `bilkrnl` `main` @ `8d54051`; checks and timing figures dated 2026-12-25  
**Primary Operational Reference:** [`docs/PURPOSE.md`](../PURPOSE.md) · [`docs/ARCHITECTURE.md`](../ARCHITECTURE.md) · [`docs/EVIDENCE.md`](../EVIDENCE.md)

---

## 1. Why This Book Exists

The `bilkrnl` repository has grown rapidly from a bootable UEFI `aarch64` research kernel executing an 11-opcode SoftISA bytecode interpreter into a multi-layered hardware/software verification architecture spanning:

1. A `no_std` UEFI TCB (`kernel/` + `bilkrnl-core/`) implementing single-flight **Crucible** (alias: blast chamber) isolation, forward-only capability ratchets, and cryptographic attestation digests;
2. Two distinct ISA tracks—the shipped 6502-style **SoftISA** (`BIL1`) and the staged RISC-V–compatible **BilISA** family (`bilisa`, `bilisa/2` with `BKART2`, and unsealed `bilisa64/draft` with `BKART64D`);
3. Two custom post-commit compute extensions—**`XL_GFX`** (`custom-0`, pinned binary32 SIMD) and **`XL_SYS`** (`custom-2`, deterministic integer systolic arrays);
4. Independent reference implementations across Rust (`bilkrnl-core`), C (`softcpu/qemu/`), QEMU custom devices (`-device bil-softcpu`, `-device bil-bilisa`), Spike/QEMU differentials, and an out-of-tree SystemVerilog RTL sibling (`bil-softcpu-rtl`);
5. Host-side formal specifications in Bounded Invariant Logic (`specs/bil/*.bil`), mechanized theorems in Lean 4 (`specs/lean/*.lean` and `bil-softcpu-rtl` Burch–Dill / tiling proofs), and analytic silicon scaling models (`docs/research/`, `tools/crucible-sim/`, `tools/groebner-fan/`).

Because those pieces evolved across 70+ Markdown documents, ADRs, roadmap milestones, research critiques, and two repositories, no single narrative currently ties together **why** each design constraint exists, **how** the layers lock together without trusting one another, **what** has actually been measured versus projected, and **where** the architecture intentionally stops.

This book is that unified technical monograph. Its purpose is not marketing or advocacy; it is to serve as a self-contained, falsifiable architectural record for systems engineers, ISA/RTL designers, and formal-methods practitioners working on or evaluating `bilkrnl` and Crucible.

---

## 2. The Core Problem: Execution Without Inherited Trust

Modern computing stacks ask an isolation boundary to solve two incompatible problems at once:

- **Execute untrusted, potentially hostile workloads** (agent-generated code, experimental numerical kernels, untrusted parsers, third-party inference tiles), while
- **Preventing residual state, microarchitectural covert channels, or ambiguous execution semantics** from corrupting the host, leaking across tenants, or falsifying results.

### 2.1 Why Micro-VMs and Confidential VMs Do Not Solve This Problem

| Approach | What It Isolates | What Remains Trusted (or Unpinned) | Gap Addressed by `bilkrnl` / Crucible |
| :--- | :--- | :--- | :--- |
| **OS Sandboxes / Containers** | Syscalls, namespaces, virtual memory | Host kernel, speculative host CPU, shared caches/BTB/TLB | Large kernel attack surface; microarchitectural leaks across tenants |
| **Micro-VMs (e.g., Firecracker)** | Guest kernel + virtualized devices | Hypervisor, host scheduler, speculative general-purpose CPU microarchitecture | Isolates a *guest kernel*, not deterministic bytecode semantics; speculative state persists across teardown |
| **Hardware TEEs (TDX, SEV-SNP, H100 CC)** | Encrypted guest RAM / VM state | Vendor microcode, firmware, driver stack, undocumented speculation / ciphertext channels | Huge TCB; does not offer bit-exact, cross-implementation reproducible execution |
| **Crucible (`bilkrnl`)** | Bounded linear-arena guest execution | Minimal UEFI/host TCB, pinned ISA contract, the dispose step (software, or a `ZERO_VERIFIED` scrub in the device) | Enforces **load → run → dispose → ratify → digest**; eliminates guest speculation; binds exact outputs and tariff time |

Crucible starts from an adversarial premise: **never trust a run just because it halted cleanly.** Instead:

1. **Restrict the machine model inside the chamber** so guest execution has no branch target buffer, no speculative loads, no out-of-order window, no caches, and no MMU/TLB.
2. **Destroy all mutable guest state first (`dispose` / `ZERO_VERIFIED`)**, clearing guest RAM, registers, accumulators, output FIFOs, and pipeline forwarding latches before any result is accepted.
3. **Ratify only after disposal** (`chamber_ratify`) against explicit typed predicates (allowed exit reasons, cycle ceiling, output length ceiling, capability ceiling, and `ExactBytes` / `Sha256Eq` / `LenLe` output predicates).
4. **Emit a path-tagged cryptographic seal** (`artifact_digest` / `BKART2` / `BKART64D`) binding the exact code hash, output bytes, exit status, and deterministic architectural tariff.

---

## 3. Architectural Thesis and Non-Negotiable Invariants

Across every milestone—from 8-bit SoftISA to 64-bit `bilisa64/draft` and reticle-scale SRAM pool studies—five architectural invariants remain non-negotiable:

### 3.1 Dispose-Before-Ratify (`load → run → dispose → ratify → digest`)
A chamber is single-flight (`EnclaveSlot` for SoftISA; `BilIsaEnclaveSlot` for BilISA). Calling `run` after `dispose` fails with `Disposed`; calling `load` while active fails with `Busy`. In the hardware model (`bil-softcpu-rtl`, simulation only), `RESET_ZEROIZE` ends by asserting `ZERO_VERIFIED`, which a host is expected to see before ratifying. Residual state leaks (TC-14 for SoftISA; `BilResidue` 7-row manifest for BilISA) are treated as correctness failures, not best-effort cleanup. Both slot types clear the live interpreter's memory and output buffer, and a slot dropped without `dispose` is cleared too.

### 3.2 Architectural Time Is a Tariff, Not Wall-Clock Time (ADR-0002)
`artifact_digest` hashes the `cycles` counter. If `cycles` reflected physical FPGA clock edges, cache misses, pipeline stalls, or systolic array dimensions, every microarchitectural optimization would break golden attestation digests. Under **ADR-0002**, `cycles` is a pure function of the retired instruction stream and architecturally visible descriptor shapes, charged in a normative order (`charge tariff → check Compute cap → fetch PcOob → decode → execute`). Consequently:
- A baseline multi-cycle core, a 3-stage forwarding pipeline (measured 1.236 clocks per instruction on the test corpus), a `2×2` FPGA systolic array, and a `128×128` ASIC systolic array must all produce **bit-identical** `cycles`, `out`, and `BKART2` digests for the same sealed image.

### 3.3 Forward-Only Capability Ratchet (`CapPoset`)
Guest chambers execute with capabilities ordered on a linear poset: `None (0) < Compute (1) < IoOutBounded (2)`. Every instruction requires at least `Compute`; output emission (`Out`, `bil.out`, `bil.out_buf`, `sys.drain_acc`) requires `IoOutBounded`. A chamber may drop capabilities via `Weaken` / `bil.weaken`, and any attempt to strengthen fails closed (`RatchetViolation` / `MissingCap`). Host pointers, EFI calls, and syscalls are absent from guest capability space; host-escape opcodes (`0xE0..=0xEF` in SoftISA) or `ECALL` (`EnvCall` in `bilisa/2`) always trap without host side effects.

### 3.4 Post-Commit Deterministic Compute (`XL_SYS` & `XL_GFX`)
High performance and zero speculation do not conflict if bulk arithmetic lives **post-commit**:
- **Pre-commit admission:** All capability gates, 16-byte XLEN-neutral `u32` descriptor reads, arena bounds checks (`MemOob`), and cycle tariffs resolve before execution mutates output state.
- **`XL_SYS` (`custom-2`, `0x5B`):** Exploits associativity and commutativity of wrapping `int8 × int8 → i32` multiply-accumulate so physical array scaling (`2×2` to `128×128`) and banked BRAM storage yield bit-identical results.
- **`XL_GFX` (`custom-0`, `0x0B`):** Pins IEEE-754 binary32 semantics (round-to-nearest-even, **no** optional FMA contraction, canonical quiet NaN `0x7fc00000`, fixed left-fold reduction trees, and snapshot-before-store aliasing safety) so SIMD lane width never alters attested outputs.

### 3.5 Strict Layer & TCB Separation
Host-side formal tooling (`bsommers/bil`, Z3, Lean 4, `bil1asm`, Spike/QEMU differential harnesses) and out-of-tree hardware tooling (Verilator, Yosys, `nextpnr-ecp5`, LiteX) must **never** be linked into the UEFI kernel TCB or required by stock `./scripts/verify.sh`.

---

## 4. Historical Evolution and System Map

The book traces how five distinct layers of `bilkrnl` fit together and why each exists:

| Layer | Canonical Artifacts | Role & Current Status |
| :--- | :--- | :--- |
| **1. Shipped Kernel & SoftISA (1A/1C/2C)** | `bilkrnl-core/src/`: `isa.rs`, `enclave.rs`, `chamber.rs`, `cap.rs`, `kernel/`, `softcpu/qemu/bil_isa.c`, `-device bil-softcpu` | **Product default (ADR-0003).** Boots UEFI `aarch64` on QEMU, ratifies 7 sealed workloads (`policy`, `rev4`, `rot4`, `sum4`, `cmp4`, `lenN`, `pack2`), and runs dual-path parity between Rust `Vm` and C `bil_isa.c` over MMIO. |
| **2. BilISA (`bilisa`, `bilisa/2`)** | `bilkrnl-core/src/bilisa/`, `softcpu/qemu/bil_bilisa.c`, `-device bil-bilisa`, `tests/bilisa/` | **Staged RV32I-compatible Crucible ISA.** Adds `BI32` headers, `custom-3` Crucible control (`bil.weaken`, `bil.out`, `bil.out_buf`), `ECALL → EnvCall`, strict decode (`IllegalInsn(word)`), and `BKART2` framing (`isa_id`, `tariff_id`). `custom-1` (`0x2B`) stays illegal/unallocated due to draft RISC-V AME collision. |
| **3. Large-Math Extensions (`XL_GFX`, `XL_SYS`)** | `bilisa/`: `xl_gfx.rs`, `xl_sys/`, `tensor.rs`; `docs/isa/`: `xl-gfx.md`, `xl-sys.md` | **Frozen 16-byte descriptors; active in Rust + C.** `tariff_id = 2` (`XlPulse`) pins int8 tile v2 (`Sha256Eq` tensor goldens); `0xD002` draft profile adds `sync_tile`, `zero_tile`, `halt_tile`, `atomic_add_c`, and `pulse_run`. |
| **4. Draft 64-Bit Sibling (`bilisa64/draft`)** | `bilkrnl-core/src/bilisa/bilisa64.rs`, `softcpu/qemu/bil_bilisa64.c`, `tests/bilisa64/` | **Unsealed RV64IMAC + custom-3 + XL exploration (`BKART64D`).** Explicitly tagged draft (`isa_version = 0`); sealed `bilisa64/` product freeze is gated by M6 (~2027-Q3) after RISC-V P/IME/AME/RVM30 settle. |
| **5. Formal Specs, RTL & Silicon Scaling** | `specs/bil/*.bil`, `specs/lean/*.lean`, sibling `bil-softcpu-rtl`, `docs/research/`, `tools/crucible-sim/` | **Proof & hardware horizon.** Covers `bil` model checking + Z3, Lean 4 proofs (`CapLattice`, `BusIrqRefinement`, `XlGfxPinnedFp`, and RTL Burch–Dill/tiling), Verilator/LiteX sims, ECP5-85F P&R size checks, and `K`-bank rotating SRAM pool designs. |

---

## 5. Honest Boundaries: What Crucible Solves and Where It Breaks

A credible systems monograph must state its **non-goals and failure modes** as clearly as its strengths (see [`docs/EVIDENCE.md`](../EVIDENCE.md) and [`docs/research/2026-12-08-crucible-ml-scaling-and-security-critique.md`](../research/2026-12-08-crucible-ml-scaling-and-security-critique.md)):

1. **Not a general-purpose OS or cloud VM replacement:** `bilOS` userspace is out of scope; pointer-chasing, dynamic multi-GB workloads, and interactive Vulkan/SIMT shaders are poor fits for a non-speculative, base-and-bound chamber.
2. **Speculative GP host CPU gap:** Crucible secures guest computation inside the chamber, *not* an untrusted speculative x86/ARM host running tokenizers, auth checks, or unencrypted I/O glue. Closing that gap requires moving sensitive control paths into micro-chambers or end-to-end encrypted payloads.
3. **Dirty-page scrub timing side channel:** Skipping clean pages in variable time leaks secret-dependent memory footprint (`dirty_pages`). Hardware scrubbers must run in a **constant-window padded scrub** (or remain masked behind a fixed-duration peer slot).
4. **Public `BKART2.cycles` leakage:** Deterministic tariff counters reveal instruction counts if guest control flow branches on secret data and `cycles` is exposed to an untrusted observer.
5. **Stateful ML training and long-context KV caches:** Naive per-step dispose collapses when workloads hold terabytes of persistent Adam optimizer state or multi-GB KV caches. Pure on-die Crucible targets bounded inference, LoRA/prefill tiles, dense linear algebra, and untrusted-input sandboxing; stateful training would require epoch-scoped chambers and encrypted off-chip HBM (widening the TCB).
6. **Current hardware proof boundary:** All RTL, Wishbone/LiteX bridge, and ECP5 synthesis/routing results are **simulation and unconstrained-pin place-and-route estimates only**; no physical FPGA board or ASIC silicon has run `bilkrnl` yet.

---

## 6. Target Audience and Reading Paths

- **Systems & Security Architects:** Focus on Parts I and V (threat model, dispose-before-ratify, capability ratchet, adversarial critique, micro-chambers).
- **ISA & Compiler Engineers:** Focus on Parts II and III (SoftISA vs. BilISA, `BI32`/`BKART2`/`BKART64D`, `XL_GFX` pinned binary32, `XL_SYS` pulse model, `bil1asm` lowering).
- **RTL, FPGA, and Hardware Architects:** Focus on Parts IV and V (non-speculative forwarding pipeline, streaming zero-`blk_q` SHA-256, Wishbone/LiteX QEMU bridge, ULX3S-85F timing/area bottlenecks, `K`-bank rotating SRAM pools).
- **Formal Methods Practitioners:** Focus on Part IV (how `bil`, Z3, Lean 4 Burch–Dill refinement, and multi-body lockstep mutation testing reinforce different layers).

---

## 7. Book Outline

| Part | Chapters |
| :--- | :--- |
| **I. Foundations** | 0. Background and purpose · 1. Threat model and lifecycle |
| **II. Instruction sets** | 2. SoftISA and the kernel · 3. BilISA · 4. Architectural time and parity |
| **III. Extensions** | 5. `XL_GFX` · 6. `XL_SYS` · 7. `bilisa64/draft` |
| **IV. Verification and hardware** | 8. Formal methods · 9. QEMU devices and the bridge · 10. RTL and FPGA |
| **V. Scaling and critique** | 11. Design space · 12. Critique and roadmap |
| **Appendices** | A. Encoding and register reference · B. Verification ledger · C. Job ledger · D. Running and extending · E. Job listings · F. The trusted core in code · G. Glossary · W. Worked example |

One example, the policy gate and then a small tensor tile, is followed from source to digest in Appendix W and referred to throughout. Appendices C, E, F and W are generated from the code (`tools/book-gen`), not typed by hand.

The book separates three kinds of statement: **checked** (a test, proof or tool run, with its limits), **read** (taken from source code without an independent test) and **projected** (a model or plan). Where this book and a source file differ, the source file is right.


# Chapter 1. Threat Model, the Crucible Lifecycle, and Capability Ratchets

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


# Chapter 2. SoftISA (`BIL1`) and the Shipped Kernel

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


# Chapter 3. BilISA (`bilisa` and `bilisa/2`): RV32I-Compatible Crucible Execution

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

`BilIsaEnclaveSlot` mirrors the SoftISA slot and adds one thing: it records a post-dispose residue that names every field. The manifest a second implementation must clear is:

1. the whole memory arena;
2. the output buffer;
3. all 32 registers;
4. `pc`;
5. capabilities (to `None`);
6. the accounting counters;
7. all accelerator state, including staged operands and accumulators.

Configuration that is part of the job's identity, such as budget, path, tariff and code digest, is deliberately retained.

## What BilISA does not yet do

It is not the product default. The boot demo runs SoftISA; BilISA jobs run from the monitor and in tests. ADR-0003, dated 2026-12-02 and still marked *Proposed*, lists what stood between BilISA and the default at that time. One item on its list, `XL_GFX` in the C implementation, has since been ported ([`PARITY.md`](../isa/PARITY.md)), and the ADR now carries a note saying so. The others, a full differential against outside simulators for the custom operations, live soft-CPU execution of BilISA from the kernel, and an operator migration guide, should be re-assessed before the question is reopened.

Where this book and the [`bilisa-rv32i.md`](../isa/bilisa-rv32i.md) datasheet differ, the source files are the authority.


# Chapter 4. Architectural Time and Multi-Body Parity

Two ideas make the rest of the project possible. The first is that the cycle count is a *price*, not a measurement. The second is that a specification is only as good as the number of independent implementations that are forced to agree with it.

## The problem with real cycles

The artifact digest includes `cycles`. Suppose `cycles` counted hardware clock edges. Then adding a pipeline stage, moving to a wider accelerator, stalling on a memory port or compiling for a different FPGA would change every digest. A golden value would identify one build of one chip.

[ADR-0002](../adr/0002-architectural-time-tariff.md) removes the dependency:

> `cycles` is an architectural tariff counter, not a clock. It depends only on the retired instruction stream and architecturally visible operands (descriptor shapes, explicit lengths).

Four rules follow.

1. The charge order is fixed: **charge → capability check → fetch → decode → execute**.
2. The first tariff is one unit per instruction, including instructions that then fault.
3. A non-flat price needs a new tariff identifier, so old goldens never move.
4. Physical speedups are free to happen and must not change `cycles`, output or digests.

The consequence is that a multi-cycle state machine, a forwarding pipeline, a 2×2 systolic array on a small FPGA and a large array on an imagined ASIC must all report the same number for the same image.

## What the tariff is not

The tariff is not a performance model. Under the flat price, a divide costs what an add costs. It is not an energy model. And it is not a secrecy mechanism: a guest whose branches depend on secret data leaks that dependence through `cycles` to anyone who can read the digest's inputs. Chapter 12 returns to this.

## Tariffs in use

| `tariff_id` | Name | Price | Status |
|---:|---|---|---|
| 1 | `Flat1` | 1 per instruction, accelerator operations included | Sealed; default |
| 2 | `XlPulse` | 1 per instruction plus a closed-form surcharge on tile operations | Sealed, `bilisa/2` only |
| `0xD002` | `XlDraft` | Tariff 2 plus five draft operations | Unsealed |

Identifiers beginning `0xD` are reserved for drafts: they are never pinned by a golden and may change without notice.

Under tariff 2, with a tile of `M` rows, `N` columns and depth `K`:

| Operation | Surcharge beyond the base unit |
|---|---:|
| `sys.cfg_tile` | 0 |
| `sys.load_row_a`, `sys.load_col_b` | ⌈K/4⌉ |
| `sys.pulse_mac` | ⌈M·N/16⌉ |
| `sys.store_slice_c` | ⌈M·N/4⌉ |

The constant 16 in the pulse price is a property of the tariff, not of any array. A 2×2 array takes many more physical steps and charges the same.

One complete epoch of tile operations therefore costs

```text
T(M,N,K) = 1 + (M+N)·(1 + ⌈K/4⌉) + K·(1 + ⌈M·N/16⌉) + (1 + ⌈M·N/4⌉)
```

For the small tensor job, `M=2, N=3, K=4`: `1 + 5·2 + 4·2 + 3 = 22`. The pinned run costs 52, because the guest's own loop and pointer instructions add `12 + 2·(M+N+K) = 30`. Appendix W shows each charge.

The surcharge is levied after the operation's state preconditions pass and before any memory is touched. A precondition failure pays only the base unit. If the surcharge overruns the budget, the run ends `BudgetExceeded`, the over-limit total is kept, `pc` does not advance and nothing else happens.

## Parity: why several bodies

A test suite written against one implementation cannot tell a bug from a definition. Two implementations written separately, compared on the same inputs, can. The project runs this at several levels, each with a different blind spot.

| Comparison | What it can catch | What it cannot |
|---|---|---|
| Rust vs C | A slip in either implementation | A shared misreading of the spec |
| Rust/C vs Spike or QEMU | A shared misreading of RISC-V | Anything Crucible-specific |
| Software vs RTL simulation | Divergence in the hardware description | Timing closure, silicon |
| Negative controls | A comparison that cannot fail | — |

### Rust and C

`bil_bilisa.c` implements `bilisa/2` from the specification, sharing only SHA-256 and constants with the SoftISA C file. The Rust side is the oracle: it writes fixture files, and a C harness with no Rust at run time must reproduce them. For scalar `bilisa/2` the set is the seven workload pairs, six exit-path fixtures and a 256-case deterministic random corpus. For each case the C body must match the artifact digest, exit, cycle count and an **end-state digest**: SHA-256 over all registers, `pc` and a hash of memory, taken before dispose. That end-state digest is much stronger than the artifact digest, because it sees wrong values the guest never emitted.

The accelerator profiles add their own corpora (320 graphics cases, 552 tile cases and 400 draft-profile cases, according to [`PARITY.md`](../isa/PARITY.md)).

### Testing the tests

A lockstep harness that always passes is indistinguishable from one that works. The repository records **mutation checks**: a deliberate single-line bug is introduced, and the harness must fail. For the scalar C body, 23 mutations covering signed versus unsigned compares, load sign extension, the `JALR` low bit, shift masks, `AUIPC`, charge-before-bounds ordering, fault-code binding, capability checks and dispose were each caught.

A mutation applied to **both** bodies, followed by regenerating the fixtures, is the sharper test. Lockstep then stays green by construction, and only an outside reference can object.

### Outside references

No off-the-shelf simulator knows `custom-3`. Three techniques get an outside opinion anyway.

- **NOP shim.** Successful control operations do not change registers or memory, so they can be replaced by no-ops and the rest of the image run on Spike or `qemu-system-riscv32`. Registers and `pc` are compared at `EBREAK`. All seven passing workloads agree on both.
- **Host interceptor.** A separately written small RV32I engine that does execute `custom-3`, compared with the C body on registers, output, cycles, capabilities and `BKART2` digest across 20 cases. It is not Spike and does not claim to be.
- **Trap shim with real execution** (RV64, Chapter 7). The reference runs the unmodified image and traps on custom words.

These differentials are opt-in scripts. They are **not** part of `verify.sh`, and they print `SKIP` and exit successfully when their tools are missing. A green run of the stock gate says nothing about them.

### RTL

The hardware repository replays vectors generated from `bilkrnl` through a Verilator simulation of the device's register interface. On 2026-12-25, all eight BilISA simulation targets passed on a build of the current output-buffer change (Chapter 10). An optional target also compares the RTL with the C body after every retired instruction.

## Gates

`./scripts/verify.sh` is the repository's definition of green. It builds the kernel, runs unit, security, integration and host system tests, builds and runs the C bodies, boots the kernel under QEMU, checks the serial digests, kills QEMU mid-boot to confirm that a killed run is not reported as success, and regenerates documentation graphics. It also runs the formal specifications and Lean proofs **if their tools are found**, and prints `SKIP` otherwise.

There is no continuous-integration service on either repository, so "green" always means that someone ran the script on some machine. A record of a run should name the date and what was skipped.

![Verification tiers](../assets/examples/verify-tiers.svg)

## The limit of agreement

Parity establishes that implementations agree. It does not establish that they are correct, and agreement between bodies written by the same author from the same reading of the same document is weaker evidence than the case counts suggest. The outside references narrow that gap for the RISC-V subset. For the Crucible-specific operations, the accelerators and the digest framing there is no outside reference, and the specification text is the only court of appeal. That is a good reason for the specification to be exact about orderings such as charge-before-bounds, and an equally good reason to treat a stale sentence in it as a defect.


# Chapter 5. `XL_GFX`: Pinned Binary32 Vector and Pixel Math

`XL_GFX` is a small set of vector operations on `custom-0`. Its interest lies less in what it computes than in what it has to pin down for a floating-point result to be attestable at all.

## Why floating point is a problem here

A digest over output bytes is only useful if every conforming implementation produces the same bytes. Floating-point arithmetic is exactly specified *operation by operation* by IEEE-754, but a program is free to choose which operations to perform. A compiler may fuse a multiply and an add into one rounding step. A vectorizing unit may add four lanes pairwise where a scalar loop adds them in order. Hardware may propagate a NaN payload that other hardware replaces. Each choice is reasonable, and each changes bits.

The extension therefore fixes every one of them.

| Freedom | Rule |
|---|---|
| Format | IEEE-754 binary32 |
| Rounding | Round to nearest, ties to even |
| Fused multiply-add | **Forbidden**: `madd4` computes `round(round(a·b) + c)` |
| Reduction order | Left to right, lane 0 first, starting from `+0.0` |
| NaN results | Written as the canonical quiet NaN `0x7fc00000` |
| Overlapping buffers | All inputs read and results computed before any store |

A second implementation must disable floating-point contraction when compiling (`-ffp-contract=off` or its equivalent). This is the kind of requirement that is invisible in source code and fatal if missed.

The Lean file [`XlGfxPinnedFp.lean`](../../specs/lean/XlGfxPinnedFp.lean) states and proves properties of this discipline on a model, including that the result does not depend on how many lanes execute in parallel as long as the reduction order is kept. It is a proof about the model, not about the Rust or C code.

## The descriptor

Operands live in guest memory and are named by a 16-byte descriptor of four little-endian 32-bit words.

| Offset | Field | Meaning |
|---:|---|---|
| 0 | `base` | Arena offset of element 0 |
| 4 | `len_elems` | Element count |
| 8 | `stride_bytes` | Distance between elements; 0 means dense |
| 12 | `width_bytes` | Size of each element |

Every pointer is a `u32` **offset into the guest arena**, never a host address. That one choice keeps the layout identical on 32-bit and 64-bit guests, and means a descriptor cannot name anything outside the chamber.

For the graphics operations, `len_elems` must be at least 4 and `width_bytes` must be 4. The four words of a descriptor are read in order as ordinary loads, so they are bounds-checked and counted in the page high-water mark like any other access.

This same layout serves the tensor extension (Chapter 6).

## The three live operations

All use `funct3 = 000`.

| Mnemonic | `funct7` | Operands | Result |
|---|---|---|---|
| `gfx.dot4` | `0000001` | `rs1`, `rs2`: descriptors A and B | `x[rd]` = bits of `Σ A[i]·B[i]` |
| `gfx.madd4` | `0000010` | `rs1`, `rs2`: A and B; `x[rd]`: address of descriptor D | `D[i] ← A[i]·B[i] + D[i]` |
| `gfx.pack_rgba8` | `0000101` | `rs1`: descriptor A | `x[rd]` = four bytes packed |

`pack_rgba8` clamps each lane to `[0, 1]`, computes `value × 255 + 0.5`, truncates, and places lane 0 in the low byte.

`madd4` uses `rd` as a *source*: the register holds the destination descriptor's address. It reads all three descriptors, then all A, B and old D lanes, computes four results, and only then stores them. A destination that overlaps a source therefore behaves as if the sources had been copied first.

The mnemonic table in [`xl-gfx.md`](../isa/xl-gfx.md) names twelve operations. The other nine are reserved names with no register binding, and decode as illegal. They should not be read as features.

## Faults and cost

Any bad descriptor or lane address, including arithmetic overflow while computing it, is `MemOob`. A bad `funct3` or `funct7` is an illegal instruction.

Each operation costs one unit under every tariff. That under-prices real work: `madd4` performs sixteen memory reads. The repository's position is that a non-flat graphics price would be a new tariff identifier, and none has been introduced.

## Running example

The `bilisa_dotpack` job takes one dot product, stores the result four times and packs those four lanes to a pixel: with `A = (1, 0, 0, 0)` and `B = (0.5, 0, 0, 0)`, `x6` holds the bits of `0.5` and `x5` becomes `0x80808080`, in fifteen instructions.

It also shows a gap in what the digest sees. The result never reaches `out`; the job's `ExactBytes` predicate is the empty string. A wrong dot product would leave the artifact digest unchanged, because nothing about registers is bound into it. The Rust tests check the registers, and the C lockstep compares the end-state digest, so the behaviour *is* tested. But a consumer holding only the artifact digest learns nothing about the arithmetic. To attest a numeric result, a job has to emit it. The job `bilisa2_dotpack` closes it for new use: the same computation under `bilisa/2`, followed by a short tail that emits `x6` and `x5` with `bil.out_buf`, so that a wrong number is a rejected job. It takes 21 cycles. The original `bilisa_dotpack` and its goldens are unchanged.

## Second body

The C implementation of all three operations is in `bil_bilisa.c`, with an independent 64-bit port in `bil_bilisa64.c`. The RTL does **not** implement `custom-0`: the hardware reports it as an illegal instruction, and the QEMU device documentation lists this as a known difference between the two.

## What would come next

A future profile could define an explicitly **fused** operation, mandatory rather than optional, which would recover throughput on hardware with fused multiply-add units without giving up bit-exactness. The security critique in [`research/`](../research/2026-12-08-crucible-ml-scaling-and-security-critique.md) suggests exactly this. The principle is the same as before: a new behaviour gets a new name.


# Chapter 6. `XL_SYS`: Systolic Tile Compute and Pulse Tariffs

`XL_SYS` is the answer to an apparent contradiction. A machine with no caches and no speculation is slow at scalar code, yet the workloads worth isolating are often dense linear algebra. The resolution is to leave the scalar core simple and put the bulk arithmetic in an engine that the instruction stream drives step by step, **after** every check has already passed.

## Why integer arithmetic scales freely

The tile operation is `int8 × int8` accumulated into `int32` with wrapping addition. Wrapping integer addition is associative and commutative. So the sum of a set of products does not depend on the order in which they are added, and an implementation may use one multiplier or sixteen thousand, in any arrangement, with the same result.

Contrast this with Chapter 5, where one reduction order had to be written into the contract. Here the arithmetic itself grants the freedom.

The bound is also comfortable. Each product has magnitude at most `128·128`, so with `K ≤ 64` the accumulator's magnitude is at most `2²⁰`, far inside 32 bits. Overflow cannot occur within one tile.

## Three profiles under one opcode

`custom-2` behaves differently depending on the tariff the machine was built with.

| Profile | Selected by | Operations |
|---|---|---|
| Scalar stub | Tariff 1 | `cfg_tile`, `pulse_mac`, `drain_acc` |
| int8 tile | Tariff 2 | `cfg_tile`, `load_row_a`, `load_col_b`, `pulse_mac`, `store_slice_c` |
| Draft | Tariff `0xD002` | Tile profile plus five operations |

The **scalar stub** was the first placeholder: `pulse_mac` adds one 32-bit word to one accumulator. It remains because the first-generation goldens were pinned against it, and a sealed behaviour does not change.

A machine keeps one tariff for its whole life, and the tariff is written into the digest. The same opcode meaning two things is safe only because the two artifacts can never collide.

## The tile engine

### Configuration

`sys.cfg_tile` reads 16 bytes at the address in `rs1`:

| Offset | Field | Constraint |
|---:|---|---|
| 0 | `M` (`u16`) | 1 to 16 |
| 2 | `N` (`u16`) | 1 to 16 |
| 4 | `K` (`u16`) | 1 to 64 |
| 6 | `accum_w_bits` (`u16`) | 32 |
| 8 | `operand_kind` (`u32`) | 1: int8 × int8 → int32 |
| 12 | reserved | 0 |

A valid configuration starts a fresh epoch: staging cleared, accumulators zeroed, counters reset.

### Ingest, pulse, store

```text
cfg_tile
load_row_a   × M     each reads one row of A (K signed bytes)
load_col_b   × N     each reads one column of B (K signed bytes)
pulse_mac    × K     pulse k: for all (m,n):  acc[m][n] += A[m][k] · B[n][k]
store_slice_c        writes M·N int32 words to guest memory
```

After `K` pulses the accumulator holds `C = A·B`.

The operands are named by the descriptor of Chapter 5, with `width_bytes` of 1 for ingest and 4 for the store, and `len_elems` exactly `K` or `M·N`. Strides let a column of a row-major matrix be read directly.

The preconditions are a small state machine. Too many rows or columns is a fault. Pulsing before both sides are fully staged is a fault. Pulsing more than `K` times is a fault. Storing before the `K`th pulse is a fault. Each reports an illegal instruction, so a mis-sequenced program fails identically everywhere.

Ingest is all-or-nothing: a row is staged only if all its elements were read. The store is **not**: it writes elements in order, so a fault partway leaves earlier words written. The specification states this, and it is harmless because a faulted run's memory is destroyed and never emitted.

### Getting results out

The tile operations never touch `out`. To attest a result, the guest stores the tile to its own memory and emits it with `bil.out_buf`, which charges the output budget and checks the capability like any other emission. There is one door out of the chamber, and the accelerator has no door of its own.

The tensor jobs ratify with `Sha256Eq` over the emitted `4·M·N` bytes, and the expected digest comes from a plain host matrix multiplication that shares no code with the interpreter. An expected value derived by running the implementation under test would prove only that it agrees with itself.

## The two sealed jobs

| Job | M × N × K | `cycles` | Output |
|---|---|---:|---|
| `bilisa2_xl_tile_small` | 2 × 3 × 4 | 52 | 24 bytes |
| `bilisa2_xl_tile_large` | 8 × 8 × 16 | 254 | 256 bytes |

The small job's operands were chosen to be checked by hand and to include the extremes −128 and 127:

```text
A = [ -128  127    5   -3 ]      B = [  127 -128    1 ]
    [    0   -1  100 -100 ]          [   -1  127    2 ]
                                     [    7    0 -128 ]
                                     [    3   -3    9 ]

C = [ -16357  32522   -541 ]
    [    401    173 -13702 ]
```

The first entry: `(-128)(127) + (127)(-1) + (5)(7) + (-3)(3) = -16357`.

Each job has a failing twin that alters one sealed operand byte.

## Draft operations (`0xD002`)

The draft profile explores what a larger engine needs. It is unsealed.

| Mnemonic | Effect | Surcharge |
|---|---|---:|
| `sys.sync_tile` | Count a barrier (a single tile has nothing to wait for) | 0 |
| `sys.zero_tile` | Clear accumulators and pulse count, keep staged operands | 0 |
| `sys.halt_tile` | Refuse further tile operations until reconfigured | 0 |
| `sys.atomic_add_c` | `C[i] ← C[i] + acc[i]` in guest memory | 2·⌈M·N/4⌉ |
| `sys.pulse_run` | Perform all remaining pulses | `r·(1+⌈M·N/16⌉) − 1` |

`atomic_add_c` is the interesting one. A tile is limited to `K ≤ 64`, but a longer inner dimension can be split into several epochs that accumulate into the same `C`. A unit test does `K = 96` as two epochs of 48 and compares with an independent host product.

`pulse_run` charges exactly what `r` separate pulses would, but differs in one observable way: if the budget is insufficient, it performs no pulse at all, where separate instructions would have completed some.

## In hardware

The RTL implements the tile profile with a configurable array, `XL_PE_R × XL_PE_C` processing elements, and can hold the tile in banked block RAM (`XL_BRAM`). The array size changes clock-by-clock behaviour and resource use, and changes neither `cycles` nor any output byte. Lean files in the hardware repository prove, on a model, that splitting the computation across array positions yields the same sums (`XlArrayTiling.lean`) and that the banked memory version refines it (`XlBramTile.lean`). Chapter 10 gives the measured area and timing for a 2×2 and a 4×4 array.

## What the engine is not

It is not a neural-network accelerator in any complete sense. There is no activation function, no pooling, no quantization step, no convolution and no data movement engine. The 16 × 16 × 64 limit means a real layer is many epochs, each driven by ordinary guest instructions whose cost is in the tariff too. The research notes that discuss 128 × 128 arrays describe a chip that has been sketched, not one that exists in any form in either repository.


# Chapter 7. `bilisa64/draft`: A 64-Bit Sibling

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


# Chapter 8. Host-Side Formal Methods: `bil`, Lean 4, and `bil1asm`

Testing shows that particular inputs behave. The formal material in the repository tries to say something about *all* inputs. It does so on **models**, written separately from the code, and the gap between a model and the code is the single most important thing to understand about it.

None of these tools is linked into the kernel or required to build it.

## Bounded Invariant Logic

[`bil`](https://github.com/bsommers/bil) is a separate language for guarded-command programs and state machines, with a model checker and an SMT back end. The repository has six specifications.

| File | Models | Main properties |
|---|---|---|
| `enclave_chamber.bil` | The lifecycle | Ratify only after dispose; disposed implies memory zero and capability none |
| `chamber_ratify.bil` | The five-check ratification | Exact rejection order; a digest only when ratified |
| `softisa_step.bil` | The SoftISA step | Charge-first cycle accounting; capabilities only weaken; the host is never touched |
| `host_bus_zeroize.bil` | The device's bus protocol | No load while busy; no result read early; ratify only after zeroize completes |
| `cap_lattice.bil` | A richer capability set | No escalation of any component; dispose clears all |
| `dual_chamber_pingpong.bil` | Two chambers sharing compute | Mutual exclusion; no residue; constant-length scrub |

A specification contains **state-machine invariants**, explored exhaustively by the model checker over small finite bounds, and **function contracts**, discharged by the SMT solver.

### What the gate runs, and what it does not

`verify.sh` runs `bil check`, `bil model-check` and `bil verify` on all six files (`chamber_ratify` needs `--allow-bounded`), and all of them pass. The whole step is skipped when `bil` is not installed.

`verify` was added to the gate late. Run by hand with `bil` 0.7.1, it had refuted *guard totality* for `can_weaken` (in two files) and `rank`. The counterexample assigned the value 3 to an enumeration whose three constructors are numbered 0 to 2: the verifier does not restrict an enum parameter to its variants. Those functions now state the range with `requires`. The specifications were total all along; the limitation in the tool remains.

### Reading a model's claims

`softisa_step.bil` represents the accumulator as 0 or 1 and pages as a small count. It can establish that the accounting *protocol* is right: the charge happens first, output needs a capability, a host-shaped opcode changes nothing. It cannot establish anything about 8-bit arithmetic.

`dual_chamber_pingpong.bil` is similar. Its constant-length scrub invariant shows that in the model the window never shortens with fewer dirty pages. The accompanying function `padded_scrub_clocks_8bank` is *defined* as `max_pages × 64`, so "the duration is independent of the dirty count" follows from the definition. It is a useful statement of a design requirement. It is not evidence that any hardware meets it. Likewise the contract `rotating_pool_active_banks` proves that `k − 1` is at least three quarters of `k` when `k ≥ 4`: arithmetic, not a property of a memory system.

## Lean 4

[`specs/lean/`](../../specs/lean/) holds three files that build with `lake` and contain no `sorry` and no added axioms.

**`CapLattice.lean`** generalizes the capability chain to a vector (compute, output, tensor, graphics, atomic add, tile volume, pulse count), proves the lattice laws, shows the three-level chain embeds in it order-preservingly, and proves that no sequence of weakening steps, of any length, increases any component. It also proves that the 16-byte descriptor window and the tile's element-address arithmetic cannot wrap.

**`BusIrqRefinement.lean`** proves that an asynchronous device with polling and interrupts refines the simple synchronous contract: every step either changes nothing visible or matches one atomic step. It holds for any cycle budget and any zeroize length, which lifts the bounded model in `host_bus_zeroize.bil` to unbounded sizes, and it proves that zeroization terminates in exactly `k + 1` steps.

**`XlGfxPinnedFp.lean`** treats the floating-point operations abstractly and proves that scalar, 2-lane, 4-lane and arbitrary chunked implementations give the same results when the reduction order is fixed, including with overlapping buffers in `madd4`. It also constructs a counterexample showing that an unpinned reduction order can diverge.

The hardware repository has its own Lean development: the pipelined core's refinement, a compression-state optimization in SHA-256, output-buffer banking, and the array and memory tiling of the tensor engine (Chapter 10).

The abstraction boundary is again the thing to watch. The floating-point file takes the operations as parameters and proves facts about their arrangement. It does not show that a given compiler emitted separate multiply and add instructions.

## `bil1asm`: programs from a specification

`tools/bil1asm` assembles SoftISA from a small text form and can also *lower* a restricted `bil` program to a sealed image. When given a `.bil` file it first runs `bil verify`, then takes the compiler's stack bytecode and translates it.

It has a firm boundary: it never emits the host-shaped opcodes, and its output gets **no extra trust**. A lowered image goes through the same load, run, dispose and ratify path as a hand-written one. The proof about the source does not travel with the bytes, and the design does not pretend it does.

The relationship the project aims for is stated in [`PURPOSE.md`](../PURPOSE.md): `bil` proves the policy; `bilkrnl` enforces it at boot. Enforcement does not depend on the proof being right.

## `bilvis`

`tools/bilvis` is a local web debugger that steps the real `bilkrnl-core` interpreters, showing the accumulator or registers, then disposes and ratifies in the required order. It is a teaching and debugging tool, not part of the trusted path. Its default listen address is `0.0.0.0`; pass `--host 127.0.0.1` on a shared network.

## Layers of evidence

| Layer | Strength | Gap |
|---|---|---|
| Unit and golden tests | The real code, chosen inputs | Only those inputs |
| Lockstep and references | The real code, thousands of inputs | Shared assumptions |
| Model checking | All interleavings of a small model | Model is not the code; bounds are small |
| SMT contracts | All values of a pure function | Function is not the code |
| Lean | Unbounded, machine-checked | Abstract objects |

No layer connects a Lean theorem or a `bil` invariant to the Rust source mechanically. The `bil` tool can emit Verus, a verifier for Rust, but the repository does not use that path for the kernel. Closing that gap, even for one function such as `chamber_ratify`, would be the most valuable next step in this chapter's subject.


# Chapter 9. QEMU Soft-CPU Devices and the Hardware Bridge

A hardware implementation is only useful if software can drive it, and software is only trustworthy against hardware if both obey one register map. The project builds that map first as a device in QEMU, then makes the RTL simulation answer to the same map, and finally connects the two.

## The SoftISA device

`-device bil-softcpu` is a 64 KiB memory-mapped window whose behaviour is the C SoftISA interpreter. The kernel probes it by reading a magic word, `0x314C4942` (`"BIL1"`), and falls back to the in-kernel interpreter if it is absent. It is opt-in: the device requires a patched QEMU built by `scripts/build-qemu-bil-softcpu.sh`.

A job's life over the bus:

```text
CMD = BEGIN_LOAD ; IMG_LEN = n
IMG_FIFO ← the n bytes of the BIL1 image
CMD = COMMIT_LOAD           (LOAD_ERR reports a rejected image)
CMD = RUN  (or STEP repeatedly)
read EXIT_KIND, FAULT_DETAIL, CYCLES, CAPS_AT_EXIT,
     OUT_LEN, OUT_DATA, CODE_DIGEST, OUT_DIGEST
CMD = RESET_ZEROIZE ; read ZERO_VERIFIED
```

The guest kernel computes the artifact digest from the result window itself. The device supplies facts; it does not certify them.

| Offset | Register | Access |
|---|---|---|
| `0x0000` | `MAGIC` | RO |
| `0x0004` | `VERSION` | RO |
| `0x0008` | `HW_CAPS` | RO |
| `0x000C` | `STATUS` | RO |
| `0x0010` | `CMD` | WO |
| `0x0014` | `LOAD_ERR` | RO |
| `0x0018` | `IMG_LEN` | RW |
| `0x001C` | `IMG_FIFO` | WO |
| `0x0020`–`0x003C` | Exit, fault, cycles, high water, caps, output window | |
| `0x0040`–`0x007F` | Code and output digests | RO |
| `0x0080` | `ZERO_VERIFIED` | RO |

The authoritative map, with widths and status codes, is [`softcpu/DEVICE.md`](../../softcpu/DEVICE.md).

One rule in this design generalizes. If the device is present but a load or run fails, the kernel must not quietly replay the job on the in-kernel interpreter and report success. A silent fallback would hide exactly the failure a verifier wants to know about. The threat sketch in [`PURPOSE.md`](../PURPOSE.md) lists "silent replay onto `Vm` after a failed device load" among the things not to be trusted.

## The BilISA device

`-device bil-bilisa` exposes the C `bilisa/2` body through the same register layout as the RTL's host bridge. It was added after the SoftISA device and verified against the RTL simulation.

- 32-bit aligned accesses only.
- No interrupt line; poll `STATUS`.
- Commands complete synchronously, so `RUN` blocks the virtual CPU until the budget ends the run.
- Build parameters `max-pages` and `out-depth` mirror the RTL.

The kernel does not yet drive it. Its consumers today are host tests.

Known differences from the RTL are listed rather than papered over: the device executes `XL_GFX` where the hardware reports an illegal instruction, and a rejected `BEGIN` scrubs immediately in the model but at the next accepted command in hardware.

## A defect this work found

While building the BilISA device's differential test, a residue bug appeared in the RTL: a run configured with fewer pages than its predecessor left the previous run's pages readable through the debug memory port. It was fixed in the hardware repository (pull request 17). This is the clearest example in the project of what a second body is for. The lifecycle specification said dispose clears memory, the RTL passed its vectors, and only a test that compared read-back across two runs of different sizes exposed it.

## Forwarding the bus over TCP

Both devices accept `backend=host:port`. With it, the local model goes idle and each guest access is sent to a server, which may be the Verilator simulation of the RTL.

```text
guest ─MMIO─▶ QEMU device ─TCP─▶ mmio server (Verilator) ─Wishbone─▶ RTL
```

The protocol is strict request and response, 8 bytes each way, little-endian.

| | Byte 0 | Byte 1 | Bytes 2–3 | Bytes 4–7 |
|---|---|---|---|---|
| Request | 1 read, 2 write, 3 reset, 4 bye | 0 | byte offset | data |
| Response | 0 OK, 1 bus error, 2 bad request | core idle | 0 | data |

The wire carries 32-bit words only, so the client library reproduces the device model's sub-word behaviour: `OUT_DATA` is a byte stream that pops as many bytes as the access is wide, and the only narrow write accepted is a byte into `IMG_FIFO`.

The server listens on the loopback address and has no authentication. It is a simulation harness and should not be exposed.

## Toward a real board

LiteX is an open framework for building system-on-chip designs on FPGAs. Its `litex_server` gives host software access to a board's bus over UART or Ethernet. A shim translates the TCP protocol above into LiteX's client calls, so QEMU can drive a board without knowing that it has changed.

The shim has been exercised against LiteX's real server with a Verilator-backed stand-in for the board. **No physical board, bitstream or serial link has been involved.** The QEMU documentation expects first contact to need a fix or two, which is a fair expectation: a UART round trip per word behaves very differently from a function call.

A separate experiment put a small RISC-V core (VexRiscv) inside a LiteX simulation and had firmware on it drive the SoftISA and BilISA devices through a complete load, run, digest and zeroize cycle, checking results against the pinned values. That is the shape of a self-contained board: a host CPU and a chamber on one chip.

## The proof chain, and where it stops

`scripts/bilisa-board-bridge.sh` runs the chain end to end:

1. A C link test drives the 14 SoftISA vectors into the Verilator server. A corrupted vector must fail.
2. Two QEMU instances run the same raw register script, one with the C model and one forwarding to the RTL. Their read transcripts must be identical and must equal the goldens. An injected fault must fail.
3. The same checks run through the LiteX stack, with failure cases: a hung board, a wrong base address, no server.

A further stage does the corresponding comparison for BilISA. The script is opt-in and skips loudly if the hardware repository, Verilator or the patched QEMU is missing.

What it establishes is that three descriptions of one register interface agree in simulation. What it cannot establish is anything about silicon: timing, reset behaviour, memory initialization at power-on, or a flaky cable.


# Chapter 10. Microarchitecture, RTL and FPGA

The hardware lives in a separate repository, [`bil-softcpu-rtl`](https://github.com/nonont1010/bil-softcpu-rtl). Keeping it outside the kernel means the trusted software never depends on a hardware description, and the hardware is judged by one criterion: does it reproduce the software's bytes?

Everything in this chapter is simulation or a tool's estimate. **No bitstream has been loaded into a physical FPGA.**

## What is in the RTL

The design is SystemVerilog, about 4,300 lines under `rtl/`.

| Block | Files | Role |
|---|---|---|
| SoftISA device | `bil_softisa_core`, `bil_softcpu_*` | The first chamber, with its MMIO registers and bus wrappers |
| BilISA core | `bil_bilisa_core`, `bil_bilisa_acct` | RV32I execution and tariff accounting |
| BilISA memory and top | `bil_bilisa_mem`, `bil_bilisa_top` | Banked guest memory, artifact construction, zeroize |
| Tensor engine | `bil_bilisa_xl_array`, `bil_bilisa_xl_bram` | The systolic array and banked tile storage |
| Hashing | `bil_sha256` | The digest unit |
| Bus | `*_wb`, `*_req_bridge`, `bil_wb_slave` | Wishbone and registered-request adapters |

![BilISA microarchitecture](../assets/examples/bilisa-microarchitecture.svg)

*Figure: the target model drawn from ADR-0002 and the research notes. It is not a schematic of the shipped RTL: the dirty-bit and bank-parallel clear it shows are design intentions.*

The hardware computes the artifact digest itself, with its own SHA-256 unit, as it runs the zeroize and result sequence.

## The pipelined core

The first core ran a simple multi-cycle state machine, taking two or three clocks per instruction. With `PIPE_SCALAR=1` it becomes a three-stage in-order pipeline: fetch, execute and commit, write-back.

The interesting constraints are the ones a performance engineer would normally violate.

- **No speculation.** No branch predictor, no branch target buffer, no speculative load or store. Fetch runs one word ahead in the read-only code memory; a taken branch discards it and pays one bubble.
- **Precise faults.** A fault or `EBREAK` squashes the following instruction before it has any effect.
- **Same charge order** as the software: budget, capability, code bounds, decode and data bounds.
- **Stalls are free of charge.** A load-use bubble costs a clock and no tariff unit.
- **Self-modifying code.** A store that overlaps the prefetched words forces a refetch.
- **Zeroize covers the latches.** Operands left in a pipeline register are a residue channel between runs, so reset-and-zeroize clears them with the registers and memory.

On the differential test corpus (291 cases; 4,759 scalar instructions retired) the hardware repository records 3.178 clocks per instruction without the pipeline and 1.236 with it, with no architectural mismatch.

![Pipelined core layout](../assets/examples/cpu-layout-pipelined-core.svg)

`bil_bilisa_core` can also be compared with the C body after **every** retired instruction through a simulator callback, which localizes a divergence to a single instruction instead of a final digest.

## Machine-checked properties

The Lean development in the hardware repository, `formal/lean/RtlOptProofs`, proves properties of models of the optimizations:

| Subject | Result |
|---|---|
| Pipeline | A Burch–Dill refinement: flushing the pipeline after a clock equals running zero or one architectural steps first; extended to traces; zeroize clears all latches |
| Output buffer | Byte-banked read equals the flat array at 256, 2048 and 4096 bytes |
| SHA-256 | Writing message bytes straight into the schedule window gives the same schedule as buffering the block |
| Tensor array | Blocked evaluation over `R × C` processing elements equals the reference; the tariff does not depend on the geometry; 32-bit accumulators cannot overflow |
| Banked tile memory | Bank addressing is injective; the banked sweep commutes with the flat model |

These are proofs about Lean models. The tie back to SystemVerilog is simulation.

## Fitting the small part

The SoftISA device targets a Lattice iCE40 HX8K. With two pages of guest memory and a 2 KiB output buffer it used 97% of the logic cells at 41.7 MHz in the first recorded run. Removing a redundant block buffer in the SHA-256 unit brought the LUT count from 5,874 to 5,525. BilISA does not fit this part at all: it needs roughly 27,000 logic cells against 7,680 available.

## The ULX3S-85F

The larger target is a Lattice ECP5 with about 84,000 LUT4, on the ULX3S-85F board. The configuration measured here is `bil_bilisa_fpga_top` with the full architectural tile (16 × 16 × 64) in block RAM, the pipelined core, one 4 KiB page of guest memory and a 256-byte output buffer. All timing figures come from `nextpnr-ecp5`, `--85k`, CABGA381, speed grade 6, a 25 MHz target and seed 1. The design has no pin constraints, so these are estimates for the core, not for a board design.

The repository's stated goal for ECP5 is 12 MHz. 25 MHz is the more ambitious target used for these runs, matching the board's oscillator.

| Source | 2 × 2 array | 4 × 4 array |
|---|---:|---:|
| `d127a8b` baseline | 15.47 MHz | 13.70 MHz |
| + registered offsets and wipe compares (`51b95f6`) | 15.12 MHz | 14.96 MHz |
| + balanced output-buffer read tree | **22.18 MHz** | **22.28 MHz** |

Resource use of the last row:

| Resource | 2 × 2 | 4 × 4 | Device |
|---|---:|---:|---:|
| `TRELLIS_COMB` (placed) | 15,896 | 17,432 | 83,640 |
| `TRELLIS_FF` | 6,278 | 6,542 | 83,640 |
| `DP16KD` block RAM | 21 | 21 | 208 |
| `MULT18X18D` | 9 | 21 | 156 |

Two further placement seeds of the 4 × 4 build with the tree gave 23.01 and 21.76 MHz. The other figures are single-seed, so differences of a few per cent between rows or between the two array sizes are within placement noise.

Three things are worth drawing from this.

**Area is not the constraint.** The design uses about a fifth of the device. A separate size check of a third-party RV64 core (CVA6, `rv64im`, caches not counted) took about 20,000 LUT4, so the sum is under half the part. That sum was never integrated or placed together.

**Timing is the constraint, and it is mostly wiring.** At seed 1 the slowest path is 45.1 ns in the 2 × 2 build (15.25 ns logic, 29.85 ns routing) and 44.9 ns in the 4 × 4 build (16.15 ns logic, 28.74 ns routing). Both start at a guest-memory block RAM read, whose clock-to-output alone is 5.83 ns. The 2 × 2 path runs through core logic back to a memory write port; the 4 × 4 path ends at the exit-status register.

**Removing one long path reveals the next.** Each of the three rows addressed the previous critical path: artifact address adders and the zeroize compare, then a 256-entry linear multiplexer reading the output buffer. The last change alone moved the 2 × 2 figure from 15.12 to 22.18 MHz and the 4 × 4 figure from 14.96 to 22.28 MHz. Reaching 25 MHz would need the path out of guest-memory block RAM cut, probably by registering the block RAM output. That adds a clock of latency, which the tariff will not see. It has not been tried.

### Reading place-and-route results

Routing on this design is slow to converge and varies with the seed. In the CVA6 size check, one of three seeds was abandoned after about 442,000 router iterations without a result. A single seed gives a single sample, so these figures deserve about two digits of trust, not four.

## Simulation status

On 2026-12-25 all eight BilISA targets passed with the tree-read change, under Verilator 5.055:

| Target | Checks |
|---|---:|
| `bilisa-parity` | 4156 / 4156 |
| `bilisa-parity-scalar` | 4156 / 4156 |
| `bilisa-parity-bram` | 4156 / 4156 |
| `bilisa-parity-pipe-bram` | 4156 / 4156 |
| `bilisa-xl-sweep` | 446 / 446 |
| `bilisa-xl-sweep-bram` | 446 / 446 |
| `bilisa-bridge-parity` | 5079 / 5079 |
| `bilisa-wb-parity` | 5080 / 5080 |

## Between here and silicon

A board brings problems that none of the above touches: pin constraints and I/O standards, a clock and reset that behave at power-on, a real serial link, block RAM contents after configuration, and the difference between a timing estimate and a part on a desk. Side channels through power and electromagnetic emission are outside the design's claims altogether.


# Chapter 11. Scaling: Two Chambers, Bank Pools and a Real Model

Everything before this chapter exists in code. **Nothing in this chapter does.** It reports design exploration from the notes in [`docs/research/`](../research/), a small formal model, and a benchmark in which one half is measured and the other half projected. Read every area, power and throughput figure as an assumption carried forward.

## The cost of forgetting

Dispose is the price of the design. A chamber cannot be reused until its memory has been overwritten. At one 64-bit word per clock and 100 MHz, clearing 1 MiB takes about 1.3 ms, far longer than a short job runs. On a large chip the problem grows with the memory.

There are two ways to reduce it: clear more bytes per clock, or clear one region while computing in another.

## Ping-pong

With two chambers, one can be scrubbed while the other runs. The model `dual_chamber_pingpong.bil` states the requirements such a scheme must keep:

| Invariant | Meaning |
|---|---|
| `ComputeFabricMutex` | The two chambers never run on the shared compute at once |
| `NoResidualState` | A chamber is loaded only after it was verified clean |
| `ConstantWindow` | The scrub takes the same time whatever was dirtied |
| `RatifyAfterZeroize` | A result is released only after the scrub |

![Dual-chamber floorplan concept](../assets/examples/cpu-layout-dual-chamber-soc.svg)

*Figure: a concept floorplan. Its "proved" labels refer to invariants of the small `bil` model, not to hardware.*

The model explores these over a two-page chamber. It checks the protocol. It does not size anything, and its constant-window property holds because the model defines the window that way (Chapter 8).

### Why the scrub time must not depend on the data

A tempting optimization is to track which pages were written and clear only those. The dirty set is then a function of what the guest did, and the guest's behaviour may depend on secrets. Anyone who can time the dispose, including the next tenant waiting for the chamber, learns something about the previous one. The model therefore requires a **padded** window: `max_pages × 64` clocks, always.

With a constant window the dirty-page tracking buys no latency at all. The design note's recommendation is to remove it, or to size windows from a public, declared page quota.

## `K` banks instead of two chambers

Duplicating a whole chamber leaves half the memory idle. On a large accelerator, on-chip SRAM is the largest consumer of area (the critique note assumes 50 to 65%). The alternative is to split SRAM into `K` groups, keep `K−1` in service and scrub one, for a tax of `1/K`: 25% at `K = 4`, 12.5% at `K = 8`.

The compute units are not duplicated. Their state, a few accumulators and pipeline registers, clears in a handful of clocks; only memory takes long.

That attractive figure has two conditions attached, both found by the project's own follow-up note.

**The scrubber must keep up.** If jobs of run time `T_run` arrive on `R` runners and one group takes `T_s` to scrub, then `⌈R·T_s / T_run⌉` groups are being scrubbed at once. With a 12 MiB group, 64 bytes cleared per clock at 1 GHz (`T_s` = 196.6 µs), and seven runners, one scrubber keeps up only if jobs run for at least 1.38 ms. With 50 µs jobs, 28 groups would be scrubbing simultaneously, which is more groups than the design has.

**The concurrency model must be decided.** The formal model permits one running chamber. The `K = 8` plan assumes seven. The contract named `rotating_pool_active_banks` proves only that `k − 1` is at least three quarters of `k` for `k ≥ 4`. It checks neither the mutex nor the scrub rate.

| Scrub width (bytes per clock) | `T_s` for 12 MiB | Utilization, 50 µs jobs, one group | Two groups |
|---:|---:|---:|---:|
| 64 | 196.6 µs | 20.3% | 25.4% |
| 256 | 49.2 µs | 50.4% | 100% |
| 3072 | 4.1 µs | 92.4% | 100% |

At 1 GHz with one runner. The lesson is that **scrub width is the main lever**, not spare chambers. Width costs peak power: the same energy delivered in one forty-eighth of the time. The note estimates 3.84 W against 0.08 W and flags this assumption as the one most likely to change the answer.

## Exploring layouts

The same note asks which mix of chamber clusters (pairs, pools of four, pools of eight, narrow or wide scrubbers) best serves a mix of short and long jobs. It uses integer programming, and computes the **Gröbner fan** of the constraint matrix: the set of regions of priority space within which the same repair moves remain optimal. The toy model has 88 such regions but only a few distinct optimal designs. For a demand of three short and four long slots there are four, and only one, a single mixed pool of eight, fits the assumed eight-group die.

The program `tools/groebner-fan/fan.py` checks its optima against an independent dynamic program on 38,808 cases. That validates the arithmetic, not the costs fed into it.

## A real model: ResNet-50

The sharpest test is to ask whether an existing network fits. The note profiles an int8 ResNet-50 from the ONNX Model Zoo.

| Property | Measured | Against | Verdict |
|---|---:|---|---|
| Weights | 24.4 MiB | 64 MiB read-only store (design only) | Fits |
| Peak activations | 2.30 MiB | 12 MiB chamber (design only) | Fits |
| Peak activations | 2.30 MiB | **1 MiB arena of today's V1** | **Does not fit** |
| Multiply-accumulates per image | 3.86 G | — | Matches published figures |

Mapping its multiply layers onto 128 × 128 weight-stationary tiles gives array utilization between 18% and 26% if each pass pays 384 clocks of loading and draining without overlap, and about 78% if it paid none. The gap turns "double-buffer the weights" from an optimization into a requirement.

The same machine measured the network on a desktop CPU at 3.17 ms per image with eight threads, or 316 images per second. The note's projections for a 16-tile Crucible are in the thousands. Those are outputs of an uncalibrated model of hardware that does not exist, and any sixteen-tile accelerator would project similarly. They say nothing about the chamber design.

![Reticle-scale concept](../assets/examples/cpu-layout-reticle-die.svg)

![Compute tile concept](../assets/examples/cpu-layout-xl-compute-tile.svg)

## Where the model stops fitting

The research notes are candid about workloads that do not suit disposal.

| Workload | Verdict | Why |
|---|---|---|
| Batched inference, dense matrix work | Good | Much arithmetic per byte moved |
| Vector search over dense embeddings | Good | Same, with a static read-only corpus |
| Long-context autoregressive decoding | Weak | A large cache persists between tokens; disposing per token is impossible |
| Training | Poor | Optimizer state persists across millions of steps |
| Graph traversal, pointer chasing | Poor | Branchy and irregular on a simple core |

For the weak cases the options are to scope a chamber to a session or an epoch, or to keep state in encrypted off-chip memory. Each widens what must be trusted, and the notes say so.

The read-only weight store is itself a change to the model. It is memory that survives dispose by design. It is safe only if nothing can write to it from inside a chamber, and if its content is verified and bound into the artifact. None of that is designed in detail yet.


# Chapter 12. Critique and Roadmap

A security design earns trust partly by saying plainly where it fails. This chapter collects the objections, separating those about the idea from those about the current code.

## Objections to the idea

### "Confidential computing already exists"

Intel TDX, AMD SEV-SNP and GPU confidential computing run unmodified software today. Crucible cannot host Linux or a deep-learning framework and should not be presented as a substitute. What it offers that they do not is a very small trusted base and **bit-exact reproducible results**: a verifier can recompute the answer. That is a narrower product.

### "The host is still a speculative CPU"

It is, and this is the largest unprotected surface. Parsing, scheduling, networking and drivers on a conventional processor see the plaintext before it enters and after it leaves. A chamber does not change that. The notes propose moving sensitive non-numeric work into small control chambers, encrypting end to end so the host routes only ciphertext, and keeping the driver minimal. None is built.

### "A digest is not attestation"

Correct. The artifact digest is an unkeyed hash. Anyone who can run the same image can compute it, and a malicious host can simply print it. It detects *disagreement* between honest implementations. It does not prove to a remote party that a particular piece of hardware ran anything. That would need a device key, a signature over the digest and a freshness value from the verifier to prevent replay. The kernel crate can attach an HMAC-SHA256 quote with a key id and nonce (`AttestationQuote`), which helps only a verifier that holds the same key. There is no public-key signature, and the kernel's attestation log is an in-memory list of 32 records that drops new entries when full.

### "No speculation does not mean no side channels"

The tariff is public and depends on which instructions ran. A guest that branches on a secret leaks it through `cycles`, which is part of the digest, and through wall-clock time. Loads and stores at secret addresses still differ on banked memory. Power and electromagnetic emission are not addressed at all. A constant-time discipline for guest code, or a tariff mode that pads to a declared bound, would be needed before claiming confidentiality against a measuring adversary.

### "Models are not silicon"

The proofs are about abstractions; the parity is in simulation; the timing is a tool's estimate. Equivalence checking between RTL and netlist, clock-domain analysis and testing on parts are all ahead.

### "Pinned floating point leaves performance behind"

It gives up fused multiply-add and free reduction order. The integer tensor path gives up nothing, and carries the arithmetic-heavy work. A future profile could require fusion; it must not merely permit it.

## Defects and gaps found while writing this book

These come from reading the sources and re-running the checks on 2026-12-25.

### Fixed since

| Finding | Fix |
|---|---|
| The SoftISA `EnclaveSlot` zeroized a copy of guest memory and freed the live buffers unwiped | The slot keeps the live machine and zeroizes it |
| Outgrown output buffers, and slots dropped without `dispose`, were freed with guest data in them | Wiped before release; zeroized on drop |
| `bil verify` refuted three obligations, and the gate did not run it | Ranges stated as preconditions; `verify` added to the gate |
| Statements in `ADR-0003` and `bilisa-rv32i.md` predated the code | Datasheet corrected; dated note added to the ADR |
| Sealed SoftISA digests do not bind the fault kind | `BKART1V2` and `BKART3` added, in Rust and C |
| `bilisa_dotpack` never emits its numeric result | `bilisa2_dotpack` added, which emits and ratifies it |
| The policy digest does not bind the output predicate or the allowed exits | `BKPOL2` added |

### Still open

| Finding | Effect | Status of evidence |
|---|---|---|
| Ratification, the attestation log and every pinned golden still use the earlier framings | The stronger binding is available but is not what a consumer gets by default | From the call sites |
| The hardware model computes only the earlier framings | A hardware run cannot be compared under `BKART1V2` or `BKART3` | From the RTL |
| Attestation has a local HMAC quote only | A verifier must share the key; there is no public-key signature or hardware root | From `attestation.rs` |

## Roadmap

The repository's milestone plan for BilISA ([`3a-bilisa-crucible-evolution.md`](../roadmap/3a-bilisa-crucible-evolution.md)):

| Milestone | Content | State |
|---|---|---|
| M0–M1 | Specification and `bilisa/2` | Done |
| M2 | Lifecycle and a C second body | Done in part |
| M3 | Tensor tariff and goldens | Done in part |
| M4 | RTL simulation of BilISA | Done in part |
| M5 | Banked memory, zeroize, synthesis | Done in part; no board |
| M6 (about 2027 Q3) | Go/no-go decision on sealing `bilisa64/` and vector extensions | Open |
| M7 | ASIC-class features: dual issue, parallel zeroize, out-of-order only behind a dispose fence | Open |

![Roadmap context: the current architecture](../assets/examples/bilisa-architecture.svg)

## What to do next

In the order this author would take them.

1. **Decide where the gate runs.** `scripts/local-ci.sh` and git hooks run it locally; nothing runs it for a contributor who skips them.
2. **Move consumers to the versioned digests**, starting with the attestation log, and decide when the earlier ones are retired.
3. **Extend attestation** from a shared-key quote to signatures and freshness a third party can check.
4. **Put a physical board on a desk.** The simulation chain is as complete as simulation can make it.
5. **Cut the memory-read timing path** and measure across several seeds.
6. **Decide the concurrency model** before any further chamber-pool analysis.

The first three matter more than any new instruction. The project's distinctive asset is that its claims can be checked. That asset is only as good as its least accurate sentence.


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


# Appendix B: Verification Ledger

What can be run, what it checks, and what was run for this book.

## B.1 The gate

`./scripts/verify.sh` was run on 2026-12-25 on the `8d54051` sources and ended `ALL GREEN`. `--quick` and `--only` select subsets. The formal stages print `SKIP` if `bil` or `lake` is not found; on this run they were found.

## B.2 Numbered test cases

| ID | Tier | Subject |
|---|---|---|
| TC-01 | System | Boot and chamber ratification end to end |
| TC-02 | System | Command-line path yields the same policy digest |
| TC-03 | Unit | Cycle budget |
| TC-04 | Unit | Output budget |
| TC-05 | Unit | Linear address space bounds |
| TC-06 | Security | Malformed images rejected |
| TC-07 | Unit | ISA faults |
| TC-08 | Security | No host escape |
| TC-09 | Unit | Capability ordering |
| TC-10 | Integration | Dispose, idempotent |
| TC-11 | Unit | Single-flight chamber |
| TC-12 | Torture | Killed QEMU is not reported as success |
| TC-13 | Unit | Ratification predicates |
| TC-14 | Integration | Zeroization |
| TC-15 | Performance | Cycle ratchet |
| TC-16 | System | Ratify gate over the serial log |

Two limits are worth stating. TC-12 kills QEMU 0.3 s after start, so it shows that an early kill leaves no success markers, not that every interruption point is safe. TC-14's snapshot probe cannot see the live interpreter; a second test checks blocks as they are freed (Chapter 1).

## B.3 Opt-in checks outside the gate

| Command | Compares | Run for this book |
|---|---|---|
| `lake build` in `specs/lean` | Lean proofs | Yes; built, no `sorry` |
| `make -C sim <bilisa targets>` (RTL repository) | RTL simulation against vectors | Yes; eight targets, all passed |
| `make -C synth ecp5-pnr` (RTL repository) | Area and timing estimate | Yes; Chapter 10 |
| `scripts/bilisa-spike-diff.sh`, `bilisa-qemu-diff.sh` | BilISA against Spike and QEMU | No; results quoted from `PARITY.md` |
| `scripts/bilisa64-ref-diff.sh` | RV64 draft against Spike and QEMU | No; results quoted from `PARITY.md` |
| `scripts/bilisa-board-bridge.sh` | QEMU to RTL over TCP and LiteX | No; results quoted from the handoff log |

## B.4 Regenerating this book's computed appendices

```bash
CARGO_TARGET_DIR=target/book-gen \
  cargo run -q --manifest-path tools/book-gen/Cargo.toml -- . --check
```

With `--check` the command fails if the committed appendices no longer match what the interpreters produce. `scripts/build-book.sh` runs it before rendering.


<!-- GENERATED by tools/book-gen. Do not edit; run scripts/build-book.sh -->

# Appendix C: Sealed job ledger (generated)

Every name in `PolicyStore`, run on the Rust oracle when this appendix was built. `out` is shown escaped and truncated.

| Job | Path | cycles | out bytes | out |
|---|---|---:|---:|---|
| `policy` | SoftISA | 15 | 5 | `PASS\n` |
| `rev4` | SoftISA | 10 | 4 | `!LIB` |
| `rot4` | SoftISA | 10 | 4 | `IL1B` |
| `sum4` | SoftISA | 150 | 1 | `\x10` |
| `cmp4` | SoftISA | 24 | 1 | `\x01` |
| `lenN` | SoftISA | 22 | 3 | `ABC` |
| `pack2` | SoftISA | 178 | 1 | `\xab` |
| `bilisa_addi42` | bilisa | 2 | 0 | `` |
| `bilisa_pack8` | bilisa | 4 | 0 | `` |
| `bilisa_dotpack` | bilisa | 15 | 0 | `` |
| `bilisa2_policy` | bilisa/2 t1 | 9 | 5 | `PASS\n` |
| `bilisa2_rev4` | bilisa/2 t1 | 11 | 4 | `!LIB` |
| `bilisa2_rot4` | bilisa/2 t1 | 8 | 4 | `IL1B` |
| `bilisa2_sum4` | bilisa/2 t1 | 23 | 1 | `\x10` |
| `bilisa2_cmp4` | bilisa/2 t1 | 33 | 1 | `\x01` |
| `bilisa2_lenN` | bilisa/2 t1 | 6 | 3 | `ABC` |
| `bilisa2_pack2` | bilisa/2 t1 | 8 | 1 | `\xab` |
| `bilisa2_xl_tile_small` | bilisa/2 t2 | 52 | 24 | `\x1b\xc0\xff\xff…` |
| `bilisa2_xl_tile_large` | bilisa/2 t2 | 254 | 256 | `\x16\x14\x00\x00…` |
| `bilisa2_dotpack` | bilisa/2 t1 | 21 | 8 | `\x00\x00\x00?\x8…` |

## C.1 Digests

**`policy`**

- artifact `14ad56f22141c89095b78d1eb28cd846b3ad2c331a5c693f24a9a68711b317ea`
- policy `6f6c40f31d83e18f858b6d68a569537eea0c3a275e30fbb1e41825dfafffd2d4`

**`rev4`**

- artifact `33140a88274a2f81b7d3b245b7506a020f6180debd32cc89b575d2343a646f09`
- policy `1e5c7cbbc878a0e30f410a925057df62c2e0b8ce7eb549b107925898acb674e7`

**`rot4`**

- artifact `24784198062f6a05cc8d2047440574f644cd1eb961784864857294aecf5b7161`
- policy `aaa8b855577137137caf3682dafc92056c4d7caed17e8d15e953509efb303513`

**`sum4`**

- artifact `8d76a73c18e48626c9c979bf827a64cf2a5b61b9cd2c63b33e253444575ef030`
- policy `b0dcfb496de3511b9fe64b551a28cb7558d92bcdbda17afe459cdab065248cdc`

**`cmp4`**

- artifact `ad81704cadf0732df953644e0bf311454ddf19f5c0260c8d36f7a3c60c05c235`
- policy `706469e5bbeb3502d1e83f363e4db7e9744600ebb991ca3a446dfe99134d2ea7`

**`lenN`**

- artifact `48aafe76f28f57f50746e0a8125c5ff8a0b4e5b5fb08c5d2dbc9bf5a10965414`
- policy `f2264863e2dfe6bca64cf0fd7129b35f5460a421b2494a4783b970cfaa6970ad`

**`pack2`**

- artifact `9d349c2c71f1abaf81e0f186dfac55abcacb4bf0c301142d2409551fcae20801`
- policy `5e4fcf1488ea6752ce65a46566278ebc578c3be934906fe90f0322b34bf3ac18`

**`bilisa_addi42`**

- artifact `434ecc7811148e9137fc1fdacb12f79812cdebb061491502b77ca45ac4a94a21`
- policy `71b1cb296cf9d280258a31b29b441b0284062f6f4984c26f76996ffab70d25c9`

**`bilisa_pack8`**

- artifact `0171b044c726fe890edc0573babde26745e46f006676339a6972fb81c4d32904`
- policy `a0d117982a3d8c9126962a92f54e10e3759263c76d97ffa876c6e45e3622fbc8`

**`bilisa_dotpack`**

- artifact `a024e9b6c9e93ff945c6efeb3c79127e2c12b1cd979be9f4350a29a85b0cce65`
- policy `9d646b82a901a578002854ccb6f7153ae4b256ff539c6f843bedc6fb0775b09a`

**`bilisa2_policy`**

- artifact `bb9270c9032dd5cd020222b64d7becb6d3083e877b92c6856a684ee374e396ee`
- policy `0ae9f5a300989fab3eb1870b230e1949b09990473e29498882dc4b6fc2a759a9`

**`bilisa2_rev4`**

- artifact `8873d7675375fd6f9ddf33263020c7d25063ae94a7c133e381b7690807e7cdad`
- policy `0aaf1b3273908049bd4bca1b1659dd4137423175b430ab1aab69210d14c0fd58`

**`bilisa2_rot4`**

- artifact `0360365ea0b0417f0190a6afc39d492dacf49059c3b96c01780376084b3657ef`
- policy `b7210fd68a9ea721d8a574f245e9161f2d97948d31a8e46f6a88e2587a469c64`

**`bilisa2_sum4`**

- artifact `514ab7b32d3a851b567e827737ebb8e0dd5571b479cdce278fa26e1d099fac46`
- policy `cae185a30fb5b8272702caebcb86165a0a846786a27080692aeb3a2bace4e7f0`

**`bilisa2_cmp4`**

- artifact `b79a04014e091144aeb9e66ee4d6ce284faf43c85563e9698c9866556eefcabe`
- policy `b696cd8fc59bd2786e771ed4abb2ec50bd154cc3b1ffc2a37037733bbf23f120`

**`bilisa2_lenN`**

- artifact `4b011373e2f11d51f3b6d919035f7f0616b0ba0c6b908cc1104f045c44f3fd94`
- policy `a982a0542ed932dde435e17a408c6c2d9aafbcf4f4a111aba9d529851e58b8fa`

**`bilisa2_pack2`**

- artifact `ac0b0baba2d3dbb8dd1d0a8797b68153749f02f6f419c09a5b01d3045d77c628`
- policy `7dd9b592ad7640f90ee1b55cad1c5e458acf824d5e58bc22f79dac43742eeb3b`

**`bilisa2_xl_tile_small`**

- artifact `2fac26c167dd58cb6725aace1b06883a1e2021264be4cd833dcfb09c12df7352`
- policy `5d66e760e6217a7b1cc2be582a81fd0e79937ee4866646de70b089066bc2887a`

**`bilisa2_xl_tile_large`**

- artifact `0ab74b296b404e78dbc96d767515302c36972731589c780721ea9684f5e61029`
- policy `94dfa6ac529a9e4085143b8c0aac20b82907f41f6a062051e502746182893356`

**`bilisa2_dotpack`**

- artifact `1a4ef6cbad8a25adbc4a39c3c1d369175dc64dca27984cb5d567074095b7b8f1`
- policy `956187407a7c28a01b8436f5222061d191fd7728c54a48771fcae217a5c2caf8`



# Appendix D: Running and Extending the System

Commands are run from the repository root on a Linux host.

## D.1 Prerequisites

```bash
rustup target add aarch64-unknown-uefi
sudo apt-get install -y qemu-system-arm qemu-efi-aarch64 inkscape
```

The Rust toolchain builds the kernel; QEMU and the AAVMF firmware boot it; `inkscape` is used when the documentation graphics are regenerated. The formal stages additionally need `bil` and Lean's `lake`, and are skipped with a message if those are missing.

## D.2 Boot the kernel

```bash
cargo build -p bilkrnl --target aarch64-unknown-uefi --release
INTERACTIVE=1 ./scripts/run-qemu.sh
```

The serial console shows `bilkrnl: ready`, then one `RATIFIED` line with a 64-digit digest for each SoftISA job, a `cli: RATIFIED` line for `policy`, and `bilkrnl: halt`. The script writes the same text to `target/qemu-serial.log`.

| Variable | Default | Effect |
|---|---|---|
| `BUILD_MODE` | `release` | Which build to boot |
| `TIMEOUT_SEC` | 30 | How long QEMU may run |
| `SERIAL_LOG` | `target/qemu-serial.log` | Where the console is written |
| `SOFTCPU` | 0 | Attach the SoftISA device (needs the patched QEMU) |
| `MONITOR` | 0 | Rebuild with the interactive monitor |
| `QEMU_BIN` | `qemu-system-aarch64` | Which QEMU to use |

## D.3 The monitor

The monitor is a small command loop in the kernel, compiled in only with the `monitor` feature, so the default image does not contain it.

```bash
MONITOR=1 INTERACTIVE=1 ./scripts/run-qemu.sh
```

| Command | Effect |
|---|---|
| `help` | List commands |
| `jobs` | List the named jobs |
| `blast [job]` | Load, run, dispose and ratify a job (default `policy`) |
| `log` | Show the in-memory attestation log |
| `quit` | Leave the monitor and halt |

`blast bilisa2_xl_tile_small` runs the tensor job of the worked example. The attestation log holds 32 records, is lost at halt and is not signed.

## D.4 The soft-CPU device

```bash
./scripts/build-qemu-bil-softcpu.sh
SOFTCPU=1 ./scripts/run-qemu.sh
```

The first command builds a patched QEMU under `target/`. With it, the kernel reports `softcpu: probed` and each SoftISA job runs on the C body behind MMIO. The digests must equal the in-kernel ones, and `verify.sh` checks all seven when the patched QEMU exists.

## D.5 The gate

```bash
./scripts/verify.sh            # everything
./scripts/verify.sh --quick    # a faster subset
```

The full run regenerates documentation graphics, so it may leave files under `assets/` and `docs/assets/` modified.

## D.6 Host tools

```bash
# Step a job in a browser; bind to the local host only
cargo run -p bilvis -- serve --host 127.0.0.1 --open

# Assemble SoftISA from text, or lower a restricted bil program
cargo run -p bil1asm -- assemble prog.bil1.ir -o prog.bil1
cargo run -p bil1asm -- dump prog.bil1
```

A program for the assembler:

```text
.caps   IoOutBounded
.budget cycles=64 out=8 pages=1
.entry  start
.byte   0x2A                  ; data prefix, covered by code_digest
start:
    ldi 0x4f
    out
    halt
```

## D.7 Adding a sealed job

A job is a program, a rule for accepting its result and a name. In outline:

1. Write the program as a fixture function returning `(entry, bytes)`, with its inputs inside the bytes.
2. Write the failing twin: the same program with one sealed byte changed. A rule that cannot reject anything checks nothing.
3. Derive the expected output **independently** of the interpreter.
4. Register the name and its `RatifySpec` in `PolicyStore`.
5. Add the dispatch arm in the kernel's command-line code, and golden tests.
6. If the job should run on the other bodies, export fixtures and extend the lockstep harness.
7. Run `scripts/verify.sh`, then `scripts/build-book.sh`: the generator fails on a `PolicyStore` name it does not know how to run.

The cycle budget is part of the rule, so choose it from the measured count with a stated margin.


<!-- GENERATED by tools/book-gen. Do not edit; run scripts/build-book.sh -->

# Appendix E: Sealed job listings (generated)

Each listing shows every instruction the passing program **executed**, in address order, with the number of times it ran. Bytes that never execute are data. The listings come from stepping the interpreters when this appendix was built.

## E.1 SoftISA jobs

### `policy`

15 cycles; 61 bytes of code and data; entry 1.

```text
0000:  2a 03 00 00 06 2a 08 2b 00 03 00 00 06 55 08 2b
0010:  00 03 00 00 06 7f 08 2b 00 02 46 09 02 41 09 02
0020:  49 09 02 4c 09 02 0a 09 0a 01 00 02 50 09 02 41
0030:  09 02 53 09 02 53 09 02 0a 09 0a 01 00
```

```text
  pc  bytes     instruction      times
   1  03 00 00  ld 0x0000            1
   4  06 2a     subi 0x2a            1
   6  08 2b 00  jz 0x002b            1
  43  02 50     ldi 0x50             1
  45  09        out                  1
  46  02 41     ldi 0x41             1
  48  09        out                  1
  49  02 53     ldi 0x53             1
  51  09        out                  1
  52  02 53     ldi 0x53             1
  54  09        out                  1
  55  02 0a     ldi 0x0a             1
  57  09        out                  1
  58  0a 01     weaken 0x01          1
  60  00        halt                 1
```

### `rev4`

10 cycles; 23 bytes of code and data; entry 4.

```text
0000:  42 49 4c 21 03 03 00 09 03 02 00 09 03 01 00 09
0010:  03 00 00 09 0a 01 00
```

```text
  pc  bytes     instruction      times
   4  03 03 00  ld 0x0003            1
   7  09        out                  1
   8  03 02 00  ld 0x0002            1
  11  09        out                  1
  12  03 01 00  ld 0x0001            1
  15  09        out                  1
  16  03 00 00  ld 0x0000            1
  19  09        out                  1
  20  0a 01     weaken 0x01          1
  22  00        halt                 1
```

### `rot4`

10 cycles; 23 bytes of code and data; entry 4.

```text
0000:  42 49 4c 31 03 01 00 09 03 02 00 09 03 03 00 09
0010:  03 00 00 09 0a 01 00
```

```text
  pc  bytes     instruction      times
   4  03 01 00  ld 0x0001            1
   7  09        out                  1
   8  03 02 00  ld 0x0002            1
  11  09        out                  1
  12  03 03 00  ld 0x0003            1
  15  09        out                  1
  16  03 00 00  ld 0x0000            1
  19  09        out                  1
  20  0a 01     weaken 0x01          1
  22  00        halt                 1
```

### `sum4`

150 cycles; 128 bytes of code and data; entry 4.

```text
0000:  03 05 07 01 02 00 04 04 00 03 00 00 04 05 00 03
0010:  05 00 08 25 00 06 01 04 05 00 03 04 00 05 01 04
0020:  04 00 07 0f 00 03 01 00 04 05 00 03 05 00 08 41
0030:  00 06 01 04 05 00 03 04 00 05 01 04 04 00 07 2b
0040:  00 03 02 00 04 05 00 03 05 00 08 5d 00 06 01 04
0050:  05 00 03 04 00 05 01 04 04 00 07 47 00 03 03 00
0060:  04 05 00 03 05 00 08 79 00 06 01 04 05 00 03 04
0070:  00 05 01 04 04 00 07 63 00 03 04 00 09 0a 01 00
```

```text
  pc  bytes     instruction      times
   4  02 00     ldi 0x00             1
   6  04 04 00  st 0x0004            1
   9  03 00 00  ld 0x0000            1
  12  04 05 00  st 0x0005            1
  15  03 05 00  ld 0x0005            4
  18  08 25 00  jz 0x0025            4
  21  06 01     subi 0x01            3
  23  04 05 00  st 0x0005            3
  26  03 04 00  ld 0x0004            3
  29  05 01     addi 0x01            3
  31  04 04 00  st 0x0004            3
  34  07 0f 00  jmp 0x000f           3
  37  03 01 00  ld 0x0001            1
  40  04 05 00  st 0x0005            1
  43  03 05 00  ld 0x0005            6
  46  08 41 00  jz 0x0041            6
  49  06 01     subi 0x01            5
  51  04 05 00  st 0x0005            5
  54  03 04 00  ld 0x0004            5
  57  05 01     addi 0x01            5
  59  04 04 00  st 0x0004            5
  62  07 2b 00  jmp 0x002b           5
  65  03 02 00  ld 0x0002            1
  68  04 05 00  st 0x0005            1
  71  03 05 00  ld 0x0005            8
  74  08 5d 00  jz 0x005d            8
  77  06 01     subi 0x01            7
  79  04 05 00  st 0x0005            7
  82  03 04 00  ld 0x0004            7
  85  05 01     addi 0x01            7
  87  04 04 00  st 0x0004            7
  90  07 47 00  jmp 0x0047           7
  93  03 03 00  ld 0x0003            1
  96  04 05 00  st 0x0005            1
  99  03 05 00  ld 0x0005            2
 102  08 79 00  jz 0x0079            2
 105  06 01     subi 0x01            1
 107  04 05 00  st 0x0005            1
 110  03 04 00  ld 0x0004            1
 113  05 01     addi 0x01            1
 115  04 04 00  st 0x0004            1
 118  07 63 00  jmp 0x0063           1
 121  03 04 00  ld 0x0004            1
 124  09        out                  1
 125  0a 01     weaken 0x01          1
 127  00        halt                 1
```

### `cmp4`

24 cycles; 88 bytes of code and data; entry 8.

```text
0000:  aa bb cc dd aa bb cc dd 03 00 00 04 12 00 03 04
0010:  00 06 00 08 19 00 07 52 00 03 01 00 04 23 00 03
0020:  05 00 06 00 08 2a 00 07 52 00 03 02 00 04 34 00
0030:  03 06 00 06 00 08 3b 00 07 52 00 03 03 00 04 45
0040:  00 03 07 00 06 00 08 4c 00 07 52 00 02 01 09 0a
0050:  01 00 02 00 09 0a 01 00
```

```text
  pc  bytes     instruction      times
   8  03 00 00  ld 0x0000            1
  11  04 12 00  st 0x0012            1
  14  03 04 00  ld 0x0004            1
  17  06 aa     subi 0xaa            1
  19  08 19 00  jz 0x0019            1
  25  03 01 00  ld 0x0001            1
  28  04 23 00  st 0x0023            1
  31  03 05 00  ld 0x0005            1
  34  06 bb     subi 0xbb            1
  36  08 2a 00  jz 0x002a            1
  42  03 02 00  ld 0x0002            1
  45  04 34 00  st 0x0034            1
  48  03 06 00  ld 0x0006            1
  51  06 cc     subi 0xcc            1
  53  08 3b 00  jz 0x003b            1
  59  03 03 00  ld 0x0003            1
  62  04 45 00  st 0x0045            1
  65  03 07 00  ld 0x0007            1
  68  06 dd     subi 0xdd            1
  70  08 4c 00  jz 0x004c            1
  76  02 01     ldi 0x01             1
  78  09        out                  1
  79  0a 01     weaken 0x01          1
  81  00        halt                 1
```

### `lenN`

22 cycles; 63 bytes of code and data; entry 5.

```text
0000:  03 41 42 43 00 03 00 00 08 3c 00 03 01 00 09 03
0010:  00 00 06 01 04 00 00 08 3c 00 03 02 00 09 03 00
0020:  00 06 01 04 00 00 08 3c 00 03 03 00 09 03 00 00
0030:  06 01 04 00 00 08 3c 00 03 04 00 09 0a 01 00
```

```text
  pc  bytes     instruction      times
   5  03 00 00  ld 0x0000            1
   8  08 3c 00  jz 0x003c            1
  11  03 01 00  ld 0x0001            1
  14  09        out                  1
  15  03 00 00  ld 0x0000            1
  18  06 01     subi 0x01            1
  20  04 00 00  st 0x0000            1
  23  08 3c 00  jz 0x003c            1
  26  03 02 00  ld 0x0002            1
  29  09        out                  1
  30  03 00 00  ld 0x0000            1
  33  06 01     subi 0x01            1
  35  04 00 00  st 0x0000            1
  38  08 3c 00  jz 0x003c            1
  41  03 03 00  ld 0x0003            1
  44  09        out                  1
  45  03 00 00  ld 0x0000            1
  48  06 01     subi 0x01            1
  50  04 00 00  st 0x0000            1
  53  08 3c 00  jz 0x003c            1
  60  0a 01     weaken 0x01          1
  62  00        halt                 1
```

### `pack2`

178 cycles; 58 bytes of code and data; entry 2.

```text
0000:  0a 0b 02 00 04 02 00 03 00 00 08 1d 00 06 01 04
0010:  00 00 03 02 00 05 10 04 02 00 07 07 00 03 01 00
0020:  08 33 00 06 01 04 01 00 03 02 00 05 01 04 02 00
0030:  07 1d 00 03 02 00 09 0a 01 00
```

```text
  pc  bytes     instruction      times
   2  02 00     ldi 0x00             1
   4  04 02 00  st 0x0002            1
   7  03 00 00  ld 0x0000           11
  10  08 1d 00  jz 0x001d           11
  13  06 01     subi 0x01           10
  15  04 00 00  st 0x0000           10
  18  03 02 00  ld 0x0002           10
  21  05 10     addi 0x10           10
  23  04 02 00  st 0x0002           10
  26  07 07 00  jmp 0x0007          10
  29  03 01 00  ld 0x0001           12
  32  08 33 00  jz 0x0033           12
  35  06 01     subi 0x01           11
  37  04 01 00  st 0x0001           11
  40  03 02 00  ld 0x0002           11
  43  05 01     addi 0x01           11
  45  04 02 00  st 0x0002           11
  48  07 1d 00  jmp 0x001d          11
  51  03 02 00  ld 0x0002            1
  54  09        out                  1
  55  0a 01     weaken 0x01          1
  57  00        halt                 1
```

## E.2 BilISA `bilisa/2` jobs

### `bilisa2_policy`

9 cycles; 267 bytes of code and data; entry 0.

```text
  pc    word      instruction                  times
0x0000  10000093  addi   x1, x0, 256               1
0x0004  0000c283  lbu    x5, 0(x1)                 1
0x0008  02a00313  addi   x6, x0, 42                1
0x000c  02628263  beq    x5, x6, +36               1
0x0030  00108113  addi   x2, x1, 1                 1
0x0034  00500193  addi   x3, x0, 5                 1
0x0038  0631007b  bil.out_buf x2, x3               1
0x003c  0210007b  bil.weaken 1                     1
0x0040  00100073  ebreak                           1
```

### `bilisa2_rev4`

11 cycles; 260 bytes of code and data; entry 0.

```text
  pc    word      instruction                  times
0x0000  10000093  addi   x1, x0, 256               1
0x0004  0030c283  lbu    x5, 3(x1)                 1
0x0008  0402807b  bil.out    x5                    1
0x000c  0020c283  lbu    x5, 2(x1)                 1
0x0010  0402807b  bil.out    x5                    1
0x0014  0010c283  lbu    x5, 1(x1)                 1
0x0018  0402807b  bil.out    x5                    1
0x001c  0000c283  lbu    x5, 0(x1)                 1
0x0020  0402807b  bil.out    x5                    1
0x0024  0210007b  bil.weaken 1                     1
0x0028  00100073  ebreak                           1
```

### `bilisa2_rot4`

8 cycles; 260 bytes of code and data; entry 0.

```text
  pc    word      instruction                  times
0x0000  10000093  addi   x1, x0, 256               1
0x0004  00108113  addi   x2, x1, 1                 1
0x0008  00300193  addi   x3, x0, 3                 1
0x000c  0631007b  bil.out_buf x2, x3               1
0x0010  0000c283  lbu    x5, 0(x1)                 1
0x0014  0402807b  bil.out    x5                    1
0x0018  0210007b  bil.weaken 1                     1
0x001c  00100073  ebreak                           1
```

### `bilisa2_sum4`

23 cycles; 260 bytes of code and data; entry 0.

```text
  pc    word      instruction                  times
0x0000  10000093  addi   x1, x0, 256               1
0x0004  00000113  addi   x2, x0, 0                 1
0x0008  00008193  addi   x3, x1, 0                 1
0x000c  00408213  addi   x4, x1, 4                 1
0x0010  0001c283  lbu    x5, 0(x3)                 4
0x0014  00510133  add    x2, x2, x5                4
0x0018  00118193  addi   x3, x3, 1                 4
0x001c  fe419ae3  bne    x3, x4, -12               4
0x0020  0401007b  bil.out    x2                    1
0x0024  0210007b  bil.weaken 1                     1
0x0028  00100073  ebreak                           1
```

### `bilisa2_cmp4`

33 cycles; 264 bytes of code and data; entry 0.

```text
  pc    word      instruction                  times
0x0000  10000093  addi   x1, x0, 256               1
0x0004  00008113  addi   x2, x1, 0                 1
0x0008  00408193  addi   x3, x1, 4                 1
0x000c  00408213  addi   x4, x1, 4                 1
0x0010  00014283  lbu    x5, 0(x2)                 4
0x0014  0001c303  lbu    x6, 0(x3)                 4
0x0018  00629e63  bne    x5, x6, +28               4
0x001c  00110113  addi   x2, x2, 1                 4
0x0020  00118193  addi   x3, x3, 1                 4
0x0024  fe4116e3  bne    x2, x4, -20               4
0x0028  00100393  addi   x7, x0, 1                 1
0x002c  0403807b  bil.out    x7                    1
0x0030  0080006f  jal                              1
0x0038  0210007b  bil.weaken 1                     1
0x003c  00100073  ebreak                           1
```

### `bilisa2_lenN`

6 cycles; 261 bytes of code and data; entry 0.

```text
  pc    word      instruction                  times
0x0000  10000093  addi   x1, x0, 256               1
0x0004  0000c183  lbu    x3, 0(x1)                 1
0x0008  00108113  addi   x2, x1, 1                 1
0x000c  0631007b  bil.out_buf x2, x3               1
0x0010  0210007b  bil.weaken 1                     1
0x0014  00100073  ebreak                           1
```

### `bilisa2_pack2`

8 cycles; 258 bytes of code and data; entry 0.

```text
  pc    word      instruction                  times
0x0000  10000093  addi   x1, x0, 256               1
0x0004  0000c283  lbu    x5, 0(x1)                 1
0x0008  0010c303  lbu    x6, 1(x1)                 1
0x000c  00429293  slli   x5, x5, 4                 1
0x0010  0062e2b3  or     x5, x5, x6                1
0x0014  0402807b  bil.out    x5                    1
0x0018  0210007b  bil.weaken 1                     1
0x001c  00100073  ebreak                           1
```

## E.3 Tensor tile jobs (`tariff_id = 2`)

### `bilisa2_xl_tile_small`

52 cycles; 412 bytes of code and data; entry 0.

```text
  pc    word      instruction                  times
0x0000  10000093  addi   x1, x0, 256               1
0x0004  8200805b  sys.cfg_tile      x1             1
0x0008  12000113  addi   x2, x0, 288               1
0x000c  14000193  addi   x3, x0, 320               1
0x0010  8401005b  sys.load_row_a    x2             2
0x0014  01010113  addi   x2, x2, 16                2
0x0018  fe311ce3  bne    x2, x3, -8                2
0x001c  14000113  addi   x2, x0, 320               1
0x0020  17000193  addi   x3, x0, 368               1
0x0024  8601005b  sys.load_col_b    x2             3
0x0028  01010113  addi   x2, x2, 16                3
0x002c  fe311ce3  bne    x2, x3, -8                3
0x0030  00400213  addi   x4, x0, 4                 1
0x0034  8800005b  sys.pulse_mac                    4
0x0038  fff20213  addi   x4, x4, -1                4
0x003c  fe021ce3  bne    x4, x0, -8                4
0x0040  11000113  addi   x2, x0, 272               1
0x0044  8c01005b  sys.store_slice_c x2             1
0x0048  18400293  addi   x5, x0, 388               1
0x004c  01800313  addi   x6, x0, 24                1
0x0050  0662807b  bil.out_buf x5, x6               1
0x0054  0210007b  bil.weaken 1                     1
0x0058  00100073  ebreak                           1
```

### `bilisa2_xl_tile_large`

254 cycles; 1056 bytes of code and data; entry 0.

```text
  pc    word      instruction                  times
0x0000  10000093  addi   x1, x0, 256               1
0x0004  8200805b  sys.cfg_tile      x1             1
0x0008  12000113  addi   x2, x0, 288               1
0x000c  1a000193  addi   x3, x0, 416               1
0x0010  8401005b  sys.load_row_a    x2             8
0x0014  01010113  addi   x2, x2, 16                8
0x0018  fe311ce3  bne    x2, x3, -8                8
0x001c  1a000113  addi   x2, x0, 416               1
0x0020  22000193  addi   x3, x0, 544               1
0x0024  8601005b  sys.load_col_b    x2             8
0x0028  01010113  addi   x2, x2, 16                8
0x002c  fe311ce3  bne    x2, x3, -8                8
0x0030  01000213  addi   x4, x0, 16                1
0x0034  8800005b  sys.pulse_mac                   16
0x0038  fff20213  addi   x4, x4, -1               16
0x003c  fe021ce3  bne    x4, x0, -8               16
0x0040  11000113  addi   x2, x0, 272               1
0x0044  8c01005b  sys.store_slice_c x2             1
0x0048  32000293  addi   x5, x0, 800               1
0x004c  10000313  addi   x6, x0, 256               1
0x0050  0662807b  bil.out_buf x5, x6               1
0x0054  0210007b  bil.weaken 1                     1
0x0058  00100073  ebreak                           1
```



<!-- GENERATED by tools/book-gen. Do not edit; run scripts/build-book.sh -->

# Appendix F: The trusted core in code (generated)

The functions that the guarantees of this book rest on, copied from the sources when the book was built. They are short enough to read, which is the point of keeping the machine small. All paths are under the repository root.

## F.1 The capability order

Three levels, and a ratchet that only goes down.

`bilkrnl-core/src/cap.rs`, line 5:

```rust
/// Capability lattice ordered weakest → strongest.
///
/// Ratchet rule: a live capability may only move to a *weaker* (or equal) value.
/// EFI / host calls are intentionally absent — not grantable to enclaves in V1.
#[derive(Clone, Copy, Debug, Ord, PartialOrd, Eq, PartialEq, Hash)]
#[repr(u8)]
pub enum Cap {
    None = 0,
    Compute = 1,
    IoOutBounded = 2,
}
```

`bilkrnl-core/src/cap.rs`, line 52:

```rust
impl CapPoset {
    /// Meet (greatest lower bound).
    pub fn meet(a: Cap, b: Cap) -> Cap {
        core::cmp::min(a, b)
    }

    /// Join (least upper bound).
    pub fn join(a: Cap, b: Cap) -> Cap {
        core::cmp::max(a, b)
    }

    /// Forward-only ratchet: `to` must be ≤ `from`.
    pub fn weaken(from: Cap, to: Cap) -> Result<Cap, CapError> {
        if to <= from {
            Ok(to)
        } else {
            Err(CapError::RatchetViolation { from, to })
        }
    }
}
```

## F.2 The SoftISA step

One instruction: charge, check the capability, fetch, decode, execute. Every fault leaves through `FaultKind`.

`bilkrnl-core/src/isa.rs`, line 151:

```rust
/// Execute exactly one instruction. Commits or faults — no alternate-path prefetch.
pub fn step(&mut self) -> Result<Option<ExitReason>, FaultKind> {
    match self.account.charge_cycle(&self.budget) {
        Err(BudgetError::CyclesExceeded { .. }) => return Ok(Some(ExitReason::BudgetExceeded)),
        Err(_) => unreachable!(),
        Ok(()) => {}
    }

    if self.caps < Cap::Compute {
        return Err(FaultKind::MissingCap);
    }

    let op = self.read_u8()?;

    // Host/EFI-shaped opcodes: hard fault, never side-effect host.
    if (0xE0..=0xEF).contains(&op) {
        return Err(FaultKind::HostEscapeAttempt(op));
    }

    match op {
        x if x == Op::Halt as u8 => Ok(Some(ExitReason::Halt)),
        x if x == Op::Nop as u8 => Ok(None),
        x if x == Op::LoadImm as u8 => {
            self.acc = self.read_u8()?;
            Ok(None)
        }
        x if x == Op::Load as u8 => {
            let addr = self.read_u16()?;
            self.acc = self.mem_load(addr)?;
            Ok(None)
        }
        x if x == Op::Store as u8 => {
            let addr = self.read_u16()?;
            self.mem_store(addr, self.acc)?;
            Ok(None)
        }
        x if x == Op::AddImm as u8 => {
            let imm = self.read_u8()?;
            self.acc = self.acc.wrapping_add(imm);
            Ok(None)
        }
        x if x == Op::SubImm as u8 => {
            let imm = self.read_u8()?;
            self.acc = self.acc.wrapping_sub(imm);
            Ok(None)
        }
        x if x == Op::Jmp as u8 => {
            let addr = self.read_u16()?;
            if addr as usize >= self.mem.len() {
                return Err(FaultKind::PcOob);
            }
            self.pc = addr as u32;
            Ok(None)
        }
        x if x == Op::Jz as u8 => {
            let addr = self.read_u16()?;
            if self.acc == 0 {
                if addr as usize >= self.mem.len() {
                    return Err(FaultKind::PcOob);
                }
                self.pc = addr as u32;
            }
            Ok(None)
        }
        x if x == Op::Out as u8 => {
            if self.caps < Cap::IoOutBounded {
                return Err(FaultKind::MissingCap);
            }
            match self.account.charge_out(1, &self.budget) {
                Err(BudgetError::OutBytesExceeded { .. }) => {
                    return Err(FaultKind::OutOverflow);
                }
                Err(_) => unreachable!(),
                Ok(()) => {}
            }
            crate::wipe::extend_wiping(&mut self.out, &[self.acc]);
            Ok(None)
        }
        x if x == Op::Weaken as u8 => {
            let raw = self.read_u8()?;
            let to = Cap::from_u8(raw).ok_or(FaultKind::IllegalOpcode(raw))?;
            self.caps = crate::cap::CapPoset::weaken(self.caps, to)
                .map_err(|_| FaultKind::MissingCap)?;
            Ok(None)
        }
        other => Err(FaultKind::IllegalOpcode(other)),
    }
}
```

## F.3 The SoftISA slot

Single flight, run once, dispose. Compare `dispose` here with the finding in Chapter 12: it is worth reading closely.

`bilkrnl-core/src/enclave.rs`, line 57:

```rust
pub fn load(&mut self, img: BytecodeImage) -> Result<EnclaveId, LoadError> {
    if let Some((id, phase)) = &self.active {
        if !matches!(phase, Phase::Disposed { .. }) {
            return Err(LoadError::Busy(*id));
        }
    }
    let vm = Vm::new(&img.code, img.entry, img.budget, img.initial_caps)
        .map_err(|_| LoadError::VmInit)?;
    let id = EnclaveId(self.next_id);
    self.next_id += 1;
    self.active = Some((id, Phase::Loaded(vm)));
    Ok(id)
}
```

`bilkrnl-core/src/enclave.rs`, line 76:

```rust
pub fn run(&mut self, id: EnclaveId) -> Result<EnclaveResult, RunError> {
    {
        let (slot_id, phase) = self.active.as_ref().ok_or(RunError::NotFound(id))?;
        if *slot_id != id {
            return Err(RunError::NotFound(id));
        }
        match phase {
            Phase::Disposed { .. } => return Err(RunError::Disposed(id)),
            Phase::Ran(_) => return Err(RunError::AlreadyRan(id)),
            Phase::Loaded(_) => {}
        }
    }
    let (_, phase) = self.active.take().unwrap();
    let mut vm = match phase {
        Phase::Loaded(vm) => vm,
        _ => unreachable!(),
    };
    let result = vm.run();
    // Keep the live VM: dispose must zeroize the real state, not a copy.
    self.active = Some((id, Phase::Ran(vm)));
    Ok(result)
}
```

`bilkrnl-core/src/enclave.rs`, line 99:

```rust
pub fn dispose(&mut self, id: EnclaveId) -> Result<(), DisposeError> {
    let (slot_id, phase) = self.active.as_mut().ok_or(DisposeError::NotFound(id))?;
    if *slot_id != id {
        return Err(DisposeError::NotFound(id));
    }
    match phase {
        Phase::Disposed { .. } => Ok(()), // idempotent
        Phase::Loaded(vm) | Phase::Ran(vm) => {
            vm.zeroize();
            let zero_probe = vm.mem.clone();
            *phase = Phase::Disposed { zero_probe };
            Ok(())
        }
    }
}
```

`bilkrnl-core/src/isa.rs`, line 260:

```rust
/// Zeroize linear memory and out buffer (dispose helper).
pub fn zeroize(&mut self) {
    crate::wipe::wipe(&mut self.mem);
    crate::wipe::wipe(&mut self.out);
    self.out.clear();
    self.acc = 0;
    self.pc = 0;
    self.caps = Cap::None;
    self.account = BudgetAccount::default();
}
```

## F.4 Ratification

Five checks in a fixed order. The first failure names the rejection.

`bilkrnl-core/src/chamber.rs`, line 59:

```rust
/// Ratify an enclave result. Caller must have already disposed enclave state.
pub fn chamber_ratify(res: &EnclaveResult, expect: &RatifySpec) -> ChamberDecision {
    if !exit_allowed(expect, res.exit) {
        return ChamberDecision::Reject {
            reason: ChamberReject::ExitNotAllowed,
        };
    }
    if res.cycles > expect.max_cycles {
        return ChamberDecision::Reject {
            reason: ChamberReject::CyclesOverBudget {
                cycles: res.cycles,
                max: expect.max_cycles,
            },
        };
    }
    let out_len = res.out.len() as u32;
    if out_len > expect.max_out_bytes {
        return ChamberDecision::Reject {
            reason: ChamberReject::OutTooLarge {
                len: out_len,
                max: expect.max_out_bytes,
            },
        };
    }
    // Caps at exit must not exceed ceiling (stronger than ceiling = violation).
    if res.caps_at_exit > expect.required_caps_ceiling {
        return ChamberDecision::Reject {
            reason: ChamberReject::CapCeilingViolated {
                at_exit: res.caps_at_exit,
                ceiling: expect.required_caps_ceiling,
            },
        };
    }
    if !out_ok(&expect.out_predicate, &res.out) {
        return ChamberDecision::Reject {
            reason: ChamberReject::OutPredicateFailed,
        };
    }
    ChamberDecision::Ratified {
        artifact_digest: artifact_digest(res),
    }
}
```

## F.5 The artifact bytes

What the SoftISA digest covers, and by omission what it does not.

`bilkrnl-core/src/enclave.rs`, line 159:

```rust
/// Artifact digest over exit tag + out bytes + digests (stable ratification input).
pub fn artifact_bytes(result: &EnclaveResult) -> Vec<u8> {
    let mut v = Vec::new();
    let tag: u8 = match result.exit {
        crate::isa::ExitReason::Halt => 0,
        crate::isa::ExitReason::BudgetExceeded => 1,
        crate::isa::ExitReason::Fault(_) => 2,
    };
    v.push(tag);
    v.extend_from_slice(&result.cycles.to_le_bytes());
    v.extend_from_slice(&(result.out.len() as u32).to_le_bytes());
    v.extend_from_slice(&result.out);
    v.extend_from_slice(&result.code_digest);
    v.extend_from_slice(&result.out_digest);
    v
}
```

## F.6 The BilISA slot

The same lifecycle, clearing the live machine.

`bilkrnl-core/src/bilisa/slot.rs`, line 182:

```rust
/// Zeroize the VM (loaded or ran), snapshot the residue probe, drop the VM. Idempotent.
pub fn dispose(&mut self, id: EnclaveId) -> Result<(), DisposeError> {
    let (slot_id, phase) = self.active.as_mut().ok_or(DisposeError::NotFound(id))?;
    if *slot_id != id {
        return Err(DisposeError::NotFound(id));
    }
    match phase {
        Phase::Disposed(_) => {}
        Phase::Loaded(vm) | Phase::Ran(vm) => {
            vm.zeroize();
            let residue = BilResidue::capture(vm);
            *phase = Phase::Disposed(residue);
        }
    }
    Ok(())
}
```

`bilkrnl-core/src/bilisa/mod.rs`, line 499:

```rust
pub fn zeroize(&mut self) {
    crate::wipe::wipe(&mut self.mem);
    crate::wipe::wipe(&mut self.out);
    self.out.clear();
    self.x = [0; 32];
    self.pc = 0;
    self.caps = Cap::None;
    self.account = BudgetAccount::default();
    self.xl_sys.wipe();
}
```

## F.7 The guest's way out

The three `custom-3` control operations. Note the order in the output paths: capability, then budget, then bounds, then an all-or-nothing append.

`bilkrnl-core/src/bilisa/xl_ctrl.rs`, line 17:

```rust
pub(super) fn execute(
    vm: &mut BilVm,
    insn: u32,
    next_pc: u32,
) -> Result<Option<ExitReason>, FaultKind> {
    let rd = (insn >> 7) & 0x1f;
    let funct3 = (insn >> 12) & 0x7;
    let rs1 = ((insn >> 15) & 0x1f) as usize;
    let rs2 = ((insn >> 20) & 0x1f) as usize;
    let funct7 = (insn >> 25) & 0x7f;

    // Strict decode: every Crucible control op is funct3=000, rd=x0. (`bilisa/2` re-tags
    // this as `IllegalInsn(word)`.)
    let illegal = Err(FaultKind::IllegalOpcode(OP_CUSTOM3 as u8));
    if funct3 != 0 || rd != 0 {
        return illegal;
    }

    match funct7 {
        FUNCT7_WEAKEN => {
            // I-type shape: imm[11:5] = funct7, imm[4:0] (the rs2 slot) = Cap byte; rs1 = x0.
            if rs1 != 0 {
                return illegal;
            }
            let to = Cap::from_u8(rs2 as u8).ok_or(FaultKind::MissingCap)?;
            vm.caps = CapPoset::weaken(vm.caps, to).map_err(|_| FaultKind::MissingCap)?;
        }
        FUNCT7_OUT => {
            if rs2 != 0 {
                return illegal;
            }
            if vm.caps < Cap::IoOutBounded {
                return Err(FaultKind::MissingCap);
            }
            charge_out(vm, 1)?;
            let byte = vm.reg_read(rs1) as u8;
            crate::wipe::extend_wiping(&mut vm.out, &[byte]);
        }
        FUNCT7_OUT_BUF => {
            if vm.caps < Cap::IoOutBounded {
                return Err(FaultKind::MissingCap);
            }
            let ptr = vm.reg_read(rs1);
            let len = vm.reg_read(rs2);
            // len = 0: no-op (no charge beyond the tariff, no bounds check).
            if len != 0 {
                // Charge first (overflow wins over OOB), then bounds-check, then copy:
                // all-or-nothing — `out` only grows when both succeed.
                charge_out(vm, len)?;
                let a = vm.mem_range(ptr, len as usize)?;
                let end = a + len as usize;
                crate::wipe::extend_wiping(&mut vm.out, &vm.mem[a..end]);
            }
        }
        _ => return illegal,
    }
    vm.pc = next_pc;
    Ok(None)
}
```

## F.8 One systolic pulse

Preconditions, then the surcharge, and only then the arithmetic. The loop is the whole of the specified behaviour: any array that produces the same accumulators conforms.

`bilkrnl-core/src/bilisa/xl_sys/tile.rs`, line 177:

```rust
fn pulse_mac<H: XlHost>(vm: &mut H) -> Result<Option<ExitReason>, FaultKind> {
    let st = vm.xl_sys();
    if !st.configured || st.rows != st.m || st.cols != st.n || st.k_ctr >= st.k {
        return Err(illegal());
    }
    let (m, n) = (st.m, st.n);
    if let Some(exit) = surcharge(vm, pulse_surcharge(m, n)) {
        return Ok(Some(exit));
    }
    mac_one(vm.xl_sys());
    Ok(None)
}
```

`bilkrnl-core/src/bilisa/xl_sys/tile.rs`, line 190:

```rust
/// One `k` slice of the MAC array (`k = k_ctr`), then `k_ctr += 1`. Shared with the DRAFT
/// `sys.pulse_run`; preconditions and the surcharge are the caller's.
pub(super) fn mac_one(st: &mut super::XlSysState) {
    let (m, n, k, kk) = (st.m as usize, st.n as usize, st.k as usize, st.k_ctr as usize);
    for mi in 0..m {
        let a = st.a_stage[mi * k + kk] as i32;
        for ni in 0..n {
            let b = st.b_stage[ni * k + kk] as i32;
            let acc = &mut st.tile_acc[mi * n + ni];
            *acc = acc.wrapping_add(a.wrapping_mul(b));
        }
    }
    st.k_ctr += 1;
    st.pulse_ctr = st.k_ctr as u64;
}
```

`bilkrnl-core/src/bilisa/xl_sys/tile.rs`, line 38:

```rust
/// Extra cycles of one `pulse_mac` on an `m×n` tile.
pub const fn pulse_surcharge(m: u16, n: u16) -> u64 {
    (m as u64 * n as u64).div_ceil(PE_LANES)
}
```



# Appendix G: Glossary

**ADR.** Architecture decision record, under `docs/adr/`.

**Arena.** The chamber's flat guest memory, addressed from zero.

**Artifact digest.** SHA-256 over a fixed byte string describing a finished run. Not a signature.

**`BIL1`, `BI32`.** The image headers for SoftISA and BilISA.

**`bil`.** Bounded Invariant Logic, a separate host-side language and checker.

**BilISA.** The RV32I-compatible instruction set with Crucible extensions.

**Blast chamber.** An older name for Crucible.

**`BKART2`, `BKART64D`.** Framing of the artifact bytes for `bilisa/2` and the 64-bit draft.

**Body.** One implementation of an instruction set: Rust, C or RTL.

**Capability.** The level that says what a guest may do: `None`, `Compute` or `IoOutBounded`.

**Chamber.** The isolated memory and machine state of one run.

**Crucible.** The isolation model: load, run, dispose, ratify, digest.

**Dispose.** Destroying a run's mutable state.

**Draft.** Unsealed; may change without notice.

**End-state digest.** A test-only digest of registers, `pc` and memory before dispose.

**Golden.** A pinned expected value checked by a test.

**Lockstep.** Running two bodies on the same inputs and comparing results.

**Path tag.** The name of a separately pinned behaviour, such as `bilisa/2`.

**Ratify.** Checking a result against a rule chosen by the consumer.

**Residue.** State left over from an earlier run.

**Sealed.** Fixed by goldens; changes require a new identifier.

**SoftISA.** The eleven-operation accumulator instruction set the kernel runs by default.

**Tariff.** The rule that assigns `cycles` to instructions, identified by `tariff_id`.

**TCB.** Trusted computing base: what must be correct for the guarantees to hold.

**Tile.** The `M × N × K` unit of tensor work.

**Zeroize.** Overwriting state with zero; `ZERO_VERIFIED` reports that it was done.


<!-- GENERATED by tools/book-gen. Do not edit; run scripts/build-book.sh -->

# Appendix W: The worked example, step by step (generated)

One policy gate and one tensor job, followed from sealed bytes to ratified digest. Every number here was produced by running `bilkrnl-core` when the book was built.

## W.1 SoftISA: the sealed `BIL1` image

93 bytes: a 32-byte header and 61 bytes of code. Entry is 1; byte 0 of the code is the candidate value `0x2a`.

```text
0000:  42 49 4c 31 01 00 00 00 3d 00 00 00 02 00 00 00
0010:  80 00 00 00 00 00 00 00 08 00 00 00 01 00 00 00
0020:  2a 03 00 00 06 2a 08 2b 00 03 00 00 06 55 08 2b
0030:  00 03 00 00 06 7f 08 2b 00 02 46 09 02 41 09 02
0040:  49 09 02 4c 09 02 0a 09 0a 01 00 02 50 09 02 41
0050:  09 02 53 09 02 53 09 02 0a 09 0a 01 00
```

## W.2 SoftISA: every step of the run

`cycles` is the count after the step; `ACC` and `caps` are the state after it.

| cycles | pc | bytes | instruction | ACC | caps | out so far |
|---:|---:|---|---|---:|---|---|
| 1 | 1 | `03 00 00` | `ld 0x0000` | `0x2a` | IoOutBounded | `` |
| 2 | 4 | `06 2a` | `subi 0x2a` | `0x00` | IoOutBounded | `` |
| 3 | 6 | `08 2b 00` | `jz 0x002b` | `0x00` | IoOutBounded | `` |
| 4 | 43 | `02 50` | `ldi 0x50` | `0x50` | IoOutBounded | `` |
| 5 | 45 | `09` | `out` | `0x50` | IoOutBounded | `P` |
| 6 | 46 | `02 41` | `ldi 0x41` | `0x41` | IoOutBounded | `P` |
| 7 | 48 | `09` | `out` | `0x41` | IoOutBounded | `PA` |
| 8 | 49 | `02 53` | `ldi 0x53` | `0x53` | IoOutBounded | `PA` |
| 9 | 51 | `09` | `out` | `0x53` | IoOutBounded | `PAS` |
| 10 | 52 | `02 53` | `ldi 0x53` | `0x53` | IoOutBounded | `PAS` |
| 11 | 54 | `09` | `out` | `0x53` | IoOutBounded | `PASS` |
| 12 | 55 | `02 0a` | `ldi 0x0a` | `0x0a` | IoOutBounded | `PASS` |
| 13 | 57 | `09` | `out` | `0x0a` | IoOutBounded | `PASS\n` |
| 14 | 58 | `0a 01` | `weaken 0x01` | `0x0a` | Compute | `PASS\n` |
| 15 | 60 | `00` | `halt` | `0x0a` | Compute | `PASS\n` |

## W.3 SoftISA: artifact bytes and digests

- `exit`: Halt; `cycles`: 15; `out`: `PASS\n`; `caps_at_exit`: Compute
- `code_digest`: `3f7cdae560a00676d9e0d0daee614adc24b4602e9b86eb9acaeec64c740043f3`
- `out_digest`: `c26de83abdc9496cd1301470918ec39ecca1cf389ef0ae1c6504da1800d1c431`
- `artifact_digest`: `14ad56f22141c89095b78d1eb28cd846b3ad2c331a5c693f24a9a68711b317ea`

The 82 bytes that are hashed (tag, cycles, out length, out, code digest, out digest):

```text
0000:  00 0f 00 00 00 00 00 00 00 05 00 00 00 50 41 53
0010:  53 0a 3f 7c da e5 60 a0 06 76 d9 e0 d0 da ee 61
0020:  4a dc 24 b4 60 2e 9b 86 eb 9a ca ee c6 4c 74 00
0030:  43 f3 c2 6d e8 3a bd c9 49 6c d1 30 14 70 91 8e
0040:  c3 9e cc a1 cf 38 9e f0 ae 1c 65 04 da 18 00 d1
0050:  c4 31
```

## W.4 BilISA: the same policy gate as RV32I

`bilisa2_policy`: 267 bytes of raw RV32I plus sealed data, entry 0. Instructions executed, in order:

| cycles | pc | word | instruction | register written |
|---:|---:|---|---|---|
| 1 | 0x00 | `10000093` | `addi   x1, x0, 256` | x1=0x100 |
| 2 | 0x04 | `0000c283` | `lbu    x5, 0(x1)` | x5=0x2a |
| 3 | 0x08 | `02a00313` | `addi   x6, x0, 42` | x6=0x2a |
| 4 | 0x0c | `02628263` | `beq    x5, x6, +36` |  |
| 5 | 0x30 | `00108113` | `addi   x2, x1, 1` | x2=0x101 |
| 6 | 0x34 | `00500193` | `addi   x3, x0, 5` | x3=0x5 |
| 7 | 0x38 | `0631007b` | `bil.out_buf x2, x3` |  |
| 8 | 0x3c | `0210007b` | `bil.weaken 1` |  |
| 9 | 0x40 | `00100073` | `ebreak` |  |

- `out`: `PASS\n`; `cycles`: 9
- `code_digest`: `fbb9c29a183e1dbdd7fb4f73249c0b97c7a008447600350b5e1e4fcb0ce6e24f`
- `artifact_digest` (`BKART2`): `bb9270c9032dd5cd020222b64d7becb6d3083e877b92c6856a684ee374e396ee`

```text
0000:  42 4b 41 52 54 32 00 02 00 00 00 02 00 01 00 00
0010:  00 00 09 00 00 00 00 00 00 00 05 00 00 00 50 41
0020:  53 53 0a fb b9 c2 9a 18 3e 1d bd d7 fb 4f 73 24
0030:  9c 0b 97 c7 a0 08 44 76 00 35 0b 5e 1e 4f cb 0c
0040:  e6 e2 4f c2 6d e8 3a bd c9 49 6c d1 30 14 70 91
0050:  8e c3 9e cc a1 cf 38 9e f0 ae 1c 65 04 da 18 00
0060:  d1 c4 31
```

## W.5 The tensor job: a 2×3×4 int8 tile under `tariff_id = 2`

Operands sealed in the image: A (row-major 2×4) = `[-128, 127, 5, -3, 0, -1, 100, -100]`; B (row-major 4×3) = `[127, -128, 1, -1, 127, 2, 7, 0, -128, 3, -3, 9]`.

| pc | instruction | cycles charged | total |
|---:|---|---:|---:|
| 0x00 | `addi   x1, x0, 256` | 1 | 1 |
| 0x04 | `sys.cfg_tile      x1` | 1 | 2 |
| 0x08 | `addi   x2, x0, 288` | 1 | 3 |
| 0x0c | `addi   x3, x0, 320` | 1 | 4 |
| 0x10 | `sys.load_row_a    x2` | 2 | 6 |
| 0x14 | `addi   x2, x2, 16` | 1 | 7 |
| 0x18 | `bne    x2, x3, -8` | 1 | 8 |
| 0x10 | `sys.load_row_a    x2` | 2 | 10 |
| 0x14 | `addi   x2, x2, 16` | 1 | 11 |
| 0x18 | `bne    x2, x3, -8` | 1 | 12 |
| 0x1c | `addi   x2, x0, 320` | 1 | 13 |
| 0x20 | `addi   x3, x0, 368` | 1 | 14 |
| 0x24 | `sys.load_col_b    x2` | 2 | 16 |
| 0x28 | `addi   x2, x2, 16` | 1 | 17 |
| 0x2c | `bne    x2, x3, -8` | 1 | 18 |
| 0x24 | `sys.load_col_b    x2` | 2 | 20 |
| 0x28 | `addi   x2, x2, 16` | 1 | 21 |
| 0x2c | `bne    x2, x3, -8` | 1 | 22 |
| 0x24 | `sys.load_col_b    x2` | 2 | 24 |
| 0x28 | `addi   x2, x2, 16` | 1 | 25 |
| 0x2c | `bne    x2, x3, -8` | 1 | 26 |
| 0x30 | `addi   x4, x0, 4` | 1 | 27 |
| 0x34 | `sys.pulse_mac` | 2 | 29 |
| 0x38 | `addi   x4, x4, -1` | 1 | 30 |
| 0x3c | `bne    x4, x0, -8` | 1 | 31 |
| 0x34 | `sys.pulse_mac` | 2 | 33 |
| 0x38 | `addi   x4, x4, -1` | 1 | 34 |
| 0x3c | `bne    x4, x0, -8` | 1 | 35 |
| 0x34 | `sys.pulse_mac` | 2 | 37 |
| 0x38 | `addi   x4, x4, -1` | 1 | 38 |
| 0x3c | `bne    x4, x0, -8` | 1 | 39 |
| 0x34 | `sys.pulse_mac` | 2 | 41 |
| 0x38 | `addi   x4, x4, -1` | 1 | 42 |
| 0x3c | `bne    x4, x0, -8` | 1 | 43 |
| 0x40 | `addi   x2, x0, 272` | 1 | 44 |
| 0x44 | `sys.store_slice_c x2` | 3 | 47 |
| 0x48 | `addi   x5, x0, 388` | 1 | 48 |
| 0x4c | `addi   x6, x0, 24` | 1 | 49 |
| 0x50 | `bil.out_buf x5, x6` | 1 | 50 |
| 0x54 | `bil.weaken 1` | 1 | 51 |
| 0x58 | `ebreak` | 1 | 52 |

- Result tile C (row-major 2×3): `[-16357, 32522, -541, 401, 173, -13702]`
- `cycles`: 52
- `artifact_digest` (`BKART2`, tariff 2): `2fac26c167dd58cb6725aace1b06883a1e2021264be4cd833dcfb09c12df7352`
- The same result checked against the fail twin's expected tile: `Reject { reason: OutPredicateFailed }`



