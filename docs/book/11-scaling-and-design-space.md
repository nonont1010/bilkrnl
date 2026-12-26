# Scaling: Two Chambers, Bank Pools and a Real Model

Everything before this chapter exists in code. **Nothing in this chapter does.** It reports design exploration from the notes in [`docs/research/`](../research/), a small formal model, and a benchmark in which one half is measured and the other half projected. Read every area, power and throughput figure as an assumption carried forward.

## The cost of forgetting

Dispose is the price of the design. A chamber cannot be reused until its memory has been overwritten. At one 64-bit word per clock and 100 MHz, clearing 1 MiB takes about 1.3 ms, far longer than a short job runs. On a large chip the problem grows with the memory.

There are two ways to reduce it: clear more bytes per clock, or clear one region while computing in another.

## Ping-pong

With two chambers, one can be scrubbed while the other runs. The model `dual_chamber_pingpong.bil` states the requirements such a scheme must keep:

| Invariant | Meaning |
|---|---|
| `ComputeFabricMutex` | The two chambers never run on the shared compute at once |
| `NoResidualState` | A chamber is loaded only after it was verified clean |
| `ConstantWindow` | The scrub takes the same time whatever was dirtied |
| `RatifyAfterZeroize` | A result is released only after the scrub |

![Dual-chamber floorplan concept](../assets/examples/cpu-layout-dual-chamber-soc.svg)

*Figure: a concept floorplan. Its "proved" labels refer to invariants of the small `bil` model, not to hardware.*

The model explores these over a two-page chamber. It checks the protocol. It does not size anything, and its constant-window property holds because the model defines the window that way (Chapter 8).

### Why the scrub time must not depend on the data

A tempting optimization is to track which pages were written and clear only those. The dirty set is then a function of what the guest did, and the guest's behaviour may depend on secrets. Anyone who can time the dispose, including the next tenant waiting for the chamber, learns something about the previous one. The model therefore requires a **padded** window: `max_pages × 64` clocks, always.

With a constant window the dirty-page tracking buys no latency at all. The design note's recommendation is to remove it, or to size windows from a public, declared page quota.

## `K` banks instead of two chambers

Duplicating a whole chamber leaves half the memory idle. On a large accelerator, on-chip SRAM is the largest consumer of area (the critique note assumes 50 to 65%). The alternative is to split SRAM into `K` groups, keep `K−1` in service and scrub one, for a tax of `1/K`: 25% at `K = 4`, 12.5% at `K = 8`.

The compute units are not duplicated. Their state, a few accumulators and pipeline registers, clears in a handful of clocks; only memory takes long.

That attractive figure has two conditions attached, both found by the project's own follow-up note.

**The scrubber must keep up.** If jobs of run time `T_run` arrive on `R` runners and one group takes `T_s` to scrub, then `⌈R·T_s / T_run⌉` groups are being scrubbed at once. With a 12 MiB group, 64 bytes cleared per clock at 1 GHz (`T_s` = 196.6 µs), and seven runners, one scrubber keeps up only if jobs run for at least 1.38 ms. With 50 µs jobs, 28 groups would be scrubbing simultaneously, which is more groups than the design has.

**The concurrency model must be decided.** The formal model permits one running chamber. The `K = 8` plan assumes seven. The contract named `rotating_pool_active_banks` proves only that `k − 1` is at least three quarters of `k` for `k ≥ 4`. It checks neither the mutex nor the scrub rate.

| Scrub width (bytes per clock) | `T_s` for 12 MiB | Utilization, 50 µs jobs, one group | Two groups |
|---:|---:|---:|---:|
| 64 | 196.6 µs | 20.3% | 25.4% |
| 256 | 49.2 µs | 50.4% | 100% |
| 3072 | 4.1 µs | 92.4% | 100% |

At 1 GHz with one runner. The lesson is that **scrub width is the main lever**, not spare chambers. Width costs peak power: the same energy delivered in one forty-eighth of the time. The note estimates 3.84 W against 0.08 W and flags this assumption as the one most likely to change the answer.

## Exploring layouts

The same note asks which mix of chamber clusters (pairs, pools of four, pools of eight, narrow or wide scrubbers) best serves a mix of short and long jobs. It uses integer programming, and computes the **Gröbner fan** of the constraint matrix: the set of regions of priority space within which the same repair moves remain optimal. The toy model has 88 such regions but only a few distinct optimal designs. For a demand of three short and four long slots there are four, and only one, a single mixed pool of eight, fits the assumed eight-group die.

The program `tools/groebner-fan/fan.py` checks its optima against an independent dynamic program on 38,808 cases. That validates the arithmetic, not the costs fed into it.

## A real model: ResNet-50

The sharpest test is to ask whether an existing network fits. The note profiles an int8 ResNet-50 from the ONNX Model Zoo.

| Property | Measured | Against | Verdict |
|---|---:|---|---|
| Weights | 24.4 MiB | 64 MiB read-only store (design only) | Fits |
| Peak activations | 2.30 MiB | 12 MiB chamber (design only) | Fits |
| Peak activations | 2.30 MiB | **1 MiB arena of today's V1** | **Does not fit** |
| Multiply-accumulates per image | 3.86 G | — | Matches published figures |

Mapping its multiply layers onto 128 × 128 weight-stationary tiles gives array utilization between 18% and 26% if each pass pays 384 clocks of loading and draining without overlap, and about 78% if it paid none. The gap turns "double-buffer the weights" from an optimization into a requirement.

The same machine measured the network on a desktop CPU at 3.17 ms per image with eight threads, or 316 images per second. The note's projections for a 16-tile Crucible are in the thousands. Those are outputs of an uncalibrated model of hardware that does not exist, and any sixteen-tile accelerator would project similarly. They say nothing about the chamber design.

![Reticle-scale concept](../assets/examples/cpu-layout-reticle-die.svg)

![Compute tile concept](../assets/examples/cpu-layout-xl-compute-tile.svg)

## Where the model stops fitting

The research notes are candid about workloads that do not suit disposal.

| Workload | Verdict | Why |
|---|---|---|
| Batched inference, dense matrix work | Good | Much arithmetic per byte moved |
| Vector search over dense embeddings | Good | Same, with a static read-only corpus |
| Long-context autoregressive decoding | Weak | A large cache persists between tokens; disposing per token is impossible |
| Training | Poor | Optimizer state persists across millions of steps |
| Graph traversal, pointer chasing | Poor | Branchy and irregular on a simple core |

For the weak cases the options are to scope a chamber to a session or an epoch, or to keep state in encrypted off-chip memory. Each widens what must be trusted, and the notes say so.

The read-only weight store is itself a change to the model. It is memory that survives dispose by design. It is safe only if nothing can write to it from inside a chamber, and if its content is verified and bound into the artifact. None of that is designed in detail yet.
