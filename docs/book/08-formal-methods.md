# Host-Side Formal Methods: `bil`, Lean 4, and `bil1asm`

Testing shows that particular inputs behave. The formal material in the repository tries to say something about *all* inputs. It does so on **models**, written separately from the code, and the gap between a model and the code is the single most important thing to understand about it.

None of these tools is linked into the kernel or required to build it.

## Bounded Invariant Logic

[`bil`](https://github.com/bsommers/bil) is a separate language for guarded-command programs and state machines, with a model checker and an SMT back end. The repository has six specifications.

| File | Models | Main properties |
|---|---|---|
| `enclave_chamber.bil` | The lifecycle | Ratify only after dispose; disposed implies memory zero and capability none |
| `chamber_ratify.bil` | The five-check ratification | Exact rejection order; a digest only when ratified |
| `softisa_step.bil` | The SoftISA step | Charge-first cycle accounting; capabilities only weaken; the host is never touched |
| `host_bus_zeroize.bil` | The device's bus protocol | No load while busy; no result read early; ratify only after zeroize completes |
| `cap_lattice.bil` | A richer capability set | No escalation of any component; dispose clears all |
| `dual_chamber_pingpong.bil` | Two chambers sharing compute | Mutual exclusion; no residue; constant-length scrub |

A specification contains **state-machine invariants**, explored exhaustively by the model checker over small finite bounds, and **function contracts**, discharged by the SMT solver.

### What the gate runs, and what it does not

`verify.sh` runs `bil check` and `bil model-check` on all six files. It does **not** run `bil verify`, the step that proves the function contracts, even though several files name it in their headers. On 2026-12-25 it was run separately with `bil` 0.7.1:

| Specification | `model-check` (in the gate) | `verify` (not in the gate) |
|---|---|---|
| `cap_lattice` | Verified | Passed |
| `chamber_ratify` | Verified | Passed with `--allow-bounded` |
| `dual_chamber_pingpong` | Verified | Passed |
| `host_bus_zeroize` | Verified | Passed |
| `enclave_chamber` | Verified | **One obligation refuted** |
| `softisa_step` | Verified | **Two obligations refuted** |

The three refutations are all the same kind: *guard totality* for the functions `can_weaken` (in both files) and `rank`. Each branches over the three capability constructors, and as written the guards appear to cover every case, so the likeliest explanation is that the tool's solver encoding lacks the fact that there are no other constructors. That explanation is a reading of the source and has **not** been confirmed with the tool's authors. Until it is, the honest statement is that two files do not pass `bil verify`.

### Reading a model's claims

`softisa_step.bil` represents the accumulator as 0 or 1 and pages as a small count. It can establish that the accounting *protocol* is right: the charge happens first, output needs a capability, a host-shaped opcode changes nothing. It cannot establish anything about 8-bit arithmetic.

`dual_chamber_pingpong.bil` is similar. Its constant-length scrub invariant shows that in the model the window never shortens with fewer dirty pages. The accompanying function `padded_scrub_clocks_8bank` is *defined* as `max_pages × 64`, so "the duration is independent of the dirty count" follows from the definition. It is a useful statement of a design requirement. It is not evidence that any hardware meets it. Likewise the contract `rotating_pool_active_banks` proves that `k − 1` is at least three quarters of `k` when `k ≥ 4`: arithmetic, not a property of a memory system.

## Lean 4

[`specs/lean/`](../../specs/lean/) holds three files that build with `lake` and contain no `sorry` and no added axioms.

**`CapLattice.lean`** generalizes the capability chain to a vector (compute, output, tensor, graphics, atomic add, tile volume, pulse count), proves the lattice laws, shows the three-level chain embeds in it order-preservingly, and proves that no sequence of weakening steps, of any length, increases any component. It also proves that the 16-byte descriptor window and the tile's element-address arithmetic cannot wrap.

**`BusIrqRefinement.lean`** proves that an asynchronous device with polling and interrupts refines the simple synchronous contract: every step either changes nothing visible or matches one atomic step. It holds for any cycle budget and any zeroize length, which lifts the bounded model in `host_bus_zeroize.bil` to unbounded sizes, and it proves that zeroization terminates in exactly `k + 1` steps.

**`XlGfxPinnedFp.lean`** treats the floating-point operations abstractly and proves that scalar, 2-lane, 4-lane and arbitrary chunked implementations give the same results when the reduction order is fixed, including with overlapping buffers in `madd4`. It also constructs a counterexample showing that an unpinned reduction order can diverge.

The hardware repository has its own Lean development: the pipelined core's refinement, a compression-state optimization in SHA-256, output-buffer banking, and the array and memory tiling of the tensor engine (Chapter 10).

The abstraction boundary is again the thing to watch. The floating-point file takes the operations as parameters and proves facts about their arrangement. It does not show that a given compiler emitted separate multiply and add instructions.

## `bil1asm`: programs from a specification

`tools/bil1asm` assembles SoftISA from a small text form and can also *lower* a restricted `bil` program to a sealed image. When given a `.bil` file it first runs `bil verify`, then takes the compiler's stack bytecode and translates it.

It has a firm boundary: it never emits the host-shaped opcodes, and its output gets **no extra trust**. A lowered image goes through the same load, run, dispose and ratify path as a hand-written one. The proof about the source does not travel with the bytes, and the design does not pretend it does.

The relationship the project aims for is stated in [`PURPOSE.md`](../PURPOSE.md): `bil` proves the policy; `bilkrnl` enforces it at boot. Enforcement does not depend on the proof being right.

## `bilvis`

`tools/bilvis` is a local web debugger that steps the real `bilkrnl-core` interpreters, showing the accumulator or registers, then disposes and ratifies in the required order. It is a teaching and debugging tool, not part of the trusted path. Its default listen address is `0.0.0.0`; pass `--host 127.0.0.1` on a shared network.

## Layers of evidence

| Layer | Strength | Gap |
|---|---|---|
| Unit and golden tests | The real code, chosen inputs | Only those inputs |
| Lockstep and references | The real code, thousands of inputs | Shared assumptions |
| Model checking | All interleavings of a small model | Model is not the code; bounds are small |
| SMT contracts | All values of a pure function | Function is not the code |
| Lean | Unbounded, machine-checked | Abstract objects |

No layer connects a Lean theorem or a `bil` invariant to the Rust source mechanically. The `bil` tool can emit Verus, a verifier for Rust, but the repository does not use that path for the kernel. Closing that gap, even for one function such as `chamber_ratify`, would be the most valuable next step in this chapter's subject.
