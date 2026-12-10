# BilISA / Crucible Micro-Architecture Specification

**Status:** Living Architecture Reference · **Date:** 2026-12-08  
**Related:** [ADR-0001](../adr/0001-bilisa-rv-crucible.md) · [ADR-0002](../adr/0002-architectural-time-tariff.md) · [`bilisa-rv32i.md`](bilisa-rv32i.md) · [`xl-sys.md`](xl-sys.md) · [`xl-gfx.md`](xl-gfx.md) · [Graphics Gallery](BILISA-GRAPHICS.md) · [Visual Simulator](../crucible-simulator.html) · [ML Scaling & Security Critique](../research/2026-12-08-crucible-ml-scaling-and-security-critique.md)

---

## 1. Architectural Design Principles

The Crucible micro-architecture is designed around four non-negotiable hardware invariants that distinguish it from general-purpose speculative CPUs and conventional GPUs:

1. **Architectural Time ≠ Wall-Clock Time ([ADR-0002](../adr/0002-architectural-time-tariff.md)):** The `cycles` field sealed into every `BKART2` attestation digest is a pure **architectural tariff** determined solely by the retired instruction stream and visible descriptor shapes. Physical speedups—scalar pipelining, banked BRAM/SRAM, wide systolic PE grids, SIMD lane scaling, and bank-parallel zeroize—reduce wall-clock latency without ever changing `cycles`, `out`, or digests.
2. **Zero Speculation Inside the Chamber:** No branch target buffer (BTB), no branch predictor, no out-of-order (OoO) execution, no data/instruction cache, and no MMU/TLB. Guest code executes strictly in-order over a flat, base-and-bound on-die SRAM arena, eliminating Spectre, Meltdown, MDS, and cache-timing covert channels inside the guest chamber.
3. **Post-Commit Deterministic Compute Engines:** Bulk arithmetic throughput lives in post-commit dataflow engines (`XL_SYS` integer systolic arrays and `XL_GFX` pinned-FP SIMD units). All capability gates (`CapLattice`), descriptor bounds (`MemOob`), and tariff charges resolve *before* commit so bulk execution never faults mid-flight.
4. **Hardware-Enforced Dispose-Before-Ratify & Timing-Non-Interfering Scrub:** A chamber cannot ratify its `BKART2` digest or accept a new tenant until `RESET_ZEROIZE` clears **both** architectural state (guest SRAM, registers, XL tiles, output FIFO) **and** micro-architectural latches (`ifEx`, `exWb`, `loadStall`) inside a constant-duration scrub window and asserts `ZERO_VERIFIED`.

---

## 2. Phase 3 Non-Speculative Pipelined Scalar Core

![BilISA Phase 3 Pipelined Scalar Core Layout](../assets/examples/cpu-layout-pipelined-core.svg)
*(PNG raster: [`cpu-layout-pipelined-core.png`](../assets/examples/cpu-layout-pipelined-core.png) · Source: [`docs/diagrams/cpu_layouts.py`](../diagrams/cpu_layouts.py))*

### 2.1 Pipeline Stages & Forwarding

To improve scalar CPI from ~2.2 (baseline multi-cycle FSM in `bil-softcpu-rtl/rtl/bil_bilisa_core.sv`) toward **~1.05** without introducing speculation:

- **Stage 1 — `IF` (Non-Speculative Fetch):**
  - Presents `fetchPc` to a dedicated synchronous-read Guest Code BRAM port (`if_addr_o` / `if_data_i`).
  - Sequential prefetch (`ifEx.pc + 1`) has zero cache/TLB side effects. No branch prediction or speculative data reads occur.
  - Stages `{ valid, pc }` in the non-committed `ifEx` latch.
- **Stage 2 — `EX / COMMIT` (Single Retire Boundary):**
  - **Strict Decode:** Every undefined encoding traps `F_ILLEGAL` (`8`); custom-1 (`0x2B`) is unallocated and always illegal.
  - **Forwarding (`fwdRead`):** Bypasses committed ALU results directly from `exWb` into `rs1`/`rs2` (1.0 CPI for back-to-back ALU operations; `x0` hardwired `0`).
  - **Load-Use Interlock (`loadStall`):** A synchronous-read `LW` whose destination `rd` is consumed by the immediately following instruction inserts a 1-cycle stall bubble. Stall bubbles **never** increment architectural tariff `cycles`.
  - **Retire-Time Accounting Unit (Sole Writer of `BKART2` State):** Enforces ADR-0002 normative check order on every non-stalled commit:
    1. Charge tariff (`cycles + 1`) and check `cycles >= maxCycles` (`Budget`)
    2. Check capability gate (`caps >= Compute` / `IoOutBounded` / `CapLattice` ratchet)
    3. Check code bounds (`pc >= codeLen` → `F_PC_OOB`)
    4. Decode & check data/descriptor bounds (`F_MEM_OOB`, `F_OUT_OVF`, `F_ILLEGAL`, `F_ENV_CALL`, `Halt`)
  - **Branch Resolution:** Resolved in `EX`. Not-taken branches continue seamlessly at 1.0 CPI; taken branches squash `ifEx.valid <= 0` and redirect `fetchPc <= target` (1-cycle refill bubble, zero speculation).
