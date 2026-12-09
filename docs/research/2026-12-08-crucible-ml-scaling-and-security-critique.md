# Crucible ML/AI Scaling, Dual-Chamber Ping-Pong Tradeoffs, and Adversarial Security Critique

**Date:** 2026-12-08  
**Related:** [ADR-0001](../adr/0001-bilisa-rv-crucible.md) · [ADR-0002](../adr/0002-architectural-time-tariff.md) · [`dual_chamber_pingpong.bil`](../../specs/bil/dual_chamber_pingpong.bil) · [`XlGfxPinnedFp.lean`](../../specs/lean/XlGfxPinnedFp.lean) · [Interactive Visual Simulator](../crucible-simulator.html)

---

## 1. Executive Summary

Dual-chamber ping-pong hides mandatory Crucible zeroize latency behind peer execution, enabling near-100% compute-fabric utilization for bounded inference and dense linear-algebra workloads. **However, naive 2× chamber duplication and naive dirty-page zeroize both break down under critical scrutiny**:

1. **Silicon Area Wall:** Naive 2× ping-pong imposes a **100% SRAM area tax** on dies where SRAM already consumes 50–65% of silicon area. **Fix:** Share the compute fabric across a **`K`-bank rotating SRAM pool** (`(K-1)/K` active compute banks, `1/K` scrubbing bank — dropping area tax from `50%` at `K=2` to `12.5%` at `K=8`).
2. **Dirty-Page Zeroize Timing Side Channel:** Variable-time dirty-page scrubbing leaks secret-dependent memory footprint (`dirty_pages`) to the host or next tenant! **Fix:** Enforce a **constant-window padded scrub** (proved timing-non-interfering in [`dual_chamber_pingpong.bil`](../../specs/bil/dual_chamber_pingpong.bil)) or bank-parallel full-chamber clear hidden inside the peer's compute slot.
3. **AI Training & KV-Cache Wall:** Per-microbatch Crucible dispose **does not hold up** for large-scale LLM training (terabytes of persistent Adam optimizer state + all-reduce) or long-context autoregressive decode (huge persistent KV cache). **Fix:** Explicitly scope pure on-die Crucible chambers to **ephemeral verifiable compute tiles** (prefill, quantized GEMM, high-dim dense math, untrusted parsers); for training/KV-cache, separate **immutable signed weight storage** and **epoch-scoped AEAD-encrypted HBM checkpoints** — while honestly documenting the widened TCB.
4. **Speculative GP Host CPU Gap:** Crucible secures the guest blast chamber, **not** a speculative general-purpose host CPU (x86/ARM/OoO RISC-V) running the OS, scheduler, or non-math glue code. Mitigating that gap requires strict boundary design (minimal trusted host TCB, constant-time scalar guest code, remote attestation + E2E encrypted payloads, or running control glue inside a dedicated non-speculative Crucible control chamber).

---

## 2. Scaling Dual-Chamber Ping-Pong for ML, AI, and High-Dimensional Space

### 2.1 Silicon Real-Estate Math (3nm / 5nm / 7nm)

On modern AI accelerators (TPU, Groq TSP, Cerebras WSE, Graphcore IPU), **on-die SRAM dominates die area (50–65%)**, while dense INT8 systolic MAC arrays (`XL_SYS`) are remarkably compact (~10–20% of die area for tens of thousands of MACs):

| Die Class | Area | Process | Approx. On-Die SRAM Budget | Naive 2× Ping-Pong Usable SRAM | `K=8` Rotating Pool Usable SRAM (`7/8`) | Peak `XL_SYS` INT8 TOPS (1 GHz) |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| **Edge Crucible** | 100 mm² | 5 nm | ~32 MiB (~55 mm²) | 16 MiB (50% tax) | **28 MiB** (12.5% tax) | ~64 TOPS (`128×128` × 2 tiles) |
| **Datacenter Tile** | 400 mm² | 5 nm | ~160 MiB (~230 mm²) | 80 MiB (50% tax) | **140 MiB** (12.5% tax) | ~512 TOPS (`128×128` × 16 tiles) |
| **Reticle-Limit** | 800 mm² | 3 nm | ~480 MiB (~480 mm²) | 240 MiB (50% tax) | **420 MiB** (12.5% tax) | ~2,048 TOPS (`128×128` × 64 tiles) |

