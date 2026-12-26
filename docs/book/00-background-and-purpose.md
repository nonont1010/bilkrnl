# Background and Purpose: The *bilkrnl* and Crucible Technical Monograph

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