- **Stage 3 — `WB` & Register File:**
  - Commits `exWb = { valid, rd, val }` into the 32×32 register file (`x0` write-ignored) and feeds the `EX` bypass multiplexer.
  - On `RESET_ZEROIZE`, `ifEx`, `exWb`, and `loadStall` are synchronously cleared alongside `x1..x31` so no stale operands survive in forwarding paths across runs.

### 2.2 Formal Verification (Burch–Dill Refinement)

Formally proved in `bil-softcpu-rtl/formal/lean/RtlOptProofs/PipelinedCoreBurchDill.lean` (14 Lean 4 theorems, 0 `sorry`):

- `fwdRead_eq_applyWb`: EX-stage bypass read is bit-identical to post-WB architectural register read.
- `pipe_inv_preserved`: In-order PC alignment and precise halt/fault squash hold inductively on every clock.
- `burch_dill_commutes` & `burch_dill_trace`: For every clock tick and every arbitrary `n`-cycle trace, `flush (stepImplN prog n s) = specStepN prog (totalRetires prog n s) (flush s)` — proving bit-identical `pc`, `regs`, `mem`, `cycles`, `caps`, and `fault`.
- `zeroize_clears_pipeline_latches`: `resetZeroize` zeroes all pipeline latches, forwarding paths, registers, memory, and tariff counter.

---

## 3. Post-Commit Accelerator Micro-Architecture (`XL_SYS` & `XL_GFX`)

![Post-Commit XL_SYS and XL_GFX Compute Tile Layout](../assets/examples/cpu-layout-xl-compute-tile.svg)
*(PNG raster: [`cpu-layout-xl-compute-tile.png`](../assets/examples/cpu-layout-xl-compute-tile.png) · Source: [`docs/diagrams/cpu_layouts.py`](../diagrams/cpu_layouts.py))*

### 3.1 Pre-Commit Admission & Frozen 16-Byte Descriptor

Both `XL_SYS` (custom-2, `0x5B`) and `XL_GFX` (custom-0, `0x0B`) share one frozen 16-byte little-endian descriptor layout (`+0 base`, `+4 len_elems`, `+8 stride_bytes`, `+12 width_bytes`), read strictly in order as XLEN-neutral `u32` guest arena offsets. On `bilisa64`, any 64-bit register holding a descriptor offset `≥ 2^32` faults `MemOob` without truncation ([`CapLattice.lean`](../../specs/lean/CapLattice.lean), [`XlGfxPinnedFp.lean`](../../specs/lean/XlGfxPinnedFp.lean)).

### 3.2 `XL_SYS`: Banked BRAM + Weight-Stationary Systolic Array

Shipped in `bil-softcpu-rtl/rtl/bil_bilisa_xl_bram.sv` + `bil_bilisa_xl_array.sv` (wired into `bil_bilisa_core.sv` behind `XL_BRAM=1`):

- **Banked Tile Storage (DP16KD-Inferable):** Replaces ~24,576 register flip-flops at `16×16×64` with banked synchronous-read BRAMs:
  - **A Tile (`16×64` int8):** `PE_R` independent banks (`r % PE_R`), zero-aliasing injectivity proved (`aAddr_inj` in `XlBramTile.lean`).
  - **B Tile (`16×64` int8):** `PE_C` independent banks (`c % PE_C`), streaming weights in parallel every beat.
  - **Acc Tile (`16×16` i32):** `PE_R × PE_C` independent banks (`(r % PE_R, c % PE_C)`), executing a 2-phase read-modify-write (`ACC_RD` → MAC → `ACC_WR`).
- **Bit-Exact Scaling Across PE Grids:** Because wrapping 32-bit integer MAC (`int8 × int8 → i32`) is associative and commutative, scaling the physical PE array from `2×2` (FPGA) to `16×16` or `128×128` (ASIC) yields bit-identical accumulators and `BKART2` digests (`XlArrayTiling.lean`, `XlBramTile.lean`). For `K ≤ 64`, signed accumulators stay strictly bounded by `|acc| ≤ 64 × 128² = 1,048,576 < 2^20 ≪ 2^31` (zero overflow).

