# Critique and Roadmap

A security design earns trust partly by saying plainly where it fails. This chapter collects the objections, separating those about the idea from those about the current code.

## Objections to the idea

### "Confidential computing already exists"

Intel TDX, AMD SEV-SNP and GPU confidential computing run unmodified software today. Crucible cannot host Linux or a deep-learning framework and should not be presented as a substitute. What it offers that they do not is a very small trusted base and **bit-exact reproducible results**: a verifier can recompute the answer. That is a narrower product.

### "The host is still a speculative CPU"

It is, and this is the largest unprotected surface. Parsing, scheduling, networking and drivers on a conventional processor see the plaintext before it enters and after it leaves. A chamber does not change that. The notes propose moving sensitive non-numeric work into small control chambers, encrypting end to end so the host routes only ciphertext, and keeping the driver minimal. None is built.

### "A digest is not attestation"

Correct. The artifact digest is an unkeyed hash. Anyone who can run the same image can compute it, and a malicious host can simply print it. It detects *disagreement* between honest implementations. It does not prove to a remote party that a particular piece of hardware ran anything. That would need a device key, a signature over the digest and a freshness value from the verifier to prevent replay. There is no signing anywhere in either repository, and the kernel's attestation log is an in-memory list of 32 records that drops new entries when full.

### "No speculation does not mean no side channels"

The tariff is public and depends on which instructions ran. A guest that branches on a secret leaks it through `cycles`, which is part of the digest, and through wall-clock time. Loads and stores at secret addresses still differ on banked memory. Power and electromagnetic emission are not addressed at all. A constant-time discipline for guest code, or a tariff mode that pads to a declared bound, would be needed before claiming confidentiality against a measuring adversary.

### "Models are not silicon"

The proofs are about abstractions; the parity is in simulation; the timing is a tool's estimate. Equivalence checking between RTL and netlist, clock-domain analysis and testing on parts are all ahead.

### "Pinned floating point leaves performance behind"

It gives up fused multiply-add and free reduction order. The integer tensor path gives up nothing, and carries the arithmetic-heavy work. A future profile could require fusion; it must not merely permit it.

## Defects and gaps found while writing this book

These come from reading the sources and re-running the checks on 2026-12-25. They are recorded here so they are not forgotten, and none of them has been fixed as part of this writing.

| Finding | Effect | Status of evidence |
|---|---|---|
| The SoftISA `EnclaveSlot` zeroizes a **copy** of guest memory; the live interpreter's memory and output buffer are freed without being overwritten | The "dispose zeroes RAM" statement is stronger than the code for SoftISA. The BilISA slot does clear the live machine | From reading `slot.rs`, whose own comment says so. Not demonstrated by a test |
| The SoftISA artifact digest does not bind the fault kind | Two runs that fail differently with the same output and cycle count are indistinguishable | From the digest layout |
| `bil verify` refutes guard totality in `enclave_chamber.bil` and `softisa_step.bil`; the gate runs only `check` and `model-check` | Two specifications do not pass their proof step | Observed; the cause is unconfirmed (Chapter 8) |
| Some sealed jobs never emit their numeric result (`bilisa_dotpack`) | A wrong computation would not change the artifact digest | From the job definition |
| The policy digest does not bind the output predicate or the allowed exits | A consumer cannot tell from it which acceptance rule was applied | From the digest layout |
| Statements in `ADR-0003` and `bilisa-rv32i.md` predate the code | A reader may believe features are missing that exist | Compared with the sources |
| No continuous integration | "Green" is a claim about one run on one machine | — |

The first is the most important. It is also small to fix: overwrite the live machine's buffers before dropping it, as the BilISA slot already does, and add a test that inspects them.

## Roadmap

The repository's milestone plan for BilISA ([`3a-bilisa-crucible-evolution.md`](../roadmap/3a-bilisa-crucible-evolution.md)):

| Milestone | Content | State |
|---|---|---|
| M0–M1 | Specification and `bilisa/2` | Done |
| M2 | Lifecycle and a C second body | Done in part |
| M3 | Tensor tariff and goldens | Done in part |
| M4 | RTL simulation of BilISA | Done in part |
| M5 | Banked memory, zeroize, synthesis | Done in part; no board |
| M6 (about 2027 Q3) | Go/no-go decision on sealing `bilisa64/` and vector extensions | Open |
| M7 | ASIC-class features: dual issue, parallel zeroize, out-of-order only behind a dispose fence | Open |

![Roadmap context: the current architecture](../assets/examples/bilisa-architecture.svg)

## What to do next

In the order this author would take them.

1. **Close the SoftISA zeroize gap**, with a test that fails today.
2. **Run `bil verify` in the gate**, and either fix or explain the two refutations.
3. **Put a physical board on a desk.** The simulation chain is as complete as simulation can make it.
4. **Cut the memory-read timing path** and measure across several seeds.
5. **Decide the concurrency model** before any further chamber-pool analysis.
6. **Design attestation**: keys, signatures and freshness, or state permanently that the digest is a parity check and nothing more.
7. **Turn on continuous integration**, with every skip visible.

Items 1, 2 and 6 matter more than any new instruction. The project's distinctive asset is that its claims can be checked. That asset is only as good as its least accurate sentence.
