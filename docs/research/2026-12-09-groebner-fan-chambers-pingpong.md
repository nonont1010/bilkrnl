# Gröbner-Fan Regimes for Crucible Chamber Layout and Ping-Pong Zeroize

**Date:** 2026-12-09 · **Status:** research note, toy model
**Related:** [Micro-architecture](../isa/MICROARCHITECTURE.md) · [ML scaling & security critique](2026-12-08-crucible-ml-scaling-and-security-critique.md) · [`dual_chamber_pingpong.bil`](../../specs/bil/dual_chamber_pingpong.bil) · [Simulator, tab 4](../crucible-simulator.html) · [`tools/groebner-fan/fan.py`](../../tools/groebner-fan/fan.py)

All areas, energies and costs below are **assumptions or figures copied from the floorplan drawing**, not measurements. Treat the numbers as showing the shape of the trade-off.

## Summary

1. **Scrub width, not spare banks, is the main lever.** At 8 lanes a 12 MiB group takes 196.6 µs to scrub at 1 GHz. Against a 50 µs tenant, ping-pong then reaches only 25 % utilisation.
2. **The `K=8`, 12.5 % tax figure holds only for long tenants.** With 7 active slots and 8-lane scrub, one scrubber keeps up only if tenants run for at least 1.38 ms. At 50 µs, 28 groups would be scrubbing at once.
3. **The spec and the floorplan disagree on concurrency.** `ComputeFabricMutex` permits one `Running` chamber. The `K=8` plan counts `K−1` groups as active. `rotating_pool_active_banks` is only the arithmetic `k−1`; it checks neither the mutex nor the scrub rate.
4. **The dirty-page bitmap buys no latency under constant-window scrub.** The window is `max_pages × 64` whatever is dirty.
5. **The fan has many cones but few designs.** The toy has 88 regimes, yet for a demand of 3 short and 4 long slots there are only 4 different optimal mixes, and only one fits the 8-group die.

"Chamber" means a Crucible SRAM chamber here. The cells of the Gröbner fan are called **regimes** to keep them apart.

## 1. The model

Variables count **chamber clusters** of each type on the die. Rows are the run slots demanded for two tenant classes.

```
minimise   c · x
subject to M x − u = b,   x, u ≥ 0 integer
```

| Cluster type | Groups | Short slots (50 µs) | Long slots (2 ms) | Scrub | Area mm² | Peak scrub W | Crosspoints |
|---|---:|---:|---:|---|---:|---:|---:|
| `pair-narrow` | 2 | 0 | 1 | 8 lanes | 34.7 | 0.08 | 2 |
| `pool4-narrow` | 4 | 0 | 3 | 8 lanes | 71.3 | 0.08 | 12 |
| `pool8-narrow` | 8 | 0 | 7 | 8 lanes | 150.5 | 0.08 | 56 |
| `pair-wide` | 2 | 1 | 0 | all macros | 35.1 | 3.84 | 2 |
| `pool4-wide` | 4 | 3 | 0 | all macros | 71.7 | 3.84 | 12 |
| `pool8-wide` | 8 | 7 | 0 | all macros | 150.9 | 3.84 | 56 |
| `pool8-mixed` | 8 | 3 | 4 | all macros | 150.9 | 3.84 | 56 |

Assumptions: 12 MiB per group; 1.4 mm²/MiB; crossbar 1 / 4 / 16 mm²; scrubber 0.1 / 0.5 mm²; 10 pJ per 64-bit zero write; one scrubber per cluster. Crosspoints (groups × slots) stand in for the isolation surface that must be verified.

`c = α·area + β·power + γ·crosspoints`, each feature scaled to 0–1000, with `α + β + γ = 1`.

**Not in the model:** the die's 8-group limit (checked afterwards), the compute tiles (`XL_SYS`, `XL_GFX`), the signed weight partition, load time, and wiring or timing closure. The model assumes concurrent runners, so it describes a design in which the mutex is per compute tile, not the current single mutex.

## 2. Why a Gröbner fan

For an integer program with fixed `M`, the reduced Gröbner basis of the associated toric ideal is a finite set of **improving moves**. Starting from any feasible layout and applying moves until none fits gives the optimum, for **every** demand `b`. Cost vectors that share a basis form one cone of the Gröbner fan. This is the Conti–Traverso / Sturmfels–Thomas theory.

So a regime answers: *how far can priorities drift before the way we repair a layout changes?*

The map drawn here is a 2-D slice (`α, β, γ`) of the fan in the 7-variable cost space, not the whole fan.

## 3. Results

`python3 tools/groebner-fan/fan.py` computes the regimes with Buchberger's algorithm, walks across region edges until they cover the whole weight triangle, and checks every optimum for demands up to (20, 20) against an independent dynamic program (38,808 cases, all equal).

