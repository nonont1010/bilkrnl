# BilISA — XL_SYS (systolic tile / mem-compute)

**Status:** Draft (Phase 3) · **M3 frozen:** int8 tile v2 + pulse tariff under `bilisa/2` `tariff_id = 2` ([below](#m3--int8-tile-v2-bilisa2-tariff_id--2))  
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
[`bilisa-rv32i.md` §7](bilisa-rv32i.md#7-custom-opcode-reservation). Illegal or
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
path.

**RV64 register binding (DRAFT, `bilisa64/draft`, 2026-12-04):** the register holding a descriptor offset is read as the full 64-bit value and is **not** truncated: a value `≥ 2^32` faults `MemOob` at its first access (no load is performed, exactly like `LW` from that address). Unsealed; see [`PARITY.md`](PARITY.md#xl-on-rv64-bilisa64draft). On RV64 the int8 tile v2 runs only under `tariff_id = 2` with the sealed surcharges; under the flat tariff `custom-2` is `IllegalInsn` (no V1 scalar stub). The `0xD002` draft profile below runs on RV64 too (`BilVm64::new_xl_draft`; C `bil_bilisa64_init_tariff(.., BILISA64_TARIFF_XL_DRAFT)`), with the same rule for the `atomic_add_c` descriptor register.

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
(`0x7B`) is untouched and illegal. **`bilisa/2` `tariff_id = 2` (M3)** additionally
decodes `sys.load_row_a`, `sys.load_col_b` and `sys.store_slice_c` and re-defines
`cfg_tile` / `pulse_mac` / `drain_acc` — see [M3](#m3--int8-tile-v2-bilisa2-tariff_id--2).

| Mnemonic | opcode hex | funct3 | funct7 | notes |
|----------|------------|--------|--------|-------|
| `sys.cfg_tile` | `0x5B` | `0b000` | `0b1000001` | `rs1` = tile cfg `u32` arena offset (V1 scalar cfg, or tile v2 cfg under `tariff_id = 2`); `rs2`/`rd` unused |
| `sys.load_row_a` | `0x5B` | `0b000` | `0b1000010` | `tariff_id = 2`: `rs1` = operand descriptor `u32` arena offset (int8 row of A); `rs2`/`rd` unused; illegal under `tariff_id = 1` / V1 |
| `sys.load_col_b` | `0x5B` | `0b000` | `0b1000011` | `tariff_id = 2`: `rs1` = operand descriptor `u32` arena offset (int8 column of B); `rs2`/`rd` unused; illegal under `tariff_id = 1` / V1 |
| `sys.pulse_mac` | `0x5B` | `0b000` | `0b1000100` | V1 scalar MAC; `rs1`/`rs2`/`rd` unused |
| `sys.drain_acc` | `0x5B` | `0b000` | `0b1000101` | append LE `u32` accumulator to bounded `out` |
| `sys.store_slice_c` | `0x5B` | `0b000` | `0b1000110` | `tariff_id = 2`: `rs1` = operand descriptor `u32` arena offset (i32 destination for the whole `M×N` tile); `rs2`/`rd` unused; illegal under `tariff_id = 1` / V1 |
| `sys.sync_tile` | `0x5B` | `0b000` | `0b1000111` | descriptor operands are `u32` arena offsets; register binding TBD |
| `sys.zero_tile` | `0x5B` | `0b000` | `0b1001000` | descriptor operands are `u32` arena offsets; register binding TBD |
| `sys.halt_tile` | `0x5B` | `0b000` | `0b1001001` | descriptor operands are `u32` arena offsets; register binding TBD |
| `sys.atomic_add_c` | `0x5B` | `0b000` | `0b1001010` | descriptor operands are `u32` arena offsets; register binding TBD |

## M3 — int8 tile v2 (`bilisa/2`, `tariff_id = 2`)

**Frozen in 3A M3.** Everything in this section is **normative for `bilisa/2` jobs sealed under `tariff_id = 2`** (BKART2 `tariff_id` field = `2`, see [`bilisa-rv32i.md` §8.3](bilisa-rv32i.md#83-tariff_id--2-xl-pulse-profile-m3)). The V1 scalar stub above (`cfg_tile` 16-byte cfg + `pulse_mac` + `drain_acc`) is **unchanged** and remains the only XL_SYS behavior under V1 `bilisa` and `bilisa/2` `tariff_id = 1`; its goldens are frozen. A VM runs under exactly one tariff, chosen at load (`BilVm::new_v2_tariff2`); **a different tariff ⇒ a different `tariff_id` ⇒ a different digest**, so the two profiles can never alias.

### Profile (what `tariff_id = 2` changes)

| Opcode (`custom-2`, `funct3 = 000`) | `tariff_id = 1` / V1 | `tariff_id = 2` |
|---|---|---|
| `sys.cfg_tile` (`funct7 = 0b1000001`) | V1 scalar cfg | **tile v2 cfg** ([below](#tile-v2-cfg-16-bytes)) |
| `sys.load_row_a` (`0b1000010`) | illegal | **live**: stage one row of A |
| `sys.load_col_b` (`0b1000011`) | illegal | **live**: stage one column of B |
| `sys.pulse_mac` (`0b1000100`) | V1 scalar MAC | **tile MAC step** (one `k` slice) |
| `sys.drain_acc` (`0b1000101`) | V1 scalar drain | **illegal** (use `store_slice_c` then `bil.out_buf`) |
| `sys.store_slice_c` (`0b1000110`) | illegal | **live**: store the i32 accumulator tile to guest RAM |
| `sys.sync_tile`, `sys.zero_tile`, `sys.halt_tile`, `sys.atomic_add_c` | illegal | illegal (not in M3) |

Illegal means `IllegalOpcode(0x5b)` (re-tagged `IllegalInsn(word)` under `bilisa/2`). All live tile ops need only `caps ≥ Compute` (the base gate) — they never touch `out`; tensors reach `out` only through guest `bil.out_buf` (charged against `max_out_bytes`, bounds-checked, needs `IoOutBounded`). Under `tariff_id = 2`, XL_GFX (custom-0) behaves exactly as under `tariff_id = 1` and costs a flat 1 cycle (no surcharge).

### XL operand descriptor (frozen)

Every pointer that names a tensor is a **`u32` offset into the guest RAM arena** (XLEN-neutral; never a host pointer; unchanged on any future RV64 path). Operand descriptors reuse the 16-byte little-endian [XL_GFX descriptor](xl-gfx.md#v1-descriptor-frozen) shape and field order:

| Offset | Type | Field | XL_SYS tile meaning |
|--------|------|-------|---------------------|
| 0 | `u32` | `base` | arena offset of element 0 |
| 4 | `u32` | `len_elems` | element count; **must equal** the count the op requires (`K` for ingest, `M·N` for `store_slice_c`) |
| 8 | `u32` | `stride_bytes` | byte stride between elements; `0` ⇒ dense (`width_bytes`) |
| 12 | `u32` | `width_bytes` | `1` (int8) for `load_row_a` / `load_col_b`; `4` (i32) for `store_slice_c` |

The descriptor is read as four 4-byte accesses at `D+0, D+4, D+8, D+12` (the RV32I `LW` path: bounds + `mem_high_water` accounting). Element `i` lives at `base + i·stride` (checked `u32` arithmetic); each element access is a 1-byte (ingest) or 4-byte (store) access through the same memory path. Overflow, an out-of-RAM access, a `len_elems` mismatch or a wrong `width_bytes` ⇒ **`MemOob`**. The descriptor register is `rs1` (value = descriptor arena offset); `rs2`/`rd` are unused. Layouts are element-order only: A is row-major, a B column may be strided (`stride_bytes = N` over a row-major `K×N` B).

### Tile v2 cfg (16 bytes)

`sys.cfg_tile` reads 4 LE words at `rs1`, `rs1+4`, `rs1+8`, `rs1+12` (the same shape as the V1 cfg so one reader serves both):

| Offset | Type | Field | Constraint |
|--------|------|-------|------------|
| 0 | `u16` | `M` | `1..=16` |
| 2 | `u16` | `N` | `1..=16` |
| 4 | `u16` | `K` | `1..=64` |
| 6 | `u16` | `accum_w_bits` | must be `32` |
| 8 | `u32` | `operand_kind` | must be `1` = **S8S8→S32** (int8 × int8 → i32); other kinds reserved |
| 12 | `u32` | `reserved` | must be `0` |

Any violated constraint ⇒ `IllegalOpcode(0x5b)` (after the four word reads, so an unreadable cfg is `MemOob` first). A valid `cfg_tile` **starts a fresh epoch** and may be reissued at any time: A/B staging cleared, accumulators zeroed, `pulse_ctr = k_ctr = rows = cols = 0`.

### Tile state

`M,N,K`; `a_stage` (`M` rows × `K` int8); `b_stage` (`N` columns × `K` int8); `acc` (`M×N` i32, row-major, init `0`); `rows`, `cols` (ingested counts); `k_ctr` (pulses done this epoch); `pulse_ctr` (monotonic per epoch, equals `k_ctr`); `configured`. All of it is XL_SYS state in the dispose manifest ([`bilisa-rv32i.md` §8.2](bilisa-rv32i.md#82-dispose-lifecycle-and-zeroize-manifest-m2) row 7) and is zeroed by dispose.

### Ops (tariff 2)

| Op | Preconditions (else `IllegalOpcode(0x5b)`) | Effect |
|----|---|---|
| `cfg_tile` | — | as above |
| `load_row_a` | configured; `rows < M` | read desc (`len_elems == K`, `width_bytes == 1`), read `K` int8 elements, **then** `a_stage[rows] ← row`, `rows += 1` (all-or-nothing) |
| `load_col_b` | configured; `cols < N` | same for `b_stage[cols]` |
| `pulse_mac` | configured; `rows == M`; `cols == N`; `k_ctr < K` | for every `(m, n)`: `acc[m·N+n] ← acc[m·N+n] +₃₂ (i32)a[m][k] · (i32)b[n][k]` (`+₃₂` = wrapping i32 add; operands sign-extended) with `k = k_ctr`; then `k_ctr += 1`, `pulse_ctr += 1` |
| `store_slice_c` | configured; `k_ctr == K` | read desc (`len_elems == M·N`, `width_bytes == 4`); for `i = 0..M·N` in order store `acc[i]` as LE i32 at `base + i·stride`. May be issued repeatedly; stores are sequential (a fault mid-way leaves earlier elements written; dispose zeroes RAM anyway) |

Row/column ingest in any interleaving is allowed; a second ingest of the same slot (rows past `M`, cols past `N`) is the **port-conflict fault**. A pulse needs full staging, so ingest after the first pulse is necessarily that same port-conflict fault (staging is frozen once pulsing starts). After all `K` pulses `acc = A·B` exactly (the i32 sum cannot overflow for `K ≤ 64`: `|acc| ≤ 64·128·128 = 2²⁰`).

### Pulse tariff (closed form)

Charge order is ADR-0002's (**base 1 cycle first, unchanged**, then `Compute`, fetch, decode). `tariff_id = 2` adds one **surcharge** event inside *execute* of each live tile op: after the op's state preconditions pass, **before** any descriptor/element access or state change. A precondition failure pays only the base cycle. Surcharge `S` (extra cycles, `⌈x/y⌉` = ceiling division, `M,N,K` from the configured tile):

| Op | `S` (extra cycles) | Rationale |
|----|--------------------|-----------|
| `cfg_tile` | `0` | descriptor-sized, covered by the base cycle |
| `load_row_a`, `load_col_b` | `⌈K / 4⌉` | 4 int8 elements per ingest beat |
| `pulse_mac` | `⌈M·N / 16⌉` | 16 PEs fire per beat (`16` = tariff constant, **not** the physical array width) |
| `store_slice_c` | `⌈M·N / 4⌉` | 4 i32 words per drain beat |

Each tile op therefore retires in `1 + S` cycles. For one complete tile epoch (`cfg_tile`, `M` rows, `N` columns, `K` pulses, one `store_slice_c`) the tile ops alone cost

```text
T(M,N,K) = 1 + (M + N)·(1 + ⌈K/4⌉) + K·(1 + ⌈M·N/16⌉) + (1 + ⌈M·N/4⌉)
```

(plus the guest's RV32I glue and `bil.out_buf` at 1 cycle each). Example `M=2, N=3, K=4`: `1 + 5·2 + 4·2 + (1+2) = 22`. `S` depends only on the cfg dimensions — never on data values, timing, or the physical array. If the surcharge pushes `cycles` past `max_cycles` the run ends `BudgetExceeded` (same as the base charge: `cycles` keeps the over-limit total, `pc` is unchanged, nothing else happens).

### Ratify

Tensors are checked with **`OutPred::Sha256Eq`** over the disposed `out`: the guest `store_slice_c`s the tile and emits it with `bil.out_buf`, so the digest is over the honest LE i32 row-major bytes (`4·M·N`). The expected digest is derived from an independent host matmul, never from a VM run.

## DRAFT — systolic extension profile (`bilisa/2`, `tariff_id = 0xD002`)

> **DRAFT / UNSEALED.** Nothing in this section is frozen or golden-pinned. It may change (funct7s, preconditions, surcharges, fault mapping, the id itself) **without a version bump**. It never touches sealed `tariff_id = 1`/`2`, V1 `bilisa`, SoftISA or any `v2_*` digest, and **does not allocate custom-1** (stays unallocated; collides with the draft AME opcode). Roadmap: [Soft-emu tracks](../roadmap/3a-bilisa-crucible-evolution.md#soft-emu-tracks-unsealed-may-proceed-now).

A VM runs the draft only if built explicitly (`BilVm::new_v2_xl_draft`, Rust; `bil_bilisa_init_tariff(.., BILISA_TARIFF_XL_DRAFT)`, C). BKART2 binds `tariff_id = 0xD002` (`0xD…` = unsealed range), so a draft artifact can never alias a sealed one for the same bytes. The profile is a strict **superset of `tariff_id = 2`**: every tile-v2 op (`cfg_tile`, `load_row_a`, `load_col_b`, `pulse_mac`, `store_slice_c`) is delegated unchanged — same semantics, same surcharges, same `drain_acc` ⇒ illegal. It decodes five extra `funct7`s (all `custom-2`, `funct3 = 0`; all illegal under tariffs 1/2):

| Mnemonic | funct7 | Preconditions (else `IllegalOpcode(0x5b)`, base cycle only) | Surcharge `S` | Effect |
|----------|--------|---|---|---|
| `sys.sync_tile` | `0b1000111` | configured | `0` | `sync_gen += 1` (single-tile barrier ⇒ counted no-op) |
| `sys.zero_tile` | `0b1001000` | configured | `0` | `acc ← 0`, `k_ctr = pulse_ctr = 0`; **staging, dims, `rows`/`cols` retained** ⇒ pulses can be re-run |
| `sys.halt_tile` | `0b1001001` | configured | `0` | latch `halted`; every XL_SYS op except `cfg_tile` is then illegal; `cfg_tile` (fresh epoch) clears it |
| `sys.atomic_add_c` | `0b1001010` | configured; `k_ctr == K` | `2·⌈M·N/4⌉` | `rs1` = i32 destination descriptor (as `store_slice_c`: `len == M·N`, `width == 4`, else `MemOob`); for `i` in order `C[i] ← C[i] +₃₂ acc[i]` (4-byte load, then 4-byte store) |
| `sys.pulse_run` | `0b1001011` (op id 11, **new**) | as `pulse_mac` | `r·(1+⌈M·N/16⌉) − 1`, `r = K − k_ctr` | performs all `r` remaining pulses |

Notes:

- **K-tiling.** `atomic_add_c` makes `K > 64` expressible: run several `K ≤ 64` epochs and accumulate each into the same guest `C` (`C = C₀ + A·B`). The unit test `atomic_add_c_accumulates_into_ram_and_k_tiles_past_k_max` does `K = 96` as two `K = 48` epochs against an independent host matmul.
- **`pulse_run` ≡ `r` × `pulse_mac`** in final state and total cycles (`r·(1+⌈M·N/16⌉)`: the base cycle plus `S`). On a budget overrun it ends `BudgetExceeded` with **no** pulse performed and `pc` unchanged, whereas separate pulses would have completed a prefix.
- `sync_tile`/`zero_tile`/`halt_tile` fill the three `TBD` rows of the table above with a minimal single-tile meaning and no register binding (`rs1` unused); `atomic_add_c` binds `rs1` to a descriptor. Multi-tile barriers, `sync_group` and the cap gate (`SysCompute`) stay open.
- All draft ops need only `caps ≥ Compute`; none touch `out`. Dispose zeroes `halted`/`sync_gen` with the rest of row 7.

**Soft-emu status:** Rust `bilkrnl-core/src/bilisa/xl_sys/draft.rs` (15 unit tests, incl. sealed-tariff-stays-illegal, superset equivalence with tariff 2, K-tiling vs host matmul); C twin in `softcpu/qemu/bil_bilisa.c` (tariff `3`). Lockstep: `tests/bilisa/test_bilisa_xl_draft_c.rs` writes `tests/bilisa/fixtures/corpus_xl_draft.txt` (400 randomly planned epochs + mutations + cycle-ceiling sweeps; clean epochs cross-checked against an independent host matmul read back from guest RAM) and `make -C softcpu/qemu test-bilisa` replays it. `BILISA_BLESS=1 cargo test -p bilkrnl-tests --test test_bilisa_xl_draft_c` regenerates. **RV64 (`bilisa64/draft`, 2026-12-04):** the same Rust engine (generic over `XlHost`) and an independent C port in `bil_bilisa64.c`; every corpus case agrees per instruction with RV32 (`tests/bilisa/test_bilisa64_xl.rs`) and is replayed by the RV64 C body from `tests/bilisa64/fixtures/xl.txt` ([`PARITY.md`](PARITY.md#xl-on-rv64-bilisa64draft)).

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

- **Frozen:** primary custom-opcode quadrants ([`bilisa-rv32i.md` §7](bilisa-rv32i.md#7-custom-opcode-reservation)), V1 **`funct3`/`funct7`** rows, the 16-byte V1 tile cfg used by `cfg_tile`/`pulse_mac`/`drain_acc`, the `u32` arena-offset pointer model, and (M3) the `tariff_id = 2` int8 tile v2: operand descriptor, tile cfg, `load_row_a` / `load_col_b` / `pulse_mac` / `store_slice_c` semantics and pulse tariff. **Still TBD:** `sync_tile`, `zero_tile`, `halt_tile`, `atomic_add_c` register binding; other `operand_kind`s (int4, bf16, …); `drain_acc` into `out` for tile mode.

## See also

- [ADR-0001](../adr/0001-bilisa-rv-crucible.md) — BilISA + XL_GFX / XL_SYS decision
- [`bilisa-rv32i.md`](bilisa-rv32i.md) — RV32I subset + custom-opcode reservation table
- [`xl-gfx.md`](xl-gfx.md) — graphics/math sibling extension
- [`2a-bilisa-crucible.md`](../roadmap/2a-bilisa-crucible.md) — Phase 3–5 crucible fixtures