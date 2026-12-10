# Crucible Architecture Fit and High-Performance Design

**Date:** 2026-12-08  
**Related:** [ADR-0001](../adr/0001-bilisa-rv-crucible.md) · [ADR-0002](../adr/0002-architectural-time-tariff.md) · [`xl-sys.md`](../isa/xl-sys.md) · [`xl-gfx.md`](../isa/xl-gfx.md) · [2026-11-30 ISA & µarch synthesis](2026-11-30-bilisa-crucible-isa-microarch.md)

## Summary

The Crucible ("zero-trust blast chamber": load → bounded run → mandatory verified zeroize → ratify) is **not** a good model for a general-purpose desktop/OS CPU or a full Vulkan/SIMT GPU. It **is** an exceptionally strong model for **verifiable, high-throughput compute accelerators**—especially `XL_SYS` (systolic arrays) and deterministic `XL_GFX` (vector/shader-math engines) orchestrated by a lean scalar control core.

High performance and Crucible zero-trust guarantees are **not** mutually exclusive, because [ADR-0002](../adr/0002-architectural-time-tariff.md) separates architectural tariff time from physical wall-clock execution.

---

## 1. Verdict by Architecture

| Architecture | Fit for Crucible? | Rationale | Performance Ceiling |
| :--- | :--- | :--- | :--- |
| **General-Purpose 32-bit** (`RV32I` / `bilisa/2`) | **Strong for control/policy; Poor for OS/desktop** | No caches, no MMU/TLB, no BTB/speculation, 1 MiB base-and-bound SRAM. Ideal for sealed parsers, policy engines, crypto, and feeding XL engines. Poor for branch-heavy, pointer-chasing, multi-GB apps. | Moderate scalar IPC (1–2 issue in-order). Wins on predictability and zero Spectre surface, not SPECint. |
| **General-Purpose 64-bit** (`RV64I` / `bilisa64/draft`) | **Niche sibling only** (not default) | Crucible arenas are small (~1 MiB) and XL descriptors are intentionally XLEN-neutral `u32` offsets ([`xl-sys.md`](../isa/xl-sys.md), [`CapLattice.lean`](../../specs/lean/CapLattice.lean)). 64-bit doubles regfile/zeroize area unless workloads actually need 64-bit integer/crypto ALU ops or future >4 GiB arenas. Must stay isolated behind a distinct `isa_id` because identical opcodes differ in sign-extension/shifts. | Same scalar IPC as 32-bit; ~1.5–2× faster on 64-bit crypto/hashes, slower/larger on 32-bit control code. |
| **`XL_SYS`** (Systolic Tile / Matrix) | **Best possible fit (10/10)** | Mirrors Google TPU v1 (dropped caches, BTB, OoO, multithreading; delivered 92 TOPS from 65,536 MACs + software-managed SRAM). Wrapping integer MAC (`int8×int8→i32`) is associative & commutative, so **any** physical PE array size or banking layout yields bit-identical `BKART2` digests. | **Near-ASIC / TPU-class TOPS.** Scales linearly with PE count (`2×2` → `16×16` → `128×128`) with zero attestation penalty. |
| **`XL_GFX` (Deterministic Vector/Math)** | **Strong fit (8/10)** | Descriptor-driven `SoftWarp` / Saturn-style post-commit SIMD (`dot4`, `madd4`, `mat4`, `pack_rgba8`, tiled compute) fits Crucible cleanly **if** IEEE-754 binary32 semantics are strictly pinned (round-to-nearest-even, **no** FMA contraction, fixed reduction order, canonical NaN `0x7fc00000`). | **High** (wide post-commit SIMD/vector lanes fed from banked SRAM). |
| **Full `XL_GPU`** (Modern SIMT GPU / Vulkan) | **Poor fit (2/10)** | Persistent multi-GB VRAM framebuffers blow up zeroize latency; texture caches leak timing; warp-level unordered FP reductions (`vfredusum`) and cross-thread atomics break bit-reproducible digests; multi-tenant shader preemption breaks single-flight chamber isolation. | High raw FLOPS, but Crucible's dispose/determinism rules would cripple it—or GPU features would break Crucible's security guarantees. |

---

## 2. Why High Performance and Zero-Trust Don't Conflict

The architectural lever is **[ADR-0002](../adr/0002-architectural-time-tariff.md)**:

- Sealed `cycles` in `BKART2` is an **architectural tariff** (a pure function of retired instructions and descriptor shapes), **never** wall-clock time.
- Because wall-clock latency is decoupled from the sealed digest, **physical speedups (wide PE arrays, multi-bank SRAM, pipelining, faster zeroize) are free from a verification standpoint**, as long as architectural state and fault order remain identical.
- Formal proofs in the sibling `bil-softcpu-rtl` repository (`formal/lean/RtlOptProofs/XlArrayTiling.lean` and `XlBramTile.lean`) already establish this for `XL_SYS`: scaling the physical PE grid (`2×2`, `4×4`, or arbitrary `P_r × P_c`) and banking tile storage into DP16KD BRAM leaves the architectural accumulator matrix bit-for-bit invariant.