For demand (3 short, 4 long):

| Share of weight space | Mix | Groups | Fits 8? |
|---:|---|---:|---|
| 46.3 % | `pair-narrow` + `pool4-narrow` + `pool4-wide` | 10 | no |
| 30.3 % | `pool8-mixed` | 8 | **yes** |
| 21.8 % | 4 × `pair-narrow` + `pool4-wide` | 12 | no |
| 1.6 % | 4 × `pair-narrow` + 3 × `pair-wide` | 14 | no |

- Priorities leaning to **isolation** favour pairs. Pairs cost groups the 96 MiB region does not have.
- Priorities leaning to **area** favour the single mixed pool of 8.
- A share of weight space is not a probability. It only shows how wide each answer is.

Share percentages depend on how features are scaled. The set of optimal mixes at a given priority does not depend on drawing them this way, but it does depend on the assumed costs.

## 4. Ping-pong sizing (plain scheduling arithmetic)

Let `T_run` be tenant run time, `T_s` group scrub time, `R` concurrent runners.

- One group, no ping-pong: utilisation `T_run / (T_run + T_s)`.
- Two groups, ping-pong, one runner: utilisation `min(1, T_run / T_s)`.
- Groups being scrubbed at once: `k = ⌈R · T_s / T_run⌉`; SRAM share `k / (R + k)`.

Extra spare groups cannot rescue a scrubber that is too slow. They absorb bursts, but the sustained rate is fixed by scrub throughput.

| Scrub width (bytes/clk) | `T_s` | `T_run` | 1 group | 2 groups | Scrubbing groups at `R=7` |
|---:|---:|---:|---:|---:|---|
| 64 | 196.6 µs | 50 µs | 20.3 % | 25.4 % | 28 (80 %) |
| 64 | 196.6 µs | 2 ms | 91.0 % | 100 % | 1 (12.5 %) |
| 256 | 49.2 µs | 50 µs | 50.4 % | 100 % | 7 (50 %) |
| 3072 | 4.1 µs | 50 µs | 92.4 % | 100 % | 1 (12.5 %) |
| 3072 | 4.1 µs | 2 ms | 99.8 % | 100 % | 1 (12.5 %) |

With one runner and macro-parallel scrub, the **second group buys 7.6 points of utilisation for double the SRAM**. A single large group is then usually the better use of silicon.

The price of width is peak power: the same ~15.7 µJ per 12 MiB, delivered in 4.1 µs (3.84 W) instead of 196.6 µs (0.08 W). Check this against the power grid and IR drop before committing to it. It is the assumption most likely to change the answer.

## 5. Recommendations

1. **Make scrub width a design parameter** of the chamber, derived from `S / T_run`, and put the keep-up condition `R · T_s ≤ k · T_run` into `dual_chamber_pingpong.bil` as a checked contract.
2. **Decide the concurrency model.** Either keep one `Running` chamber and drop the large `K`, or replace the global mutex with a per-compute-tile one and model-check that.
3. **Drop the dirty-page bitmap** from the constant-window design, or state what else it is for. If shorter windows are wanted, size them from a **public, declared** page quota (a chamber tier), never from what the guest touched.
4. **Keep scrub time independent of data** in wide mode: write every macro every time. With a shared scrubber, give it fixed slots so one tenant's finish time does not shift another's scrub.
5. **Correct the micro-chamber figure.** 64 KiB takes 0.512 µs at 128 B/clk, so "< 0.5 µs" needs more than 16 lanes of 64 bits.
6. **Next data to collect:** SRAM macro size and zeroing support, post-synthesis scrub-FSM and crossbar area, peak-current budget, and measured tenant run-time distribution. Then replace the assumptions in `fan.py` and rerun.

The simulator's tab 3 still assumes exactly one scrubbing group. Tab 4 shows the rate condition next to it.

## 6. Related formal work

The [Formal Papers / PaperLib](https://github.com/google-deepmind/formal-papers) collection (Lean 4, AI-generated; verify statements before relying on them) has:

- `PaperLib/RingTheory/Groebner/UniversalBasis.lean`: universal Gröbner bases.
- `PaperLib/Geometry/Convex/PolyhedralFan/WallCrossing.lean`: chambers of a polyhedral fan and a wall-crossing criterion.
- `PaperLib/Optimization/IntegerProgramming/GraverBasis.lean`: Graver bases and augmentation.
- `arXiv:2110.05385`, restricted Gröbner fans (re-embeddings of affine algebras). Not used here.

A keyword search of the collection found no work applying Gröbner fans to processor or chip layout. Nothing in this note is proved in Lean.
