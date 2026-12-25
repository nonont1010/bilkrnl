# Microarchitecture, RTL and FPGA

The hardware lives in a separate repository, [`bil-softcpu-rtl`](https://github.com/nonont1010/bil-softcpu-rtl). Keeping it outside the kernel means the trusted software never depends on a hardware description, and the hardware is judged by one criterion: does it reproduce the software's bytes?

Everything in this chapter is simulation or a tool's estimate. **No bitstream has been loaded into a physical FPGA.**

## What is in the RTL

The design is SystemVerilog, about 4,300 lines under `rtl/`.

| Block | Files | Role |
|---|---|---|
| SoftISA device | `bil_softisa_core`, `bil_softcpu_*` | The first chamber, with its MMIO registers and bus wrappers |
| BilISA core | `bil_bilisa_core`, `bil_bilisa_acct` | RV32I execution and tariff accounting |
| BilISA memory and top | `bil_bilisa_mem`, `bil_bilisa_top` | Banked guest memory, artifact construction, zeroize |
| Tensor engine | `bil_bilisa_xl_array`, `bil_bilisa_xl_bram` | The systolic array and banked tile storage |
| Hashing | `bil_sha256` | The digest unit |
| Bus | `*_wb`, `*_req_bridge`, `bil_wb_slave` | Wishbone and registered-request adapters |

![BilISA microarchitecture](../assets/examples/bilisa-microarchitecture.svg)

*Figure: the target model drawn from ADR-0002 and the research notes. It is not a schematic of the shipped RTL: the dirty-bit and bank-parallel clear it shows are design intentions.*

The hardware computes the artifact digest itself, with its own SHA-256 unit, as it runs the zeroize and result sequence.

## The pipelined core

The first core ran a simple multi-cycle state machine, taking two or three clocks per instruction. With `PIPE_SCALAR=1` it becomes a three-stage in-order pipeline: fetch, execute and commit, write-back.

The interesting constraints are the ones a performance engineer would normally violate.

- **No speculation.** No branch predictor, no branch target buffer, no speculative load or store. Fetch runs one word ahead in the read-only code memory; a taken branch discards it and pays one bubble.
- **Precise faults.** A fault or `EBREAK` squashes the following instruction before it has any effect.
- **Same charge order** as the software: budget, capability, code bounds, decode and data bounds.
- **Stalls are free of charge.** A load-use bubble costs a clock and no tariff unit.
- **Self-modifying code.** A store that overlaps the prefetched words forces a refetch.
- **Zeroize covers the latches.** Operands left in a pipeline register are a residue channel between runs, so reset-and-zeroize clears them with the registers and memory.

On the differential test corpus (291 cases; 4,759 scalar instructions retired) the hardware repository records 3.178 clocks per instruction without the pipeline and 1.236 with it, with no architectural mismatch.

![Pipelined core layout](../assets/examples/cpu-layout-pipelined-core.svg)

`bil_bilisa_core` can also be compared with the C body after **every** retired instruction through a simulator callback, which localizes a divergence to a single instruction instead of a final digest.

## Machine-checked properties

The Lean development in the hardware repository, `formal/lean/RtlOptProofs`, proves properties of models of the optimizations:

| Subject | Result |
|---|---|
| Pipeline | A Burch–Dill refinement: flushing the pipeline after a clock equals running zero or one architectural steps first; extended to traces; zeroize clears all latches |
| Output buffer | Byte-banked read equals the flat array at 256, 2048 and 4096 bytes |
| SHA-256 | Writing message bytes straight into the schedule window gives the same schedule as buffering the block |
| Tensor array | Blocked evaluation over `R × C` processing elements equals the reference; the tariff does not depend on the geometry; 32-bit accumulators cannot overflow |
| Banked tile memory | Bank addressing is injective; the banked sweep commutes with the flat model |

These are proofs about Lean models. The tie back to SystemVerilog is simulation.

## Fitting the small part

The SoftISA device targets a Lattice iCE40 HX8K. With two pages of guest memory and a 2 KiB output buffer it used 97% of the logic cells at 41.7 MHz in the first recorded run. Removing a redundant block buffer in the SHA-256 unit brought the LUT count from 5,874 to 5,525. BilISA does not fit this part at all: it needs roughly 27,000 logic cells against 7,680 available.

## The ULX3S-85F

The larger target is a Lattice ECP5 with about 84,000 LUT4, on the ULX3S-85F board. The configuration measured here is `bil_bilisa_fpga_top` with the full architectural tile (16 × 16 × 64) in block RAM, the pipelined core, one 4 KiB page of guest memory and a 256-byte output buffer. All timing figures come from `nextpnr-ecp5`, `--85k`, CABGA381, speed grade 6, a 25 MHz target and seed 1. The design has no pin constraints, so these are estimates for the core, not for a board design.

The repository's stated goal for ECP5 is 12 MHz. 25 MHz is the more ambitious target used for these runs, matching the board's oscillator.

| Source | 2 × 2 array | 4 × 4 array |
|---|---:|---:|
| `d127a8b` baseline | 15.47 MHz | 13.70 MHz |
| + registered offsets and wipe compares (`51b95f6`) | 15.12 MHz | 14.96 MHz |
| + balanced output-buffer read tree | **22.18 MHz** | **22.28 MHz** |

Resource use of the last row:

| Resource | 2 × 2 | 4 × 4 | Device |
|---|---:|---:|---:|
| `TRELLIS_COMB` (placed) | 15,896 | 17,432 | 83,640 |
| `TRELLIS_FF` | 6,278 | 6,542 | 83,640 |
| `DP16KD` block RAM | 21 | 21 | 208 |
| `MULT18X18D` | 9 | 21 | 156 |

Two further placement seeds of the 4 × 4 build with the tree gave 23.01 and 21.76 MHz. The other figures are single-seed, so differences of a few per cent between rows or between the two array sizes are within placement noise.

Three things are worth drawing from this.

**Area is not the constraint.** The design uses about a fifth of the device. A separate size check of a third-party RV64 core (CVA6, `rv64im`, caches not counted) took about 20,000 LUT4, so the sum is under half the part. That sum was never integrated or placed together.

**Timing is the constraint, and it is mostly wiring.** At seed 1 the slowest path is 45.1 ns in the 2 × 2 build (15.25 ns logic, 29.85 ns routing) and 44.9 ns in the 4 × 4 build (16.15 ns logic, 28.74 ns routing). Both start at a guest-memory block RAM read, whose clock-to-output alone is 5.83 ns. The 2 × 2 path runs through core logic back to a memory write port; the 4 × 4 path ends at the exit-status register.

**Removing one long path reveals the next.** Each of the three rows addressed the previous critical path: artifact address adders and the zeroize compare, then a 256-entry linear multiplexer reading the output buffer. The last change alone moved the 2 × 2 figure from 15.12 to 22.18 MHz and the 4 × 4 figure from 14.96 to 22.28 MHz. Reaching 25 MHz would need the path out of guest-memory block RAM cut, probably by registering the block RAM output. That adds a clock of latency, which the tariff will not see. It has not been tried.

### Reading place-and-route results

Routing on this design is slow to converge and varies with the seed. In the CVA6 size check, one of three seeds was abandoned after about 442,000 router iterations without a result. A single seed gives a single sample, so these figures deserve about two digits of trust, not four.

## Simulation status

On 2026-12-25 all eight BilISA targets passed with the tree-read change, under Verilator 5.055:

| Target | Checks |
|---|---:|
| `bilisa-parity` | 4156 / 4156 |
| `bilisa-parity-scalar` | 4156 / 4156 |
| `bilisa-parity-bram` | 4156 / 4156 |
| `bilisa-parity-pipe-bram` | 4156 / 4156 |
| `bilisa-xl-sweep` | 446 / 446 |
| `bilisa-xl-sweep-bram` | 446 / 446 |
| `bilisa-bridge-parity` | 5079 / 5079 |
| `bilisa-wb-parity` | 5080 / 5080 |

## Between here and silicon

A board brings problems that none of the above touches: pin constraints and I/O standards, a clock and reset that behave at power-on, a real serial link, block RAM contents after configuration, and the difference between a timing estimate and a part on a desk. Side channels through power and electromagnetic emission are outside the design's claims altogether.
