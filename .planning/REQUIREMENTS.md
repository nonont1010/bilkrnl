# Requirements: bilkrnl

**Updated:** 2026-12-01
**Core Value:** Dispose then ratify — consumable chamber digests.

## Done (arc 1: chambers → monitor → primitives → RTL plan)

- [x] **WL-01..WL-07**: Sealed SoftISA jobs policy / rev4 / rot4 / sum4 / cmp4 / lenN / pack2 with goldens (`tests/system/golden/`)
- [x] **SCP-01**: SoftCPU live opt-in — all seven jobs ratify under forked QEMU (`SOFTCPU=1 ./scripts/verify.sh --only softcpu-qemu`); stock verify unchanged
- [x] **MON-01..03**: `serial::read_line`; opt-in `MONITOR=1` loop; default CI path unchanged
- [x] **PRI-01..03**: `PolicyStore`, `AttestationLog`, `JobHandle`
- [x] **RTL-01..03**: `1d-fpga.md`, sibling stub, sim plan targeting PARITY (out-of-tree)
- [x] **BIL-01**: BilISA V1 host `BilVm` + goldens `addi42` / `pack8` / `dotpack`
- [x] **BIL-02**: Custom opcode freeze + dual-path `PolicyStore`/`job_list` (ten handles)
- [x] **BIL-03**: 3A M0 — ADR-0002 Accepted; ECALL/EBREAK, strict-decode, custom-1 reserve, XL freezes (docs-only)

## v1 — Active milestone: 3A M1 (`bilisa/2` Crucible contract)

Exit gate (from `docs/roadmap/3a-bilisa-crucible-evolution.md`): seven SoftISA workloads ratify on BilISA with the same `ExactBytes` (+ fail twins); budget / host-escape / illegal-funct fixtures.

- [ ] **M1-01**: `bil.weaken` (custom-3, funct7 `0000001`) — weaken-only; strengthen/unknown → `MissingCap`
- [ ] **M1-02**: `bil.out` / `bil.out_buf` — gated on `IoOutBounded`; all-or-nothing; charge-before-effect
- [ ] **M1-03**: `ECALL` → typed fault `EnvCall`; `EBREAK` → `Halt`
- [ ] **M1-04**: `BKART2` framing under `PATH_TAG=bilisa/2`; `tariff_id=1` flat
- [ ] **M1-05**: Seven SoftISA workloads ported with identical `ExactBytes` + fail twins
- [ ] **M1-06**: No churn to SoftISA goldens, Cap discriminants, V1 `PATH_TAG=bilisa` goldens; custom-1 stays illegal

## v1.x — Monitor polish (unscheduled; candidate first GSD phase)

Deferred in `next-arc.md` Phase 2: hex/`BIL1` paste load, softcpu backend in CLI, stepwise enclave-load/run/dispose, custom `RatifySpec` knobs. Default boot must stay auto-demo + halt.

- [ ] **MON-04**: Scope + pick a first slice (needs `/gsd-plan-phase`)

## v2 — Deferred (3A M2+ and beyond)

- M2: BilISA `EnclaveSlot`, C `bil_bilisa.c`, differential vs Spike/QEMU
- M3: large-math v2 (descriptors, int8 tile tariff, `Sha256Eq`)
- M4/M5: RTL sim / FPGA (out-of-tree)
- M6/M7: 2027 gate review (`bilisa+rvv`, `bilisa64/`, AME), ASIC-class
- Multi-slot multiplex / scheduler; loadable `RatifySpec` blobs; bilOS userspace

## Out of Scope

| Feature | Reason |
|---------|--------|
| In-tree vendor FPGA trees / bitstream in stock verify | PURPOSE / 1C non-goal |
| Enclave EFI/host pointer grants | Threat model |
| Claiming RISC-V certification / RVA23 | 3A non-goal |
| Replacing SoftISA as default before M2 exit | 3A non-goal |

## Traceability

| Req | Phase / Milestone | Status |
|-----|-------------------|--------|
| WL-*, SCP-01 | Phase 1 | Done |
| MON-01..03 | Phase 2 | Done |
| PRI-* | Phase 3 | Done |
| RTL-* | Phase 4 | Done (plan + stub) |
| BIL-01..03 | 2A + 3A M0 | Done |
| M1-* | 3A M1 | Next / in progress elsewhere |
| MON-04 | unassigned | Pending |
