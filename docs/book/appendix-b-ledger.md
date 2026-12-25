# Appendix B: Verification Ledger

What can be run, what it checks, and what was run for this book.

## B.1 The gate

`./scripts/verify.sh` was run on 2026-12-25 on the `8d54051` sources and ended `ALL GREEN`. `--quick` and `--only` select subsets. The formal stages print `SKIP` if `bil` or `lake` is not found; on this run they were found.

## B.2 Numbered test cases

| ID | Tier | Subject |
|---|---|---|
| TC-01 | System | Boot and chamber ratification end to end |
| TC-02 | System | Command-line path yields the same policy digest |
| TC-03 | Unit | Cycle budget |
| TC-04 | Unit | Output budget |
| TC-05 | Unit | Linear address space bounds |
| TC-06 | Security | Malformed images rejected |
| TC-07 | Unit | ISA faults |
| TC-08 | Security | No host escape |
| TC-09 | Unit | Capability ordering |
| TC-10 | Integration | Dispose, idempotent |
| TC-11 | Unit | Single-flight chamber |
| TC-12 | Torture | Killed QEMU is not reported as success |
| TC-13 | Unit | Ratification predicates |
| TC-14 | Integration | Zeroization |
| TC-15 | Performance | Cycle ratchet |
| TC-16 | System | Ratify gate over the serial log |

Two limits are worth stating. TC-12 kills QEMU 0.3 s after start, so it shows that an early kill leaves no success markers, not that every interruption point is safe. TC-14 does not inspect the live SoftISA interpreter's memory (Chapter 12).

## B.3 Opt-in checks outside the gate

| Command | Compares | Run for this book |
|---|---|---|
| `bil verify` on each `specs/bil/*.bil` | SMT function contracts | Yes; two files have refuted obligations |
| `lake build` in `specs/lean` | Lean proofs | Yes; built, no `sorry` |
| `make -C sim <bilisa targets>` (RTL repository) | RTL simulation against vectors | Yes; eight targets, all passed |
| `make -C synth ecp5-pnr` (RTL repository) | Area and timing estimate | Yes; Chapter 10 |
| `scripts/bilisa-spike-diff.sh`, `bilisa-qemu-diff.sh` | BilISA against Spike and QEMU | No; results quoted from `PARITY.md` |
| `scripts/bilisa64-ref-diff.sh` | RV64 draft against Spike and QEMU | No; results quoted from `PARITY.md` |
| `scripts/bilisa-board-bridge.sh` | QEMU to RTL over TCP and LiteX | No; results quoted from the handoff log |

## B.4 Regenerating this book's computed appendices

```bash
CARGO_TARGET_DIR=target/book-gen \
  cargo run -q --manifest-path tools/book-gen/Cargo.toml -- . --check
```

With `--check` the command fails if the committed appendices no longer match what the interpreters produce. `scripts/build-book.sh` runs it before rendering.