### 3.3 `XL_GFX`: Pinned IEEE-754 Binary32 SIMD Engine

Formally specified in [`specs/lean/XlGfxPinnedFp.lean`](../../specs/lean/XlGfxPinnedFp.lean) (19 theorems, 0 `sorry`):

- **Snapshot-Before-Store Aliasing Safety:** All four lanes of `srcA`, `srcB`, and old `dst` are snapshotted into lane buffers before any destination lane is written (`madd4_mem_aliasing_invariant`).
- **Pinned Arithmetic Semantics:** Round-to-nearest-even binary32 `fmul` followed by separate `fadd` (**no optional FMA contraction**), canonical quiet NaN (`0x7fc00000`), and a **fixed left-fold reduction tree** `(((p0 + p1) + p2) + p3)` for `dot4` and `mat4_mul`. A constructive counterexample (`unpinned_reduction_diverges`) proves why unpinned reductions (such as RVV `vfredusum`) break `BKART2` determinism.
- **SIMD Width Invariance:** Scalar (`W=1`), 2-lane, 4-lane, and arbitrary chunked `W`-lane implementations produce bit-identical `BitVec 32` outputs (`dot4_simdW_eq_scalar`, `madd4_simdW_eq_scalar`, `mat4MulVec4_simd_eq_scalar`, `mat4MulMat4_simd_eq_scalar`).

---

## 4. Memory Hierarchy, Streaming SHA-256, and Host Bus

- **Guest Arena:** Flat, base-and-bound on-die SRAM/BRAM (`≤ 256` pages / 1 MiB in V1; scalable per chamber tier on ASIC). Bounds enforcement is a single adder + comparator; high-water tracking is a single max-register.
- **Output FIFO:** 4-bank synchronous-read BRAM (`OutBufBanking.lean` proved via `bv_decide` and parametric bijection) gated by `IoOutBounded`.
- **Zero-`blk_q` Streaming SHA-256 (`bil_sha256.sv`):** Eliminates the 64-byte `blk_q[0:63]` staging register (saving 512 flip-flops + 64:4 byte mux, proved bit-exact in `Sha256ZeroBlk.lean`) by packing bytes directly into `win_q[0:15]` with circular rotation. Snoops `BEGIN_LOAD` (`code_digest`) and `out_we_o` (`out_digest`) concurrently with execution so attestation adds near-zero tail latency.
- **Async Poll/IRQ Host-Bus Bridge (`host_bus_zeroize.bil`, `BusIrqRefinement.lean`):** Non-blocking CSR interface rejecting spurious host commands while busy (`cmd_rejected`), guaranteeing `RatifyAfterZeroize`, `ZeroVerifiedImpliesClean`, and bounded `RESET_ZEROIZE` completion.

---

## 5. Dual-Chamber Ping-Pong & Micro-Chamber SoC Layout

![Dual-Chamber Ping-Pong and Micro-Chamber SoC Layout](../assets/examples/cpu-layout-dual-chamber-soc.svg)
*(PNG raster: [`cpu-layout-dual-chamber-soc.png`](../assets/examples/cpu-layout-dual-chamber-soc.png) · Source: [`docs/diagrams/cpu_layouts.py`](../diagrams/cpu_layouts.py))*

### 5.1 Closing Two Critical Real-World Gaps

1. **Zeroize Throughput Wall + Dirty-Page Timing Side Channel:**
   - Chamber A and Chamber B own physically isolated SRAM arenas while sharing the stateless compute fabric under strict hardware mutual exclusion (`ComputeFabricMutex`: `!(Run_A && Run_B)`). While Chamber A scrubs, Chamber B runs on the compute fabric.
   - **Constant-Window Padded Scrub:** Naive variable-time dirty-page scrubbing leaks secret-dependent working-set size (`dirty_pages`). Both scrub FSMs enforce `pad_rem >= dirty` so every dispose runs to a fixed window independent of `dirty_pages`, proved timing-non-interfering by Z3 (`padded_scrub_noninterfering`) and model-checked for liveness (`ZeroizeCompletesA/B`, 247 states, 0 deadlocks in [`dual_chamber_pingpong.bil`](../../specs/bil/dual_chamber_pingpong.bil)).
2. **Speculative GP Host CPU Gap:**
   - Crucible isolates the guest chamber, not an untrusted speculative x86/ARM host running parsers, tokenizers, or auth checks.
   - A dedicated **64 KiB non-speculative RV32I/RV64I Micro-Chamber tier** (bank-parallel scrub `< 0.5 µs` at 1 GHz) absorbs security-critical non-math operations and terminates end-to-end AEAD encryption inside the trust boundary so the speculative host only routes opaque ciphertext and CSR schedules.

