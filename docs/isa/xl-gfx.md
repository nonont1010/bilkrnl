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

Primary-opcode allocation: **custom-0** (`0x0B`) and **custom-1** (`0x2B`, GFX overflow) — frozen table in [`bilisa-rv32i.md` §6](bilisa-rv32i.md#6-custom-opcode-reservation); **custom-2** is XL_SYS, **custom-3** unallocated. Funct layouts: [Encoding (frozen sketch)](#encoding-frozen-sketch) below. Compatible, not ratified; **illegal** in RV32I V1 BilVm until XL decode lands.

---

## Capability gate

BilISA caps extend the SoftISA poset (weakest → strongest):

`None < Compute < GfxCompute < IoOutBounded` *(provisional names; exact ordinals TBD with RV32I doc)*

| Rule | Semantics |
|------|-----------|
| **Subset** | `GfxCompute` ⊆ chamber `required_caps_ceiling`; entry `initial_caps` must be ≤ ceiling. |
| **Step** | Every RV32I step still requires `Compute`. Each `gfx.*` op additionally requires `caps ≥ GfxCompute`. |
| **Ratchet** | Caps may only weaken downward (`CapPoset::weaken`); strengthen → **cap miss** fault. |
| **Budget** | Per-op and per-job `max_gfx_ops` / `max_gfx_bytes` (image header fields TBD) charge before execution; exceed → **budget** fault. |
| **Exit** | Successful crucible paths typically weaken past `GfxCompute` before `Halt`, same discipline as IO demos. |

---

## Operand model

All GFX state is **ordinary byte-addressable RAM** (Crucible linear map). No side-port MMIO in V1.

A **GFX descriptor** (fixed layout TBD, likely 16–32 B) names:

| Field | Role |
|-------|------|
| `base` | `u32` start address |
| `len_elems` | Element count (interpretation per op) |
| `stride` | Byte stride between logical elements (`0` = dense) |
| `width` | Bytes per element (`4` for `f32`/vec4, `16` for `mat4`, etc.) |

Operands are passed via GPR pairs (base reg + offset) or inline immediates pointing at descriptors in RAM. Loads/stores use the same OOB rules as RV32I loads; **descriptor + indexed access** that crosses `base + (len-1)*stride + width` → **OOB** fault.

Scalars may land in `f32` lanes (IEEE-754 binary32); packed rgba uses `u8`×4 in a `u32` word.

---

## Candidate ops (V1 sketch)

Mnemonics are stable **names**; bit patterns in [Encoding (frozen sketch)](#encoding-frozen-sketch).

| Mnemonic | Semantics |
|----------|-----------|
| `gfx.dot4` | Dot product of two vec4 buffers → scalar `f32` (per lane-set or broadcast policy TBD). |
| `gfx.madd4` | Fused `a*b+c` per lane on vec4 buffers (`dst[i] = a[i]*b[i]+c[i]`). |
| `gfx.lerp4` | Per-lane `lerp(a,b,t)` with shared or per-lane `t`. |
| `gfx.clamp4` | Per-lane clamp to `[lo, hi]` (immediate or buffer bounds). |
| `gfx.pack_rgba8` | Four `f32` lanes (0..1) → one `u32` rgba8 (saturate + round-nearest). |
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

**V1 policy:** All rows below use **custom-0** (`0x0B`). **`funct3 = 0b000`** for every candidate; ops differ only by **`funct7`**. GFX assigns `funct7 = 0b0000000 \| op_id` with `op_id` in the low 7 bits (contiguous **1..12** in mnemonic table order). Unknown `funct7` at decode → **illegal instruction**. **custom-3** (`0x7B`) is untouched ([`bilisa-rv32i.md` §6](bilisa-rv32i.md#6-custom-opcode-reservation)). Encodings remain **illegal** in RV32I V1 BilVm until XL decode is wired.

| Mnemonic | opcode hex | funct3 | funct7 | notes |
|----------|------------|--------|--------|-------|
| `gfx.dot4` | `0x0B` | `0b000` | `0b0000001` | rs1/rs2/rd = descriptor ptrs TBD |
| `gfx.madd4` | `0x0B` | `0b000` | `0b0000010` | rs1/rs2/rd = descriptor ptrs TBD |
| `gfx.lerp4` | `0x0B` | `0b000` | `0b0000011` | rs1/rs2/rd = descriptor ptrs TBD |
| `gfx.clamp4` | `0x0B` | `0b000` | `0b0000100` | rs1/rs2/rd = descriptor ptrs TBD |
| `gfx.pack_rgba8` | `0x0B` | `0b000` | `0b0000101` | rs1/rs2/rd = descriptor ptrs TBD |
| `gfx.unpack_rgba8` | `0x0B` | `0b000` | `0b0000110` | rs1/rs2/rd = descriptor ptrs TBD |
| `gfx.mat3_mul` | `0x0B` | `0b000` | `0b0000111` | rs1/rs2/rd = descriptor ptrs TBD |
| `gfx.mat4_mul` | `0x0B` | `0b000` | `0b0001000` | rs1/rs2/rd = descriptor ptrs TBD |
| `gfx.norm2_approx` | `0x0B` | `0b000` | `0b0001001` | rs1/rs2/rd = descriptor ptrs TBD |
| `gfx.transform_uv` | `0x0B` | `0b000` | `0b0001010` | rs1/rs2/rd = descriptor ptrs TBD |
| `gfx.fill_tile32` | `0x0B` | `0b000` | `0b0001011` | rs1/rs2/rd = descriptor ptrs TBD |
| `gfx.reducesum4` | `0x0B` | `0b000` | `0b0001100` | rs1/rs2/rd = descriptor ptrs TBD |

**custom-1 (`0x2B`) — V1:** Reserved for future GFX overflow. Every `funct7` / `funct3` combination on `0x2B` is **UNALLOCATED** and **illegal** in V1 (no funct table until a later phase).

---

## Step preamble (GFX)

Before a custom `gfx.*` insn executes (after RV32I fetch/decode):

1. Charge cycle(s) + GFX byte budget.
2. Require `caps ≥ GfxCompute` and `caps ≥ Compute`.
3. Decode funct; unknown/custom reserved slot → **illegal funct**.
4. Resolve descriptors; any touch outside RAM or tile bounds → **OOB**.
5. Execute; writeback only through declared strides.

---

## Faults

| Fault | When |
|-------|------|
| **OOB** | Address, stride walk, or tile rectangle escapes linear RAM / descriptor `len`. |
| **Cap miss** | Step or `gfx.*` without `Compute` / `GfxCompute`; illegal weaken. |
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

---

## Non-goals (this doc)

- Vulkan / OpenGL / EGL, command buffers, or real GPU scheduling.
- Texturing, blending, Z-test, or fixed-function raster beyond `fill_tile32` convenience.
- In-tree FPGA or RTL for XL_GFX day one (see [2a Phase 4–5](../roadmap/2a-bilisa-crucible.md)).
- Claiming RISC-V trademark, logo, or official extension IDs.

---

## Open items (Phase 2)

- **Frozen:** primary custom-opcode quadrants ([`bilisa-rv32i.md` §6](bilisa-rv32i.md#6-custom-opcode-reservation)) and V1 **`funct3`/`funct7`** rows in the sketch table above. **Still TBD:** GFX descriptor layout, rs1/rs2/rd usage, and immediate packing for each mnemonic.
- `GfxCompute` byte in BIL image header and poset proof vs chamber ceilings.
- Golden crucible fixture: minimal `dot4` + `pack_rgba8` → `Sha256Eq` (Phase 5).