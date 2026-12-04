# XL_GFX — graphics / math extension (BilISA)

**Status:** Draft (Phase 2) · **ADR:** [ADR-0001 Accepted](../adr/0001-bilisa-rv-crucible.md)  
**Base ISA:** [`bilisa-rv32i.md`](bilisa-rv32i.md) · **Sibling XL:** [`xl-sys.md`](xl-sys.md) · **Roadmap:** [`2a-bilisa-crucible.md`](../roadmap/2a-bilisa-crucible.md)

RISC-V–compatible **research BilISA** custom extension for vec/mat/pack math over chamber RAM. SoftWarp-class ops; not a GPU API, Vulkan surface, or driver stack.

---

## Scope

| In | Out |
|----|-----|
| `f32`/`u32` vec4, `mat3`/`mat4`, rgba8 pack/unpack, tile fill, reductions | Framebuffers in device memory, shaders, draw calls |
| Strided buffer operands (host-visible linear RAM) | Systolic pulses (see XL_SYS) |
| Cycle + byte budgets; crucible `out` digests | RV64GC, V extension, certified RISC-V claims |

Primary-opcode allocation: **custom-0** (`0x0B`) is XL_GFX; **custom-1**
(`0x2B`) is empty and reserved because it collides with the draft AME opcode;
**custom-2** is XL_SYS and **custom-3** is unallocated. See the frozen table in
[`bilisa-rv32i.md` §7](bilisa-rv32i.md#7-custom-opcode-reservation). Funct
layouts are in [Encoding (frozen sketch)](#encoding-frozen-sketch) below.
Compatible, not ratified; RV32I V1 BilVm decodes `gfx.pack_rgba8`, `gfx.dot4`,
and `gfx.madd4` on custom-0, while other GFX funct encodings and every custom-1
encoding remain **illegal**.

---

## Capability gate

The V1 stub requires `caps >= Compute`. It does not add or renumber capability
discriminants; `GfxCompute` remains a possible future documentation concept.
The normal BilVM cycle charge performed before dispatch is the only charge for
the V1 `gfx.pack_rgba8` stub.

---

## Operand model

All GFX state is **ordinary byte-addressable RAM** (Crucible linear map). No side-port MMIO in V1.

### V1 descriptor (frozen)

A GFX descriptor is exactly 16 bytes in little-endian field order:

| Offset | Type | Field | Semantics |
|--------|------|-------|-----------|
| 0 | `u32` | `base` | Start arena offset |
| 4 | `u32` | `len_elems` | Logical element count |
| 8 | `u32` | `stride_bytes` | Byte stride; `0` means dense (`width_bytes`) |
| 12 | `u32` | `width_bytes` | Bytes per element |

Every descriptor pointer and descriptor `base` is an XLEN-neutral **`u32`
offset into the guest RAM arena**, never a host pointer. This remains true for
any future RV64 execution path. `rs1` contains descriptor A's `u32` offset.
`rs2` contains descriptor B's offset when an operation uses it and is otherwise
unused. `rd` names a destination descriptor offset or, where specified, the
scalar result GPR.

**RV64 register binding (DRAFT, `bilisa64/draft`, 2026-12-04):** the register holding a descriptor offset is read as the full 64-bit value and is **not** truncated: a value `≥ 2^32` faults `MemOob` at its first access (no load is performed, exactly like `LW` from that address). A 32-bit scalar result written to a GPR is **sign-extended** (the `LW` / `*W` / `FMV.X.W` rule). Unsealed; see [`PARITY.md`](PARITY.md#xl-on-rv64-bilisa64draft).

V1 reads each descriptor as four 4-byte accesses at `D + 0`, `D + 4`, `D + 8`,
and `D + 12`, in that order. Checked-address overflow or any descriptor-field
access outside guest RAM faults with `MemOob`. A decoded descriptor must have
`len_elems >= 4` and `width_bytes == 4`; either failed check is also `MemOob`.
The effective stride is `stride_bytes`, except that zero means
`width_bytes` (therefore 4 in V1). The four lane addresses touched are exactly
`base + i * effective_stride` for `i = 0..3`; multiplication/addition overflow
or any 4-byte lane load/store outside guest RAM is `MemOob`.

For `gfx.dot4`, V1 reads both descriptors and their four lane words. For
`gfx.pack_rgba8`, it reads descriptor A and its four lane words. For
`gfx.madd4`, it reads descriptors A, B, and destination, then reads all four A,
B, and old destination (`c`) lane words. It computes and snapshots all four
results before storing the four destination lane words, so overlapping
source/destination ranges have the Rust-oracle behavior.

**M3 freeze — one XL descriptor shape.** This 16-byte, four-`u32` layout (`base`, `len_elems`, `stride_bytes`, `width_bytes`; offsets `0/4/8/12`, little-endian) is the **single frozen XL descriptor shape** shared with [XL_SYS operand descriptors](xl-sys.md#xl-operand-descriptor-frozen) (`bilisa/2` `tariff_id = 2`). Every field and every pointer is a `u32` **arena offset** (never a host pointer, XLEN-neutral). The GFX-specific checks above (`len_elems >= 4`, `width_bytes == 4`) are per-op constraints, not part of the shape: XL_SYS tile ops require `width_bytes = 1` (int8 ingest) or `4` (i32 store) and an exact `len_elems`. Field order, offsets and the read order (`+0, +4, +8, +12`) cannot change without a new path/`tariff_id`. XL_GFX has **no** `tariff_id = 2` surcharge: under both tariffs every `gfx.*` op costs the flat base cycle.

Scalars may land in `f32` lanes (IEEE-754 binary32); packed rgba uses `u8`×4 in a `u32` word.

---

## Candidate ops (V1 sketch)

Mnemonics are stable **names**; bit patterns in [Encoding (frozen sketch)](#encoding-frozen-sketch).

| Mnemonic | Semantics |
|----------|-----------|
| `gfx.dot4` | Dot product of two vec4 buffers → scalar `f32` (per lane-set or broadcast policy TBD). |
| `gfx.madd4` | Non-fused `a*b+c` per lane on vec4 buffers (`dst[i] = a[i]*b[i]+c[i]`): binary32 multiply rounded once, then binary32 add rounded again. |
| `gfx.lerp4` | Per-lane `lerp(a,b,t)` with shared or per-lane `t`. |
| `gfx.clamp4` | Per-lane clamp to `[lo, hi]` (immediate or buffer bounds). |
| `gfx.pack_rgba8` | Four `f32` lanes (0..1) from descriptor A → one `u32` rgba8 in `x[rd]` (saturate + round-nearest). |
| `gfx.unpack_rgba8` | One `u32` rgba8 → four normalized `f32` lanes in 0..1. |
| `gfx.mat3_mul` | 3×3 × vec3 or 3×3 × 3×3 multiply into strided destination. |
| `gfx.mat4_mul` | 4×4 × vec4 or 4×4 × 4×4 multiply into strided destination. |
| `gfx.norm2_approx` | Fast `length(vec2)` estimate (doc’d error bound in Phase 2+). |
| `gfx.transform_uv` | Apply 3×3 or 4×4 to `(u,v[,1])` homography-style; write transformed UVs. |
| `gfx.fill_tile32` | Fill a `w×h` tile of `u32` or vec4 from a constant (32-bit tile granularity). |
| `gfx.reducesum4` | Horizontal sum across vec4 lanes of each element → scalar buffer (prefix policy TBD). |

---

## Encoding (frozen sketch)

**Format (R-type custom):** `funct7 | rs2 | rs1 | funct3 | rd | opcode` (same field packing as RV32I R-type; `opcode` = primary custom quadrant).

**V1 policy:** All rows below use **custom-0** (`0x0B`). **`funct3 = 0b000`** for every candidate; ops differ only by **`funct7`**. GFX assigns `funct7 = 0b0000000 \| op_id` with `op_id` in the low 7 bits (contiguous **1..12** in mnemonic table order). RV32I V1 BilVm decodes `gfx.dot4` (`funct7 = 0b0000001`), `gfx.madd4` (`funct7 = 0b0000010`), and `gfx.pack_rgba8` (`funct7 = 0b0000101`); every other GFX `funct7` is an **illegal instruction**. **custom-3** (`0x7B`) is untouched ([`bilisa-rv32i.md` §7](bilisa-rv32i.md#7-custom-opcode-reservation)); custom-1 remains unallocated and illegal as specified below.

| Mnemonic | opcode hex | funct3 | funct7 | notes |
|----------|------------|--------|--------|-------|
| `gfx.dot4` | `0x0B` | `0b000` | `0b0000001` | `rs1` = descriptor A, `rs2` = descriptor B, `rd` = scalar result GPR |
| `gfx.madd4` | `0x0B` | `0b000` | `0b0000010` | `rs1` = descriptor A, `rs2` = descriptor B, `x[rd]` = destination descriptor `u32` arena offset |
| `gfx.lerp4` | `0x0B` | `0b000` | `0b0000011` | descriptor operands are `u32` arena offsets; register binding TBD |
| `gfx.clamp4` | `0x0B` | `0b000` | `0b0000100` | descriptor operands are `u32` arena offsets; register binding TBD |
| `gfx.pack_rgba8` | `0x0B` | `0b000` | `0b0000101` | `rs1` = descriptor A, `rs2` unused, `rd` = result GPR |
| `gfx.unpack_rgba8` | `0x0B` | `0b000` | `0b0000110` | descriptor operands are `u32` arena offsets; register binding TBD |
| `gfx.mat3_mul` | `0x0B` | `0b000` | `0b0000111` | descriptor operands are `u32` arena offsets; register binding TBD |
| `gfx.mat4_mul` | `0x0B` | `0b000` | `0b0001000` | descriptor operands are `u32` arena offsets; register binding TBD |
| `gfx.norm2_approx` | `0x0B` | `0b000` | `0b0001001` | descriptor operands are `u32` arena offsets; register binding TBD |
| `gfx.transform_uv` | `0x0B` | `0b000` | `0b0001010` | descriptor operands are `u32` arena offsets; register binding TBD |
| `gfx.fill_tile32` | `0x0B` | `0b000` | `0b0001011` | descriptor operands are `u32` arena offsets; register binding TBD |
| `gfx.reducesum4` | `0x0B` | `0b000` | `0b0001100` | descriptor operands are `u32` arena offsets; register binding TBD |

**custom-1 (`0x2B`) — V1:** Every `funct7` / `funct3` combination is
**unallocated** and **illegal**. The entire primary opcode is kept empty as an
AME-collision reserve; it is not GFX overflow waiting for near-term allocation.
GFX growth remains on custom-0 `funct7` values (or a separately ratified future
allocation).

### Floating-point execution rule

**Pinned f32 (V1 oracle).** IEEE-754 binary32, round-to-nearest-even (RNE), **no
FP contraction**, lane accumulations and `gfx.dot4`/`gfx.madd4` loops folded **left
to right**. Any **f32 result** that is NaN is written as the RISC-V F canonical quiet
NaN bit pattern **`0x7fc00000`** (including `gfx.dot4` scalar in `x[rd]` and each
`gfx.madd4` destination lane). Non-NaN results use their IEEE bit patterns unchanged.
`gfx.pack_rgba8` converts lanes to `u8`; it does not emit f32 NaNs in `x[rd]`.

V1 `gfx.madd4` follows the Rust oracle's separate `f32` operations: compute
`p = round_binary32_RNE(a * b)`, then
`result = round_binary32_RNE(p + c)`. It is **not fused**. Implementations and
future ports must use round-to-nearest, ties-to-even (RNE) and must disable
FP contraction for this operation; an FMA is not conforming even when it is
otherwise available. Second bodies (C, RTL) must apply the same canonical-NaN rule
on f32 writeback (`-ffp-contract=off` or equivalent).

---

## Step preamble (GFX)

Before a custom `gfx.*` insn executes (after RV32I fetch/decode):

1. Charge one normal BilVM cycle (no separate GFX byte charge in the V1 stub).
2. Require `caps ≥ Compute`.
3. Decode funct; unknown/custom reserved slot → **illegal funct**.
4. Resolve descriptors; any invalid descriptor or out-of-RAM touch faults
   `MemOob` under the exact rules above.
5. Execute; writeback only through declared strides.

---

## Faults

| Fault | When |
|-------|------|
| **`MemOob`** | Descriptor field or four-lane access is out of guest RAM, address arithmetic overflows, `len_elems < 4`, or `width_bytes != 4`. |
| **Cap miss** | Step or `gfx.*` without `Compute`; illegal weaken. |
| **Budget** | `max_cycles`, `max_gfx_ops`, or `max_gfx_bytes` exceeded. |
| **Illegal funct** | Unallocated custom encoding or reserved funct3/funct7 combo. |

Maps to crucible exit tag **Fault** with a BilISA-specific subcode (table TBD alongside RV32I fault enum).

---

## Out predicates (crucible ratify)

| Predicate | Use |
|-----------|-----|
| **`Sha256Eq`** | **Default** for tensor / image `out` (full buffer digest). |
| **`ExactBytes`** | Tiny fixed demos (e.g. single `u32` rgba or 16 B mat snippet). |
| **`LenLe`** | Bounded-output demos (`out.len ≤ N`) without pinning every byte. |

Host must not see `out` during execution; predicates compare only after dispose.

**Path identity:** V1 emits and accepts `PATH_TAG=bilisa` only.
`bilisa+xl_gfx` is an aspirational documentation label for a possible future
sealed path, not a live M0 path tag.

---

## Non-goals (this doc)

- Vulkan / OpenGL / EGL, command buffers, or real GPU scheduling.
- Texturing, blending, Z-test, or fixed-function raster beyond `fill_tile32` convenience.
- In-tree FPGA or RTL for XL_GFX day one (see [2a Phase 4–5](../roadmap/2a-bilisa-crucible.md)).
- Claiming RISC-V trademark, logo, or official extension IDs.

---

## Open items (Phase 2)

- **Frozen:** primary custom-opcode quadrants ([`bilisa-rv32i.md` §7](bilisa-rv32i.md#7-custom-opcode-reservation)), V1 **`funct3`/`funct7`** rows, the 16-byte descriptor layout and `u32` arena-offset pointer model above (M3: shared with XL_SYS, see "one XL descriptor shape"). Register binding is frozen for the three live `gfx.*` operations; candidate-only operations remain TBD.
- `GfxCompute` byte in BIL image header and poset proof vs chamber ceilings.
- Golden crucible fixture: minimal `dot4` + `pack_rgba8` landed as `bilisa_dotpack` (`ExactBytes("")`, pinned `artifact_digest`; see [`PARITY.md`](PARITY.md#fixture-dotpack)). `Sha256Eq` over crucible `out` deferred until a GFX→`out` path exists without XL_SYS `drain_acc`.