# Appendix G: Glossary

**ADR.** Architecture decision record, under `docs/adr/`.

**Arena.** The chamber's flat guest memory, addressed from zero.

**Artifact digest.** SHA-256 over a fixed byte string describing a finished run. Not a signature.

**`BIL1`, `BI32`.** The image headers for SoftISA and BilISA.

**`bil`.** Bounded Invariant Logic, a separate host-side language and checker.

**BilISA.** The RV32I-compatible instruction set with Crucible extensions.

**Blast chamber.** An older name for Crucible.

**`BKART2`, `BKART64D`.** Framing of the artifact bytes for `bilisa/2` and the 64-bit draft.

**Body.** One implementation of an instruction set: Rust, C or RTL.

**Capability.** The level that says what a guest may do: `None`, `Compute` or `IoOutBounded`.

**Chamber.** The isolated memory and machine state of one run.

**Crucible.** The isolation model: load, run, dispose, ratify, digest.

**Dispose.** Destroying a run's mutable state.

**Draft.** Unsealed; may change without notice.

**End-state digest.** A test-only digest of registers, `pc` and memory before dispose.

**Golden.** A pinned expected value checked by a test.

**Lockstep.** Running two bodies on the same inputs and comparing results.

**Path tag.** The name of a separately pinned behaviour, such as `bilisa/2`.

**Ratify.** Checking a result against a rule chosen by the consumer.

**Residue.** State left over from an earlier run.

**Sealed.** Fixed by goldens; changes require a new identifier.

**SoftISA.** The eleven-operation accumulator instruction set the kernel runs by default.

**Tariff.** The rule that assigns `cycles` to instructions, identified by `tariff_id`.

**TCB.** Trusted computing base: what must be correct for the guarantees to hold.

**Tile.** The `M × N × K` unit of tensor work.

**Zeroize.** Overwriting state with zero; `ZERO_VERIFIED` reports that it was done.
