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

All `sys.*` ops live only in the RISC-V **custom** opcode spaces allocated in [`bilisa-rv32i.md`](bilisa-rv32i.md) — **separate sub-space from `XL_GFX`** (e.g. dedicated `custom-2` lane or `funct7` owner `SYS`; GFX owns a disjoint row). Illegal or unallocated encodings → `IllegalInstruction`. Funct/imm layouts are **TBD** at encode time; this doc fixes **semantics** only.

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
- **OOB** relative to configured bases/lengths → fault (same class as SoftISA page high-water, chamber-defined detail).

## Tile state (architectural sketch)

| Field | Meaning |
|-------|---------|
| `M`, `N`, `K` | Tile outer/inner dims (u16/u32 sketch; exact widths TBD) |
| `accum_w` | Accumulator bit width (e.g. 32b fixed-point or i32; float deferred) |
| `pulse_ctr` | MAC pulses executed since last `cfg_tile` / `zero_tile` |
| `sync_gen` | Barrier generation; `sync_tile` waits until all participants match |
| `a_base`, `b_base`, `c_base` | Port base addresses in LE RAM (set via `cfg_tile` or load imm) |
| `halted` | Set by `halt_tile`; further SYS ops fault unless reconfigured |

State is **not** host-visible except via explicit drain/store and ratified `out`.

## Capability gate (sketch)

`SysCompute` ⊆ chamber caps (name TBD; parallel to `GfxCompute` in XL_GFX):

- Max tile volume `M×N×K`, max pulses, max C write bytes per drain.
- Optional enable for `atomic_add_c`.
- Missing cap or budget exhaustion → fault before side effect.

## Candidate ops

Names are stable **candidates**; encodings allocated in SYS custom sub-space only.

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

## Faults

| Condition | Result |
|-----------|--------|
| Unconfigured tile (`cfg_tile` omitted) | fault |
| Port conflict / illegal C sharing | fault |
| A/B/C OOB or stride overflow | fault |
| Cap miss / pulse or cycle budget | fault |
| Op after `halt_tile` | fault |
| Illegal custom funct (wrong sub-space) | `IllegalInstruction` |

## Out predicates & path tag

Crucible ratify uses the same `OutPred` family as SoftISA (`bilkrnl-core`):

| Predicate | Use in XL_SYS fixtures |
|-----------|-------------------------|
| **Sha256Eq** | Default for **large** drained tensors / serialized tile `out` |
| **LenLe** | Smoke tests (bounded output size without full golden) |
| **ExactBytes** | Micro-demos (tiny fixed drain pattern) |

**Path tag:** `bilisa+xl_sys` on artifact/job metadata (distinct from `softisa` and `bilisa+xl_gfx`) so dual-path digests do not collide.

Trust order unchanged: **load → run → dispose → crucible_ratify → digest** (no trust-on-halt).

## Non-goals

- Google TPU (or any vendor) register-level compatibility or microarchitecture clone
- Implicit DMA, cache coherence, or OS driver model inside SYS ops
- RV64, floating-point tile, sparsity accelerators, or autotuning schedulers
- In-tree FPGA / silicon for XL_SYS day one
- Normative encoding bitfields before Phase 4 interpreter stub

## See also

- [ADR-0001](../adr/0001-bilisa-rv-crucible.md) — BilISA + XL_GFX / XL_SYS decision
- [`bilisa-rv32i.md`](bilisa-rv32i.md) — RV32I subset + custom-opcode reservation table
- [`xl-gfx.md`](xl-gfx.md) — graphics/math sibling extension
- [`2a-bilisa-crucible.md`](../roadmap/2a-bilisa-crucible.md) — Phase 3–5 crucible fixtures