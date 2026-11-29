# Requirements: bilkrnl (next arc)

**Defined:** 2026-11-28
**Core Value:** Dispose then ratify — consumable chamber digests.

## v1 Requirements (current milestone)

### Workloads

- [x] **WL-01**: Sealed policy gate with pinned golden
- [x] **WL-02**: Sealed `rev4` attested reverse
- [x] **WL-03**: Sealed `rot4` attested rotate
- [x] **WL-04**: Sealed `sum4` wrapping checksum (ALU+RAM)
- [ ] **WL-05**: Optional next sealed job (`cmp4` / `lenN` / `pack2`)

### Monitor

- [x] **MON-01**: UEFI serial line input (`read_line`)
- [x] **MON-02**: Opt-in interactive loop (`MONITOR=1`) with `help` / `blast` / `quit`
- [x] **MON-03**: Default CI path unchanged (auto-demo + halt)

### Primitives (L1)

- [x] **PRI-01**: Named PolicyStore (compile-time registry OK)
- [x] **PRI-02**: Append-only AttestationLog of ratify decisions
- [x] **PRI-03**: JobHandle naming for monitor commands

### RTL / FPGA

- [x] **RTL-01**: `docs/roadmap/1d-fpga.md` with open decisions recorded
- [x] **RTL-02**: Sibling repo stub (`bil-softcpu-rtl`) matching DEVICE/PARITY
- [x] **RTL-03**: Sim harness plan targeting PARITY digests (no stock verify dependency)

## v2 Requirements (deferred)

- Multi-slot multiplex / scheduler
- Loadable RatifySpec blobs + bil host audit
- bilOS userspace
- Board bring-up / bitstream CI

## Out of Scope

| Feature | Reason |
|---------|--------|
| In-tree vendor FPGA trees | PURPOSE / 1C non-goal |
| Enclave EFI grants | Threat model |
| SoftISA xor/shift without C port | Needs ISA extend + test-isa |

## Traceability

| Req | Phase |
|-----|-------|
| WL-04 | Phase 1 (done this session) |
| MON-* | Phase 2 |
| PRI-* | Phase 3 |
| RTL-* | Phase 4 |