**Key architectural insight:** Never duplicate the `XL_SYS` systolic array or `XL_GFX` SIMD pipelines per chamber! Compute fabric is stateless once drained (a few kilobytes of accumulators/pipeline latches cleared in `< 10` clocks). Only **guest SRAM arenas** take meaningful time to scrub.

- **Naive 2× Dual-Chamber (`K=2`):** 1 chamber active, 1 chamber scrubbing → **50% of on-die SRAM is idle at all times**.
- **`K`-Bank Rotating SRAM Pool (`K = 4..16`):** Partition on-die SRAM into `K` physically isolated bank groups with hardware crossbars/muxes and per-group scrub FSMs. At any instant, **`K-1` bank groups** serve active chambers (or one wide multi-bank chamber) while **1 bank group** runs constant-window bank-parallel zeroize + `ZERO_VERIFIED`.
  - Area tax drops from `50%` (`K=2`) → `25%` (`K=4`) → `12.5%` (`K=8`) → `6.25%` (`K=16`).
  - Tradeoff: requires a `K`-way bank-to-fabric crossbar (adds ~2–5% wire/mux area and 1 pipeline stage of latency, completely hidden under ADR-0002).
  - Formally proved in [`dual_chamber_pingpong.bil`](../../specs/bil/dual_chamber_pingpong.bil) (`rotating_pool_active_banks`).

### 2.2 Workload-by-Workload Verdict (Where It Scales vs. Where It Breaks)

| Workload | Arithmetic Intensity | Fits Dual-Chamber / `K`-Bank Crucible? | Bottleneck / Failure Mode | Required Architectural Mitigation |
| :--- | :--- | :--- | :--- | :--- |
| **LLM Prefill / Batched GEMM Inference** | Very High (`> 100 OP/byte`) | **YES — Ideal fit** | Weight reload cost if weights are zeroized every run | Split **immutable signed weight banks** (hash-verified once at boot, read-only to chambers) from **ephemeral activation/scratchpad chambers** (scrubbed per tenant!). |
| **High-Dimensional Vector Space / Dense Linear Algebra** (cosine similarity, PCA, SVD, batched dot/mat4, embeddings projection) | High (`30–200 OP/byte`) | **YES — Strong fit** | Large static corpus/index reload; FP reduction non-determinism | Keep static corpus in signed read-only partition; use pinned-FP `XL_GFX` ([`XlGfxPinnedFp.lean`](../../specs/lean/XlGfxPinnedFp.lean)) for bit-exact vector reductions; integer `XL_SYS` for quantized embeddings. |
| **LLM Autoregressive Decode (Long-Context KV Cache)** | Very Low (`1–4 OP/byte`) | **PARTIAL / WEAK** | Memory-bandwidth bound; multi-GB persistent KV cache cannot be zeroized & reloaded per token! | **Do NOT dispose per token.** Scope chamber to a **session** (or store session KV cache in per-tenant AEAD-encrypted off-chip HBM, decrypting tiles on stream-in). |
| **Large-Scale AI Training (Backprop + Adam/SGD)** | High compute, **massive persistent state** | **NO (for naive per-step blast chamber)** | Adam requires 12–16 bytes/param persistent state + activations + cross-chip All-Reduce across thousands of steps. Disposing per microbatch destroys throughput! | **Does NOT hold up to scrutiny as a per-step blast chamber.** Training requires **epoch/checkpoint-scoped chambers** + encrypted HBM + authenticated gradient All-Reduce (widening TCB to HBM encryption & fabric). |
| **Graph ANN Search (HNSW) / Sparse Pointer-Chasing** | Low (`< 5 OP/byte`) | **POOR** | Branch-heavy, random pointer-chasing suffers on non-speculative scalar core; huge read-only index | Run coarse candidate search on host or specialized graph engine; use Crucible only for verifiable exact re-ranking (`XL_GFX`/`XL_SYS`) over top-`k` dense vectors. |

