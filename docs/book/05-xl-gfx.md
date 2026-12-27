# `XL_GFX`: Pinned Binary32 Vector and Pixel Math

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
