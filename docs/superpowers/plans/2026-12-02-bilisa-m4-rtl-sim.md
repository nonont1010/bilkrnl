# 3A M4 — BilISA RTL simulation (out of tree)

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or executing-plans.

**Goal:** In the sibling [bil-softcpu-rtl](https://github.com/nonont1010/bil-softcpu-rtl) repo, add an in-order RV32I **BilISA** core path (retire-time tariff accounting, streaming SHA, scalar XL_SYS stub) with Verilator TB lockstep vs C `bil_bilisa` / pinned `bilisa/2` digests. SoftISA path must stay green.

**Architecture:** SoftISA MMIO device remains the default sibling product. BilISA may share SHA/RAM/MMIO patterns but must not break SoftISA `make -C sim parity` / `make -C synth`. Prefer a parallel `rtl/bil_bilisa_*` + `tb` suite (`make -C sim bilisa-parity` or similar). DPI vs C optional if pure vector digests land first.

**Tech Stack:** SystemVerilog, Verilator, existing SoftISA SHA/MMIO patterns; bilkrnl fixtures read-only from `../bilkrnl`.

## Global Constraints

- Stock bilkrnl `verify.sh` **never** requires BilISA RTL.
- SoftISA PARITY/synth suites stay green.
- SoftISA remains bilkrnl product default (ADR-0003).
- Start with `tariff_id=1` `bilisa/2` SoftISA-port fixtures (`v2_*`); XL/`tariff_id=2` stub or subset OK if timeboxed.
- Exclusive ownership of sibling BilISA RTL files; bilkrnl changes limited to docs/CHECKPOINT/1d-or-3a cross-links (separate small commit/PR if needed).

## Exit gate

1. Verilator suite green for a documented set of `bilisa/2` vectors (prefer all seven SoftISA-port pass + key units), digests match bilkrnl goldens / C body.
2. SoftISA `parity` + `synth` still green.
3. Docs in sibling + bilkrnl CHECKPOINT/3a mark M4 Done or honest partial (XL stub noted).

## Tasks

### Task 1: Scaffold BilISA RTL + TB
- Add `rtl/bil_bilisa_*.sv` (core + accounting + SHA reuse), top, Makefile targets.
- Commit in sibling.

### Task 2: Vector ingest from bilkrnl `v2_*`
- Generator or checked-in vectors for pass workloads + exit fixtures as capacity allows.
- Digests/BKART2 checks.

### Task 3: Lockstep / parity green
- `make -C sim bilisa-parity` (name flexible) green; SoftISA suites still green.

### Task 4: XL_SYS scalar stub (optional / partial OK)
- Minimal custom-2 stub or illegal with docs.

### Task 5: bilkrnl hub note
- Update `docs/roadmap/3a-bilisa-crucible-evolution.md` M4 status + CHECKPOINT next→M5 or leftovers.
- Stock verify unchanged.

## Parallel (other agents)

- XL_GFX → C port in bilkrnl
- SoftISA Phase C board docs / pins
- ADR-0003 refresh post-M3
- Spike expand / multi-page C
- Diagrams M3 refresh