Conversely, bolting Crucible onto a commercial OoO RISC-V core (such as SiFive P550 or T-Head C910/C920) fights the threat model: those cores expose Spectre-class speculative leak paths, lack a standard speculation barrier, and RISC-V `Zkt` excludes loads, stores, and branches ([2026-11-30 synthesis](2026-11-30-bilisa-crucible-isa-microarch.md)). Eliminating speculation and putting silicon area into **post-commit dataflow engines** yields higher compute density and simpler formal proofs.

---

## 3. High-Performance Crucible Blueprint

To achieve high throughput while preserving every zero-trust blast-chamber invariant:

1. **Put 95% of OPS in post-commit deterministic engines**
   - Keep the scalar core lean (1- or 2-issue in-order, no BTB, no speculative memory reads, retire-time tariff accounting).
   - Follow the **Saturn / Gemmini pattern**: check capability gates, descriptor bounds, and cycle budgets *precisely at commit*, then dispatch bulk work into a non-faulting post-commit `XL_SYS` systolic array or wide `XL_GFX` vector unit.
   - For `XL_SYS`, exploit wrapping integer associativity (`int8×int8→i32`) for weight-stationary or output-stationary scaling.
   - For `XL_GFX`, freeze non-fused binary32 semantics (as [`xl-gfx.md`](../isa/xl-gfx.md) specifies for `gfx.madd4`) and a fixed reduction tree so multi-lane SIMD stays bit-exact across lane widths.

2. **Banked on-die SRAM + Base-and-Bound (No Caches, No MMU)**
   - Eliminates TLB shootdowns, page-table walks, and cache-timing side channels.
   - Banking SRAM/BRAM provides wide parallel bandwidth directly to `XL_SYS` and `XL_GFX` (as implemented behind `XL_BRAM=1` in `bil-softcpu-rtl/rtl/bil_bilisa_xl_bram.sv`).

3. **Engineer Dispose/Zeroize as a First-Class Throughput Path**
   In a high-throughput Crucible, **mandatory zeroize between runs—not compute—becomes the bottleneck** if done sequentially (a single-port clear of 1 MiB at 100 MHz takes ~1.3 ms). Four techniques remove that wall:
   - **Bank-parallel clear:** Clearing 8 or 16 SRAM banks simultaneously cuts 1 MiB zeroize by 8–16× (~80–160 µs at 100 MHz).
   - **Dirty-page bitmap:** Track written pages in hardware during `RUNNING`; only zeroize dirty pages (plus all registers/XL tiles) while preserving the proven-zero invariant on clean pages.
   - **Dual-chamber ping-pong:** Run Guest `N+1` in **Chamber B** while **Chamber A** completes `ZEROIZING → ZERO_VERIFIED → RATIFY`. Each chamber remains strictly single-flight and physically isolated while host utilization approaches 100%.
   - **ASIC-scale zeroize:** RowClone-style in-array zeroing (~6× faster, ~41× lower energy) and, if caches or predictors are ever added in a larger ASIC profile, hardware microarchitectural reset (**MICRORESET**, ~0.7% overhead on CVA6, or **`fence.t.s`**, ~1.0% overhead on OpenC910) wired directly into `ZERO_VERIFIED`.

4. **Streaming Attestation (Zero-Tail-Latency SHA-256)**
   - Feed `bil_sha256` in parallel with image load (`code_digest`) and `bil.out`/`bil.out_buf` writes (`out_digest`) so cryptographic sealing finishes as the chamber halts rather than adding a post-run pass.

5. **Keep `RV64` Strictly Opt-In (`isa_id`)**
   - Default to `RV32I` + `XL_SYS` + `XL_GFX` for compact control plane + high compute density.
   - Offer `bilisa64` only when workloads require 64-bit integer arithmetic (e.g., Ed25519/SHA-512/bigint) or a larger arena tier, tagged distinctly in `BKART2` so digests never alias ([ADR-0001](../adr/0001-bilisa-rv-crucible.md)).

---

## 4. Workload Sweet Spot vs. Anti-Patterns

- **Dominates (high arithmetic intensity per byte of state/I/O):**
  - Verifiable ML / quantized matrix inference (`XL_SYS`)
  - Deterministic physics, simulation, DSP, and tile-based shader/render kernels (`XL_GFX`)
  - Zero-trust untrusted-input parsers, document/media decoders, policy evaluators, and cryptographic transforms (`RV32I` / `RV64I`)
- **Wrong tool for the job (low arithmetic intensity, huge persistent state, heavy branching):**
  - General-purpose multi-tenant OS / browser / database server workloads
  - Interactive Vulkan/DirectX rasterization pipelines with multi-GB persistent VRAM textures and unordered SIMT atomics
