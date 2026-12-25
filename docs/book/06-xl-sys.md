# `XL_SYS`: Systolic Tile Compute and Pulse Tariffs

`XL_SYS` is the answer to an apparent contradiction. A machine with no caches and no speculation is slow at scalar code, yet the workloads worth isolating are often dense linear algebra. The resolution is to leave the scalar core simple and put the bulk arithmetic in an engine that the instruction stream drives step by step, **after** every check has already passed.

## Why integer arithmetic scales freely

The tile operation is `int8 × int8` accumulated into `int32` with wrapping addition. Wrapping integer addition is associative and commutative. So the sum of a set of products does not depend on the order in which they are added, and an implementation may use one multiplier or sixteen thousand, in any arrangement, with the same result.

Contrast this with Chapter 5, where one reduction order had to be written into the contract. Here the arithmetic itself grants the freedom.

The bound is also comfortable. Each product has magnitude at most `128·128`, so with `K ≤ 64` the accumulator's magnitude is at most `2²⁰`, far inside 32 bits. Overflow cannot occur within one tile.

## Three profiles under one opcode

`custom-2` behaves differently depending on the tariff the machine was built with.

| Profile | Selected by | Operations |
|---|---|---|
| Scalar stub | Tariff 1 | `cfg_tile`, `pulse_mac`, `drain_acc` |
| int8 tile | Tariff 2 | `cfg_tile`, `load_row_a`, `load_col_b`, `pulse_mac`, `store_slice_c` |
| Draft | Tariff `0xD002` | Tile profile plus five operations |

The **scalar stub** was the first placeholder: `pulse_mac` adds one 32-bit word to one accumulator. It remains because the first-generation goldens were pinned against it, and a sealed behaviour does not change.

A machine keeps one tariff for its whole life, and the tariff is written into the digest. The same opcode meaning two things is safe only because the two artifacts can never collide.

## The tile engine

### Configuration

`sys.cfg_tile` reads 16 bytes at the address in `rs1`:

| Offset | Field | Constraint |
|---:|---|---|
| 0 | `M` (`u16`) | 1 to 16 |
| 2 | `N` (`u16`) | 1 to 16 |
| 4 | `K` (`u16`) | 1 to 64 |
| 6 | `accum_w_bits` (`u16`) | 32 |
| 8 | `operand_kind` (`u32`) | 1: int8 × int8 → int32 |
| 12 | reserved | 0 |

A valid configuration starts a fresh epoch: staging cleared, accumulators zeroed, counters reset.

### Ingest, pulse, store

```text
cfg_tile
load_row_a   × M     each reads one row of A (K signed bytes)
load_col_b   × N     each reads one column of B (K signed bytes)
pulse_mac    × K     pulse k: for all (m,n):  acc[m][n] += A[m][k] · B[n][k]
store_slice_c        writes M·N int32 words to guest memory
```

After `K` pulses the accumulator holds `C = A·B`.

The operands are named by the descriptor of Chapter 5, with `width_bytes` of 1 for ingest and 4 for the store, and `len_elems` exactly `K` or `M·N`. Strides let a column of a row-major matrix be read directly.

The preconditions are a small state machine. Too many rows or columns is a fault. Pulsing before both sides are fully staged is a fault. Pulsing more than `K` times is a fault. Storing before the `K`th pulse is a fault. Each reports an illegal instruction, so a mis-sequenced program fails identically everywhere.

Ingest is all-or-nothing: a row is staged only if all its elements were read. The store is **not**: it writes elements in order, so a fault partway leaves earlier words written. The specification states this, and it is harmless because a faulted run's memory is destroyed and never emitted.

### Getting results out

The tile operations never touch `out`. To attest a result, the guest stores the tile to its own memory and emits it with `bil.out_buf`, which charges the output budget and checks the capability like any other emission. There is one door out of the chamber, and the accelerator has no door of its own.

The tensor jobs ratify with `Sha256Eq` over the emitted `4·M·N` bytes, and the expected digest comes from a plain host matrix multiplication that shares no code with the interpreter. An expected value derived by running the implementation under test would prove only that it agrees with itself.

## The two sealed jobs

| Job | M × N × K | `cycles` | Output |
|---|---|---:|---|
| `bilisa2_xl_tile_small` | 2 × 3 × 4 | 52 | 24 bytes |
| `bilisa2_xl_tile_large` | 8 × 8 × 16 | 254 | 256 bytes |

The small job's operands were chosen to be checked by hand and to include the extremes −128 and 127:

```text
A = [ -128  127    5   -3 ]      B = [  127 -128    1 ]
    [    0   -1  100 -100 ]          [   -1  127    2 ]
                                     [    7    0 -128 ]
                                     [    3   -3    9 ]

C = [ -16357  32522   -541 ]
    [    401    173 -13702 ]
```

The first entry: `(-128)(127) + (127)(-1) + (5)(7) + (-3)(3) = -16357`.

Each job has a failing twin that alters one sealed operand byte.

## Draft operations (`0xD002`)

The draft profile explores what a larger engine needs. It is unsealed.

| Mnemonic | Effect | Surcharge |
|---|---|---:|
| `sys.sync_tile` | Count a barrier (a single tile has nothing to wait for) | 0 |
| `sys.zero_tile` | Clear accumulators and pulse count, keep staged operands | 0 |
| `sys.halt_tile` | Refuse further tile operations until reconfigured | 0 |
| `sys.atomic_add_c` | `C[i] ← C[i] + acc[i]` in guest memory | 2·⌈M·N/4⌉ |
| `sys.pulse_run` | Perform all remaining pulses | `r·(1+⌈M·N/16⌉) − 1` |

`atomic_add_c` is the interesting one. A tile is limited to `K ≤ 64`, but a longer inner dimension can be split into several epochs that accumulate into the same `C`. A unit test does `K = 96` as two epochs of 48 and compares with an independent host product.

`pulse_run` charges exactly what `r` separate pulses would, but differs in one observable way: if the budget is insufficient, it performs no pulse at all, where separate instructions would have completed some.

## In hardware

The RTL implements the tile profile with a configurable array, `XL_PE_R × XL_PE_C` processing elements, and can hold the tile in banked block RAM (`XL_BRAM`). The array size changes clock-by-clock behaviour and resource use, and changes neither `cycles` nor any output byte. Lean files in the hardware repository prove, on a model, that splitting the computation across array positions yields the same sums (`XlArrayTiling.lean`) and that the banked memory version refines it (`XlBramTile.lean`). Chapter 10 gives the measured area and timing for a 2×2 and a 4×4 array.

## What the engine is not

It is not a neural-network accelerator in any complete sense. There is no activation function, no pooling, no quantization step, no convolution and no data movement engine. The 16 × 16 × 64 limit means a real layer is many epochs, each driven by ordinary guest instructions whose cost is in the tariff too. The research notes that discuss 128 × 128 arrays describe a chip that has been sketched, not one that exists in any form in either repository.
