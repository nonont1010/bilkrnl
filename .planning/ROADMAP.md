# Roadmap: bilkrnl next arc

## Overview

Grow from boot-demo sealed jobs into an interactive chamber monitor, L1 OS primitives around blast chambers, and an out-of-tree SoftISA RTL/FPGA track — without breaking stock verify or digest contracts. Detail: `docs/roadmap/next-arc.md`.

## Phases

- [x] **Phase 1: More chamber workloads** — ship `sum4` (+ goldens/markers)
- [x] **Phase 2: Minimal OS monitor** — `MONITOR=1` serial REPL (`help`/`blast`/`quit`)
- [x] **Phase 3: Chamber OS primitives L1** — PolicyStore, AttestationLog, JobHandle
- [x] **Phase 4: RTL/FPGA plan + sibling stub** — `1d-fpga.md` + `bil-softcpu-rtl` (+ sim skeleton)
- [x] **Phase 5: Converge demo** (optional) — monitor + sum4 + attestation log narrative

## Phase Details

### Phase 1: More chamber workloads
**Goal**: Sealed ALU/RAM workload beyond permute-only jobs  
**Depends on**: Nothing  
**Requirements**: WL-04  
**Success Criteria**:
  1. `chamber:sum4: RATIFIED` with pinned golden under host e2e
  2. `./scripts/verify.sh --quick` green
**Plans**: Done this session (`sum4`)

### Phase 2: Minimal OS monitor
**Goal**: Interactive serial control of blast chambers  
**Depends on**: Phase 1 (nice-to-have; not hard)  
**Requirements**: MON-01, MON-02, MON-03  
**Success Criteria**:
  1. With `MONITOR=1`, guest stays in loop until `quit`
  2. `blast` ratifies policy fixture and prints decision
  3. Stock verify still auto-halts without monitor

### Phase 3: Chamber OS primitives L1
**Goal**: Named specs + attestation log wrapping chamber  
**Depends on**: Phase 2  
**Requirements**: PRI-01, PRI-02, PRI-03  
**Success Criteria**:
  1. Monitor (or host tests) can list jobs / append log entries
  2. Dispose→ratify path unchanged

### Phase 4: RTL/FPGA plan + sibling stub
**Goal**: Document FPGA path; scaffold out-of-tree RTL repo  
**Depends on**: Nothing (parallel with 2–3)  
**Requirements**: RTL-01, RTL-02, RTL-03  
**Success Criteria**:
  1. `docs/roadmap/1d-fpga.md` exists and links from 1C
  2. Sibling stub references DEVICE.md / PARITY.md
  3. Stock bilkrnl verify does not require RTL

### Phase 5: Converge demo (optional)
**Goal**: One narrative demo tying monitor + workloads + log  
**Depends on**: Phases 2–3  
**Requirements**: —  
**Success Criteria**: Documented manual or scripted serial expect

## Parallelization

Phases **1** and **4** independent. **2 → 3** critical path for interactive OS-around-chambers.

## Next milestone: 2A BilISA / Crucible

Detail: [`docs/roadmap/2a-bilisa-crucible.md`](../docs/roadmap/2a-bilisa-crucible.md).

- [x] Phase 0 — ADR-0001 Accepted + Crucible glossary
- [x] Phase 1 — BilISA RV32I subset doc
- [x] Phase 2 — XL_GFX sketch
- [x] Phase 3 — XL_SYS sketch
- [x] Phase 4 — Host interpreter stub + bilvis mode (`BilVm`, `bilisa_addi42`)
- [x] Phase 5 — First sealed BilISA crucible fixture + golden (`addi42`, PATH_TAG=bilisa)
- [x] Follow-on — Freeze custom-0..3 opcode table (`bilisa-rv32i.md` §6)
- [x] Follow-on — Dual-path PolicyStore / `job_list` for `bilisa_addi42`