---

## 3. Security Balance Sheet: What Crucible Solves vs. What It Leaves Behind

### 3.1 What Crucible Genuinely Buys Us of High Value

1. **Deterministic Cross-Tenant Isolation Without OS/Hypervisor TCB:** Mandatory hardware `ZERO_VERIFIED` before `RATIFY` or re-allocation eliminates residual-memory, stale-register, stale-accumulator, and stale-pipeline-latch leaks across sequential tenants (`NoResidualStateA/B` in `dual_chamber_pingpong.bil`, `zeroize_clears_pipeline_latches` in `PipelinedCoreBurchDill.lean`).
2. **Elimination of Guest Speculative Side Channels:** Inside the chamber, there is no BTB, no OoO execution, no data cache, and no TLB — eliminating Spectre v1/v2/v4, Meltdown, MDS, and Flush+Reload **inside the guest execution engine**.
3. **Verifiable, Hardware-Independent Computation (`BKART2`):** Decoupling tariff `cycles` from wall-clock time (ADR-0002) and pinning integer/FP reduction trees lets a verifier reproduce the exact `code_digest ‖ out_digest ‖ cycles` across Rust, C, FPGA (`2×2`), and ASIC (`128×128`).
4. **Hard Resource & Capability Containment:** Forward-only capability ratchets (`CapLattice.lean`) and strict cycle/output/page bounds eliminate runaway compute DoS and arena escapes.

### 3.2 What Crucible Leaves Behind (Critical Risks in Speculative / GP Non-Math Operations)

Crucible is **not** a magic security blanket. Five serious threat classes remain outside the blast chamber:

1. **Speculative General-Purpose Host CPU (The Biggest Unprotected Surface):**
   - If an untrusted or multi-tenant x86/ARM/OoO RISC-V host runs the OS, scheduler, network stack, tokenization, JSON/HTTP parsing, or driver glue, **Spectre/Meltdown/BHI/MDS/Rowhammer on the host CPU can still steal plaintext inputs, outputs, and routing metadata before they ever enter—or after they leave—the Crucible!**
2. **Dirty-Page Zeroize Timing Side Channel (Subtle Chamber Bug!):**
   - Naive dirty-page zeroize speeds up scrubbing by skipping clean pages. **Fatal flaw:** if Guest A's secret determines whether it touches 4 pages vs. 200 pages, scrubbing duration directly leaks the secret's memory footprint to any observer (host timer or Chamber B dispatch jitter)!
3. **Non-Speculative Scalar Timing & Public `BKART2.cycles` Leakage:**
   - Even with zero speculation, secret-dependent branches in scalar RV32I code change both wall-clock runtime **and** the architectural tariff `cycles` hashed into `BKART2`! If `BKART2` is visible to an untrusted verifier or host, `cycles` itself becomes an exact instruction-count oracle for secret-dependent control flow.
4. **Host Equivocation, Replay, and Plaintext I/O:**
   - A compromised host controls the CSR bus (`BEGIN_LOAD`, inputs, `CMD_RUN`, reading `out`). Without cryptographic attestation + end-to-end encryption, the host can inspect plaintext data, feed forged inputs, replay stale runs, or censor results.
5. **Physical & Supply-Chain Channels:**
   - Power/EM differential analysis (DPA/EMA), PCIe traffic volume analysis, compiler bugs in the guest toolchain (`rustc`/`clang`), and silicon hardware trojans are outside ISA/RTL formal verification.