---

## 6. Reticle-Scale Silicon Scaling (`K=8` Rotating SRAM Pool)

![Scaled 400 mm2 5nm K=8 Rotating Pool Silicon Die Floorplan](../assets/examples/cpu-layout-reticle-die.svg)
*(PNG raster: [`cpu-layout-reticle-die.png`](../assets/examples/cpu-layout-reticle-die.png) · Source: [`docs/diagrams/cpu_layouts.py`](../diagrams/cpu_layouts.py))*

As analyzed in [`2026-12-08-crucible-ml-scaling-and-security-critique.md`](../research/2026-12-08-crucible-ml-scaling-and-security-critique.md), naive 2× dual-chamber duplication imposes a 50% on-die SRAM area tax. Scaling to datacenter/reticle silicon (400–800 mm²) requires three structural refinements:

1. **`K`-Bank Rotating Ephemeral Pool (`K = 4..16`):** Partition dynamic guest SRAM into `K` physically isolated bank groups behind a `K`-way crossbar (~4% area). `K - 1` bank groups actively serve chambers while 1 bank group runs constant-window bank-parallel scrub (`rotating_pool_active_banks` in `dual_chamber_pingpong.bil`), dropping the scrub area tax from **50%** (`K=2`) to **12.5%** (`K=8`, yielding 140 / 160 MiB usable SRAM on a 400 mm² 5 nm die with 512 peak INT8 TOPS across 16 `128×128` `XL_SYS` tiles).
2. **Signed Read-Only Weight Partition (30–50% of SRAM):** Model weights and static high-dimensional projection matrices are loaded and SHA-256 verified once at boot, exposed strictly read-only to chambers, and **never** duplicated or zeroized between tenants.
3. **Explicit Off-Chip HBM3e AEAD TCB Boundary:** Pure on-die Crucible chambers dominate LLM prefill, batched GEMM, LoRA, dense high-dimensional math, and untrusted control/parsing. Frontier LLM training (12–16 B/param Adam optimizer states) and multi-GB autoregressive KV caches exceed on-die SRAM and must use **epoch/session-scoped chambers with inline AEAD-encrypted HBM3e checkpoints**, explicitly acknowledging the widened off-chip TCB.

---

## 7. Formal Verification & RTL Traceability Matrix

| Micro-Architectural Block | RTL / Implementation | `bil` Spec (Z3 + Model Check) | Lean 4 Formal Proof (0 `sorry`) |
| :--- | :--- | :--- | :--- |
| **Phase 3 Pipelined Scalar Core** | `bil-softcpu-rtl/rtl/bil_bilisa_core.sv` (Phase 3 target) | `specs/bil/softisa_step.bil` | `RtlOptProofs/PipelinedCoreBurchDill.lean` (14 theorems) |
| **`XL_SYS` Banked BRAM + Systolic Array** | `rtl/bil_bilisa_xl_bram.sv` + `rtl/bil_bilisa_xl_array.sv` (`XL_BRAM=1`) | — | `RtlOptProofs/XlArrayTiling.lean` (14) + `XlBramTile.lean` (9) |
| **`XL_GFX` Pinned-FP SIMD** | `bilkrnl-core` V1 oracle (`xl-gfx.md`) | — | `specs/lean/XlGfxPinnedFp.lean` (19 theorems) |
| **Streaming SHA-256 (`blk_q`-free)** | `rtl/bil_sha256.sv` | — | `RtlOptProofs/Sha256ZeroBlk.lean` (9 theorems) |
| **4-Bank Output FIFO** | `rtl/bil_softcpu_top.sv` | — | `RtlOptProofs/OutBufBanking.lean` (5 theorems) |
| **Capability Ratchet & `bilisa64` Bounds** | `bilkrnl-core/src/cap.rs` | `specs/bil/cap_lattice.bil` (3/3 Z3, 36 states) | `specs/lean/CapLattice.lean` (19 theorems) |
| **Async Poll/IRQ Host-Bus & Dispose** | `rtl/bil_softcpu_top.sv` / `bil_bilisa_top.sv` | `specs/bil/host_bus_zeroize.bil` (5/5 Z3, 211 states) | `specs/lean/BusIrqRefinement.lean` (6 theorems) |
| **Dual-Chamber Ping-Pong & Constant-Window Scrub** | Target SoC / `K`-bank pool (`crucible-simulator.html`) | `specs/bil/dual_chamber_pingpong.bil` (4/4 Z3, 247 states) | `bil emit-lean` compatible |
