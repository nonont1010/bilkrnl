# BilISA — XL_SYS (systolic tile / mem-compute)

**Status:** Draft (Phase 3)  
**ADR:** [ADR-0001 Accepted](../adr/0001-bilisa-rv-crucible.md) (session 2026-11-28)  
**Base ISA:** [`bilisa-rv32i.md`](bilisa-rv32i.md) · **Sibling:** [`xl-gfx.md`](xl-gfx.md)  
**Roadmap:** [`2a-bilisa-crucible.md`](../roadmap/2a-bilisa-crucible.md) Phase 3  
**Aliases:** SoftSystole, PulseArray (research naming only)

## Scope

**XL_SYS** is a BilISA **custom extension** for **discrete systolic pulses**: configure a tile, ingest operands along logical mem ports, fire multiply-accumulate (MAC) steps, drain accumulators, optionally synchronize, then retire. Dataflow is **TPU-*like*** (weight-stationary or output-stationary sketches) — **not** Google TPU IP, not a proprietary matrix-engine clone, and not an implicit host DMA engine.

Software (or chamber-loaded stubs) must **explicitly** issue ingest/drain ops; the tile does not autonomously memcpy host RAM.

## Custom encoding

Primary-opcode allocation: **custom-2** (`0x5B`) is XL_SYS and **custom-0**
is XL_GFX; **custom-1** (`0x2B`) is wholly unallocated and illegal in V1,
kept empty because it collides with the draft AME opcode rather than held for
near-term GFX overflow. **custom-3** is unallocated. See the frozen table in
[`bilisa-rv32i.md` §6](bilisa-rv32i.md#6-custom-opcode-reservation). Illegal or
unallocated encodings produce `IllegalOpcode`. Funct layouts are in
[Encoding (frozen sketch)](#encoding-frozen-sketch); V1 `BilVm` decodes only
the operations listed there.

## Pulse model

One **pulse** is one bounded step in the pipeline. Typical program shape:

```
cfg_tile → (load_row_a | load_col_b)* → pulse_mac* → (drain_acc | store_slice_c)* → sync_tile? → halt_tile
```

| Phase | Role |
|-------|------|
| **config** | Establish M×N×K, accum width, base pointers/strides for ports A/B/C |
| **ingest** | Move one logical row/column/slice into the array staging (no hidden DMA) |
| **MAC** | Advance systolic array one compute step; pulse count debited from cycle budget |
| **drain** | Export accumulators or partials to port C backing storage |

Max **pulses per run** and **per-pulse cycle cost** are chamber-budgeted (cap ratchet **down** only; same Crucible story as base BilISA).

## Logical memory ports

| Port | Direction | Typical operand | Notes |
|------|-----------|-----------------|-------|
| **A** | read | activations / left matrix rows | `load_row_a` |
| **B** | read | weights / right matrix cols | `load_col_b` |
| **C** | write | accumulators / output tile | `store_slice_c`, `drain_acc`, optional `atomic_add_c` |

- Single-writer discipline on **C** per pulse window unless `atomic_add_c` is explicitly enabled in caps.
- **Conflict** (double ingest to same staging slot, A/B/C alias violation, concurrent C writers) → **fault**.
- An access outside guest RAM, including address/stride overflow, faults
  `MemOob`.

## Tile state (architectural sketch)

| Field | Meaning |
|-------|---------|
| `M`, `N`, `K` | Tile outer/inner dims (`u16` in the V1 tile cfg) |
| `accum_w` | Accumulator bit width (e.g. 32b fixed-point or i32; float deferred) |
| `pulse_ctr` | MAC pulses executed since last `cfg_tile` / `zero_tile` |
| `sync_gen` | Barrier generation; `sync_tile` waits until all participants match |
| `a_base`, `b_base`, `c_base` | `u32` port base offsets in LE RAM (set via `cfg_tile` or load imm) |
| `halted` | Set by `halt_tile`; further SYS ops fault unless reconfigured |

State is **not** host-visible except via explicit drain/store and ratified `out`.

### V1 tile cfg (frozen)

`sys.cfg_tile` reads exactly 16 little-endian bytes from the guest address in
`rs1`:

| Offset | Type | Field | V1 constraint |
|--------|------|-------|---------------|
| 0 | `u16` | `M` | |
| 2 | `u16` | `N` | |
| 4 | `u16` | `K` | |
| 6 | `u16` | `accum_w_bits` | must be `32` |
| 8 | `u32` | `a_base` | guest RAM arena offset |
| 12 | `u32` | `reserved0` | reserved |

For the V1 scalar stub, `sys.pulse_mac` adds the little-endian `u32` at
`a_base` to one wrapping 32-bit accumulator. `sys.cfg_tile` resets the pulse
counter and zeroes the accumulator, starting a fresh accumulation epoch.
`sys.drain_acc` appends that accumulator as a little-endian `u32` to bounded
chamber output.

All XL_SYS configuration and descriptor pointers, including the `rs1`
configuration pointer and `a_base`, are XLEN-neutral **`u32` offsets into the
guest RAM arena**, never host pointers. Future descriptor-bearing SYS
operations retain this `u32` offset model even on a separate RV64 execution
path; only their register binding remains TBD.

## Capability gate (sketch)

`SysCompute` ⊆ chamber caps (name TBD; parallel to `GfxCompute` in XL_GFX):

- Max tile volume `M×N×K`, max pulses, max C write bytes per drain.
- Optional enable for `atomic_add_c`.
- Missing cap or budget exhaustion → fault before side effect.

**V1 rule (live in `BilVm`):** `sys.cfg_tile` and `sys.pulse_mac` require `caps >= Compute` (the base interpreter gate). `sys.drain_acc` appends to chamber `out` and therefore additionally requires `caps >= IoOutBounded`; with only `Compute` it faults `MissingCap` before touching `out` or the output budget. `Cap` discriminants are unchanged.

## Candidate ops

Names are stable **candidates**; bit patterns in [Encoding (frozen sketch)](#encoding-frozen-sketch) (SYS **custom-2** only).

| Op | Semantics |
|----|-----------|
| `sys.cfg_tile` | Load M,N,K, accum width, port bases/strides; resets pulse counter; clears sync waiter state for this tile id |
| `sys.load_row_a` | Ingest one logical A row (length K) into row staging for current pulse epoch |
| `sys.load_col_b` | Ingest one logical B column (length K) into column staging |
| `sys.pulse_mac` | Execute one MAC array pulse using staged A/B; increment `pulse_ctr`; debit pulse budget |
| `sys.drain_acc` | Serialize current accumulator tile (or slice) to C backing per layout in cfg |
| `sys.store_slice_c` | Write explicit sub-rectangle of C without full drain (strided store) |
| `sys.sync_tile` | Barrier: block until all tiles in sync group reach same generation |
| `sys.zero_tile` | Zero accumulators and pulse counter; retain cfg dims/bases |
| `sys.halt_tile` | Mark tile halted; legal retire before chamber dispose |
| `sys.atomic_add_c` | *(optional)* RMW add into C element; requires cap; conflicts with plain C write → fault |

## Encoding (frozen sketch)

**Format (R-type custom):** `funct7 | rs2 | rs1 | funct3 | rd | opcode` (same field packing as RV32I R-type; `opcode` = primary custom quadrant).

**V1 policy:** **custom-2** (`0x5B`) only. **`funct3 = 0b000`** for every candidate; ops differ only by **`funct7`**. SYS assigns `funct7 = 0b1000000 \| op_id` (high-bit pattern `0b1` at `funct7[6]`, `op_id` **1..10** in mnemonic table order in the low bits) so GFX/SYS funct spaces do not collide if mis-decoded. Unknown `funct7` at decode → **illegal instruction**.

**V1 decode status:** `sys.cfg_tile`, `sys.pulse_mac`, and `sys.drain_acc` are
live in `BilVm`; every other custom-2 `funct7` remains illegal. **custom-3**
(`0x7B`) is untouched and illegal.

| Mnemonic | opcode hex | funct3 | funct7 | notes |
|----------|------------|--------|--------|-------|
| `sys.cfg_tile` | `0x5B` | `0b000` | `0b1000001` | `rs1` = V1 tile cfg `u32` arena offset; `rs2`/`rd` unused |
| `sys.load_row_a` | `0x5B` | `0b000` | `0b1000010` | descriptor operands are `u32` arena offsets; register binding TBD |
| `sys.load_col_b` | `0x5B` | `0b000` | `0b1000011` | descriptor operands are `u32` arena offsets; register binding TBD |
| `sys.pulse_mac` | `0x5B` | `0b000` | `0b1000100` | V1 scalar MAC; `rs1`/`rs2`/`rd` unused |
| `sys.drain_acc` | `0x5B` | `0b000` | `0b1000101` | append LE `u32` accumulator to bounded `out` |
| `sys.store_slice_c` | `0x5B` | `0b000` | `0b1000110` | descriptor operands are `u32` arena offsets; register binding TBD |
| `sys.sync_tile` | `0x5B` | `0b000` | `0b1000111` | descriptor operands are `u32` arena offsets; register binding TBD |
| `sys.zero_tile` | `0x5B` | `0b000` | `0b1001000` | descriptor operands are `u32` arena offsets; register binding TBD |
| `sys.halt_tile` | `0x5B` | `0b000` | `0b1001001` | descriptor operands are `u32` arena offsets; register binding TBD |
| `sys.atomic_add_c` | `0x5B` | `0b000` | `0b1001010` | descriptor operands are `u32` arena offsets; register binding TBD |

## Faults

| Condition | Result |
|-----------|--------|
| Unconfigured tile (`cfg_tile` omitted) | fault |
| Port conflict / illegal C sharing | fault |
| Tile-cfg/operand access outside guest RAM or address/stride overflow | `MemOob` |
| Cap miss / pulse or cycle budget | fault |
| Op after `halt_tile` | fault |
| Illegal custom funct (wrong sub-space) | `IllegalOpcode` |

## Out predicates & path tag

Crucible ratify uses the same `OutPred` family as SoftISA (`bilkrnl-core`):

| Predicate | Use in XL_SYS fixtures |
|-----------|-------------------------|
| **Sha256Eq** | Default for **large** drained tensors / serialized tile `out` |
| **LenLe** | Smoke tests (bounded output size without full golden) |
| **ExactBytes** | Micro-demos (tiny fixed drain pattern) |

**Path identity:** V1 emits and accepts `PATH_TAG=bilisa` only.
`bilisa+xl_sys` and `bilisa+xl_gfx` are aspirational documentation labels for
possible future sealed paths, not live M0 path tags.

Trust order unchanged: **load → run → dispose → crucible_ratify → digest** (no trust-on-halt).

## Non-goals

- Google TPU (or any vendor) register-level compatibility or microarchitecture clone
- Implicit DMA, cache coherence, or OS driver model inside SYS ops
- RV64, floating-point tile, sparsity accelerators, or autotuning schedulers
- In-tree FPGA / silicon for XL_SYS day one

## Open items (Phase 3)

- **Frozen:** primary custom-opcode quadrants ([`bilisa-rv32i.md` §6](bilisa-rv32i.md#6-custom-opcode-reservation)), V1 **`funct3`/`funct7`** rows, the 16-byte V1 tile cfg used by `cfg_tile`/`pulse_mac`/`drain_acc`, and the `u32` arena-offset pointer model. **Still TBD:** port ingest immediates and rs1/rs2/rd binding for ops outside this scalar stub.

## See also

- [ADR-0001](../adr/0001-bilisa-rv-crucible.md) — BilISA + XL_GFX / XL_SYS decision
- [`bilisa-rv32i.md`](bilisa-rv32i.md) — RV32I subset + custom-opcode reservation table
- [`xl-gfx.md`](xl-gfx.md) — graphics/math sibling extension
- [`2a-bilisa-crucible.md`](../roadmap/2a-bilisa-crucible.md) — Phase 3–5 crucible fixtures