---

## 4. Adversarial "Nay-Sayer" Red-Team Review & Counter-Arguments

Below is a harsh, steel-manned critique from a skeptical systems/security architect, explicitly calling out **where the nay-sayer is RIGHT** and how our architecture must adapt rather than hand-wave.

| # | Nay-Sayer Critique | Does Our Naive Plan Hold Up? | Where the Critic Is Right (Honest Admission) | What Crucible Still Buys Us & Concrete Architectural Mitigation |
| :--- | :--- | :--- | :--- | :--- |
| **1** | *"Why build custom Crucible silicon when Intel TDX, AMD SEV-SNP, and NVIDIA H100 Confidential Computing already exist?"* | **Partially** — fails if pitched as a general-purpose cloud VM replacement. | TDX/SEV/H100-CC run unmodified Linux/PyTorch/CUDA at scale today. Crucible cannot replace general-purpose confidential VMs. | TDX/SEV/H100-CC have massive TCBs (microcode, firmware, GPU drivers, hypervisor interfaces), have suffered repeated microarchitectural/ciphertext/speculative CVEs, and do **not** provide deterministic bit-exact reproducible computation (`BKART2`). **Mitigation:** Position Crucible for **minimal-TCB verifiable compute, deterministic attested inference, and high-assurance untrusted-input sandboxing**—not Linux VM hosting. |
| **2** | *"Dual-chamber ping-pong wastes 50% of your most expensive silicon resource (on-die SRAM)!"* | **NO — Naive 2× duplication fails scrutiny.** | On a 400–800 mm² AI die, duplicating full arenas throws away 100–240 MiB of SRAM (~30% of the entire die!). | **Mitigation:** Replace naive 2× full-chamber duplication with a **shared compute fabric + `K`-bank rotating SRAM pool (`K=8` → 12.5% tax)** + **immutable signed read-only weight banks** (never duplicated or scrubbed between tenants!). |
| **3** | *"Dirty-page zeroize is a textbook timing side channel!"* | **NO — Naive variable-time dirty-page scrub fails scrutiny.** | Skipping clean pages makes dispose latency a direct function of the guest's secret-dependent working set (`dirty_pages`). | **Mitigation:** Enforce **constant-window padded scrub** (proved timing-non-interfering in `dual_chamber_pingpong.bil`) combined with **8–16× bank-parallel clear** (or hide variable dirty-page scrub inside a fixed-duration peer compute slot, never completing early externally). |
| **4** | *"AI training destroys your blast-chamber model — you can't zeroize terabytes of Adam state every step!"* | **NO — Per-microbatch Crucible training fails scrutiny.** | Training is inherently stateful across millions of steps and multi-node All-Reduce. Naive load→run→zeroize per batch is unusable for frontier training. | **Mitigation:** Be explicit: **pure on-die Crucible targets inference, fine-tuning adapters (LoRA), verifiable evals, and dense math tiles**. If training is ever supported, it must use **epoch-scoped chambers + AEAD-encrypted HBM + authenticated All-Reduce**, explicitly documenting the expanded TCB. |
| **5** | *"Your host CPU is still a Spectre-ridden x86/ARM chip! Securing only the math chamber is a Maginot Line."* | **Partially — true if sensitive non-math glue stays on an untrusted host.** | If tokenization, auth checks, prompt parsing, and post-processing run on a multi-tenant speculative host CPU, attackers will simply target the host instead of the Crucible. | **Mitigation (4-layer defense for GP non-math ops):** (a) Pull security-critical non-math ops (parsers, policy checks, crypto framing, tokenizers) **into a dedicated non-speculative RV32I/RV64I Crucible control chamber**; (b) encrypt payloads end-to-end (client ↔ chamber hardware key) so the speculative host only routes opaque ciphertext; (c) enforce strict IOMMU + core isolation + `fence.t.s`/MICRORESET on any host control core; (d) keep the host driver minimal and verifiable (ratify-before-release). |
| **6** | *"Disabling FMA contraction and pinning FP reduction order (`XL_GFX`) throws away 2× FLOPS and hurts numeric accuracy!"* | **Partially — real tradeoff for FP32.** | Non-fused `a*b + c` takes 2 rounding steps (vs 1 fused FMA) and fixed reduction trees slightly constrain compiler/SIMD reordering; hardware FMA units are ubiquitous. | **Mitigation:** Crucible's primary AI workhorse (`XL_SYS`) uses **exact wrapping integer MAC (`int8×int8→i32`)**, which loses **0% FLOPS** and scales freely across any PE grid! For `XL_GFX`, pinned binary32 still vectorizes cleanly across `W` SIMD lanes (`XlGfxPinnedFp.lean`), and a future `bilisa/3` profile can explicitly specify **mandatory fused FMA (`fma_rn`)** (never *optional* compiler contraction!) to reclaim 2× FP throughput without losing bit-exact reproducibility. |
| **7** | *"Mandatory zeroize kills P99 latency on tiny sub-millisecond requests."* | **True for single-chamber naive clear.** | A single-port sequential scrub of 1 MiB at 100 MHz takes ~1.3 ms — slower than a 50 µs inference or parser call! | **Mitigation:** (a) **Bank-parallel scrub** (16 banks @ 1 GHz scrubs 1 MiB in **~8 µs**, or 16 MiB in ~128 µs); (b) **Dual-chamber / `K`-bank ping-pong** hides scrub behind peer execution for throughput; (c) **Chamber size tiers** (e.g., 64 KiB micro-chambers for parsers/crypto clear in **< 0.5 µs** at 1 GHz vs. multi-MiB chambers for ML tiles!). |
| **8** | *"Proving Lean/bil models doesn't prevent RTL bugs, synthesis bugs, or compiler bugs."* | **True — model ≠ silicon.** | Formal models abstract away clock-domain crossings, physical electrical faults, synthesis tool bugs, and guest compiler bugs. | **Mitigation:** Layered verification defense-in-depth: `bil` protocol model-checking + Lean 4 Burch–Dill/tiling proofs + per-retire RTL↔C↔Rust lockstep parity (`bilisa-parity`) + equivalence checking (SymbiYosys/LEC) between RTL and netlist + reproducible guest toolchains pinned by `code_digest`. |

