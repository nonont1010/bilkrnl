# Critique and Roadmap

A security design earns trust partly by saying plainly where it fails. This chapter collects the objections, separating those about the idea from those about the current code.

## Objections to the idea

### "Confidential computing already exists"

Intel TDX, AMD SEV-SNP and GPU confidential computing run unmodified software today. Crucible cannot host Linux or a deep-learning framework and should not be presented as a substitute. What it offers that they do not is a very small trusted base and **bit-exact reproducible results**: a verifier can recompute the answer. That is a narrower product.

### "The host is still a speculative CPU"

It is, and this is the largest unprotected surface. Parsing, scheduling, networking and drivers on a conventional processor see the plaintext before it enters and after it leaves. A chamber does not change that. The notes propose moving sensitive non-numeric work into small control chambers, encrypting end to end so the host routes only ciphertext, and keeping the driver minimal. None is built.

### "A digest is not attestation"

Correct. The artifact digest is an unkeyed hash. Anyone who can run the same image can compute it, and a malicious host can simply print it. It detects *disagreement* between honest implementations. It does not prove to a remote party that a particular piece of hardware ran anything. That would need a device key, a signature over the digest and a freshness value from the verifier to prevent replay. The kernel crate can attach an HMAC-SHA256 quote with a key id and nonce (`AttestationQuote`), which helps only a verifier that holds the same key. There is no public-key signature, and the kernel's attestation log is an in-memory list of 32 records that drops new entries when full.

### "No speculation does not mean no side channels"

The tariff is public and depends on which instructions ran. A guest that branches on a secret leaks it through `cycles`, which is part of the digest, and through wall-clock time. Loads and stores at secret addresses still differ on banked memory. Power and electromagnetic emission are not addressed at all. A constant-time discipline for guest code, or a tariff mode that pads to a declared bound, would be needed before claiming confidentiality against a measuring adversary.

### "Models are not silicon"

The proofs are about abstractions; the parity is in simulation; the timing is a tool's estimate. Equivalence checking between RTL and netlist, clock-domain analysis and testing on parts are all ahead.

### "Pinned floating point leaves performance behind"

It gives up fused multiply-add and free reduction order. The integer tensor path gives up nothing, and carries the arithmetic-heavy work. A future profile could require fusion; it must not merely permit it.

## Defects and gaps found while writing this book

These come from reading the sources and re-running the checks on 2026-12-25.

### Fixed since

| Finding | Fix |
|---|---|
| The SoftISA `EnclaveSlot` zeroized a copy of guest memory and freed the live buffers unwiped | The slot keeps the live machine and zeroizes it |
| Outgrown output buffers, and slots dropped without `dispose`, were freed with guest data in them | Wiped before release; zeroized on drop |
| `bil verify` refuted three obligations, and the gate did not run it | Ranges stated as preconditions; `verify` added to the gate |
| Statements in `ADR-0003` and `bilisa-rv32i.md` predated the code | Datasheet corrected; dated note added to the ADR |
| Sealed SoftISA digests do not bind the fault kind | `BKART1V2` and `BKART3` added, in Rust and C |
| `bilisa_dotpack` never emits its numeric result | `bilisa2_dotpack` added, which emits and ratifies it |
| The policy digest does not bind the output predicate or the allowed exits | `BKPOL2` added |

### Still open

| Finding | Effect | Status of evidence |
|---|---|---|
| Ratification, the attestation log and every pinned golden still use the earlier framings | The stronger binding is available but is not what a consumer gets by default | From the call sites |
| The hardware model computes only the earlier framings | A hardware run cannot be compared under `BKART1V2` or `BKART3` | From the RTL |
| Attestation has a local HMAC quote only | A verifier must share the key; there is no public-key signature or hardware root | From `attestation.rs` |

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

1. **Decide where the gate runs.** `scripts/local-ci.sh` and git hooks run it locally; nothing runs it for a contributor who skips them.
2. **Move consumers to the versioned digests**, starting with the attestation log, and decide when the earlier ones are retired.
3. **Extend attestation** from a shared-key quote to signatures and freshness a third party can check.
4. **Put a physical board on a desk.** The simulation chain is as complete as simulation can make it.
5. **Cut the memory-read timing path** and measure across several seeds.
6. **Decide the concurrency model** before any further chamber-pool analysis.

The first three matter more than any new instruction. The project's distinctive asset is that its claims can be checked. That asset is only as good as its least accurate sentence.