---

## 5. Actionable Architecture Decisions Coming Out of This Critique

To make the Crucible architecture hold up under hostile review:

1. **Adopt `K`-Bank Rotating SRAM Pools (`K=4..8`) + Read-Only Signed Weight Partitions** instead of naive 2× full-arena duplication.
2. **Mandate Constant-Window Scrubbing** (never expose variable dirty-page scrub duration externally) — now formally modeled in [`specs/bil/dual_chamber_pingpong.bil`](../../specs/bil/dual_chamber_pingpong.bil).
3. **Introduce Micro-Chamber Tiers** (64 KiB fast-turnaround non-speculative control/parser chambers alongside multi-MiB `XL_SYS`/`XL_GFX` compute chambers) so sensitive non-math operations don't stay exposed on a speculative host CPU.
4. **Support Constant-Time Scalar Profiles + Optional Padded Tariff Mode** for confidential workloads where `BKART2.cycles` must not leak secret-dependent branch counts.
5. **Define Explicit Mandatory-FMA (`gfx.fma4`) in a Future Profile (`bilisa/3`)** rather than allowing optional compiler contraction, reclaiming full FP throughput while preserving bit-exact `BKART2` digests.
6. **Stay Disciplined on Scope:** Do not over-claim pure per-step Crucible blast chambers for frontier LLM training or multi-GB Vulkan GPUs; document the exact boundary where authenticated encrypted HBM checkpoints begin.
