# Next arc — chambers → monitor → primitives → RTL

**Status:** Plan (research 2026-11-28). Prior arc sealed in [`CHECKPOINT.md`](../CHECKPOINT.md) (`e9dabf2`).
**GSD:** Onboarded 2026-12-01 — `.planning/` refreshed; see [`onboarding/SUMMARY.md`](../../.planning/onboarding/SUMMARY.md). This doc remains a durable roadmap seed alongside GSD.

## Intent

Grow bilkrnl from “boot demo that ratifies three sealed jobs” into a **minimal chamber-centric monitor** with a few more SoftISA workloads, early **OS primitives** (still not bilOS), and an **out-of-tree RTL/FPGA** plan that mirrors `DEVICE.md` + `PARITY.md`.

## Constraints (durable)

- Dispose → `chamber_ratify` → digest; never trust “looked fine.”
- C `bil_isa.c` = sole in-tree 1C SoftISA body; Rust `softcpu` = MMIO wrap of `Vm`.
- Dual-marker greps: `chamber: RATIFIED` (space) ≠ `chamber:<name>:`.
- FPGA/RTL stays **out-of-tree**; stock `verify.sh` never requires a bitstream.
- bilOS / general-purpose OS remains a later story ([`PURPOSE.md`](../PURPOSE.md)).
- License: GPL-3.0-or-later.

## Track map

| Track | Goal | Depends on |
|-------|------|------------|
| **A — Workloads** | More sealed chamber jobs + goldens | SoftISA ops as-is (no ISA extend yet) |
| **B — Monitor** | Interactive serial REPL that drives blast/ratify | UEFI stdin; keep default auto-demo+halt for CI |
| **C — Primitives** | Named specs, attestation log, job handles (L1) | Monitor or host-first APIs |
| **D — RTL/FPGA** | Out-of-tree SoftISA+MMIO that passes PARITY | Contracts only in bilkrnl |

Tracks **A** and **D** can proceed in parallel. **B** unlocks **C**. Formal GSD phases below serialize the critical path; parallel work is called out.

---

## Phase 0 — Planning spine (optional but recommended)

**Outcome:** GSD onboarded *or* this roadmap + CHECKPOINT remain the sole tracker.

| If GSD | Artifacts |
|--------|-----------|
| Yes | `.planning/{PROJECT,REQUIREMENTS,ROADMAP,STATE}.md` seeded from this doc + PURPOSE/ARCHITECTURE |
| No | Keep updating this file + `CHECKPOINT.md` per session |

**Verify:** `test -d .planning` *or* this file + CHECKPOINT stay current after each session.

---

## Phase 1 — More chamber workloads (Track A)

**Outcome:** At least one new sealed job beyond policy/rev4/rot4 that stresses arithmetic/RAM (not just ld/out permute).

**Recommended first workload: `sum4`**
- Sealed 4 bytes → wrapping checksum Out (1 byte or short ExactBytes).
- Fail twin mutates sealed payload only.
- Ops: `ld`/`st`/`addi`/`subi`/`jz`/`jmp`/`out` + `weaken Compute`.

**Candidates (queue):** `cmp4` (multi-byte seal-eq), `lenN` (bounded emit loop), `pack2` (nibble assemble). Defer xor/shift until SoftISA extend.

**Checklist** ([`HOWTO.md`](../HOWTO.md) § sealed workload):

1. `bilkrnl-core` fixtures + `demo_*_spec`
2. `tools/bil1asm/examples/<name>_{pass,fail}.bil1.ir` + lockstep test
3. Kernel blast block + `chamber:<name>:` marker
4. Golden + `test_e2e_harness` pin + `PARITY.md` row
5. `verify.sh` softcpu-qemu greps; docs table in SOFTISA-GUIDE

**SoftCPU live (1C opt-in, not FPGA Track D):** **Done** — `SOFTCPU=1 ./scripts/verify.sh --only softcpu-qemu` greps ratify for all **seven** SoftISA chamber jobs (`policy` … `pack2`). Stock `./scripts/verify.sh` does not require the fork.

**Verify:**
```bash
./scripts/verify.sh --only chamber
./scripts/verify.sh --quick
# opt-in (fork): SOFTCPU=1 ./scripts/verify.sh --only softcpu-qemu
```

---

## Phase 2 — Minimal OS monitor (Track B)

**Outcome:** Boot can enter an interactive loop that drives chambers over serial. Default CI path remains auto-demo + halt.

**Today:** CLI is write-only banner + hardcoded blasts; `serial.rs` has no stdin; `INTERACTIVE=1` only keeps QEMU foreground.

**Vertical slice:**

1. `serial::read_line` via UEFI `SimpleTextInput`
2. `cli` loop until `quit`: `help`, `blast` (policy fixture → ratify → print decision)
3. Gate: `MONITOR=1` env/build flag or kernel arg — **off by default** so `verify.sh` unchanged
4. Keep boot auto-blasts before entering monitor (demo + interact)

**Defer:** hex/`BIL1` paste load, softcpu backend in CLI, stepwise enclave-load/run/dispose, custom RatifySpec knobs.

**Verify:**
```bash
# CI unchanged:
./scripts/verify.sh --quick
# Manual:
MONITOR=1 INTERACTIVE=1 ./scripts/run-qemu.sh
# type: help / blast / quit
```

---

## Phase 3 — Chamber OS primitives L1 (Track C)

**Outcome:** Host + kernel share thin services that wrap chamber without bypassing it.

| Primitive | Role |
|-----------|------|
| `PolicyStore` | Named `RatifySpec` + policy digest (start: compile-time registry) |
| `AttestationLog` | Append-only `(image_digest, policy_digest, artifact_digest, decision)` |
| `JobHandle` | Stable id ↔ image digest for monitor commands |
| Optional | Keep last `EnclaveResult` for explicit `chamber-ratify` after `blast` |

**Non-goals this phase:** N-slot multiplex, IPC ports, scheduler, loadable policy blobs from disk, bilOS.

**Verify:** unit tests for store/log; monitor commands `jobs` / `log` (or host-only first); `./scripts/verify.sh --quick`.

---

## Phase 4 — RTL plan + sim skeleton (Track D)

**Outcome:** Sibling repo (e.g. `bil-softcpu-rtl/`) with a SoftISA+MMIO plan that targets existing contracts; first sim vectors green optional.

**Prerequisite (1C):** **SoftCPU live closed** — all seven SoftISA chamber workloads ratify under opt-in `SOFTCPU=1` (Phase 1). **Still open in sibling:** Verilator TB that matches pinned `PARITY.md` digests (today: MMIO presence smoke only).

**In bilkrnl (docs only):**
- [`docs/roadmap/1d-fpga.md`](1d-fpga.md) — board TBD, bus TBD, seven chamber fixtures as sim exit bar; reduced `HW_CAPS.max_pages` allowed early; **SoftISA before** 3A M4 BilISA RTL
- Cross-link from `1c-softcpu.md` item 6

**Out-of-tree layout:**
```text
rtl/     SoftISA core + MMIO + SHA-256
tb/      Verilator/cocotb + PARITY fixtures
sim/     build
synth/   Yosys/nextpnr or vendor (later)
docs/    VERSION, HW_CAPS limits, bus map
```

**Phases inside D:**
1. **Sim** — SV core from `bil_isa.c` semantics; MMIO = `DEVICE.md`; pass PARITY digests
2. **Synth** — open tools; architectural step may be multi-cycle microseq if MMIO observable behavior matches
3. **Board** — mmap aperture so MAGIC probe works; then guest/driver; keep opt-in like `SOFTCPU=1`

**Open decisions (record in 1d-fpga.md):** AXI-Lite vs Wishbone; LiteX vs bare SoC; SHA-256 soft vs hard; early BRAM page cap; LICENSE alignment.

**Verify (when repo exists):** RTL sim vs pinned `PARITY.md` digests — **not** part of stock bilkrnl `verify.sh`.

---

## Phase 5 — Converge & demo (optional)

**Outcome:** One narrative demo: boot → monitor → run `sum4` (and prior jobs) → attestation log lines; docs show RTL sibling status.

**Verify:** scripted serial expect *or* documented manual script; docs hub + CHECKPOINT update; push.

---

## Suggested parallelization

```text
Week-ish A:  Phase 1 (sum4)          ║  Phase 4 docs + sibling scaffold
Week-ish B:  Phase 2 (monitor)       ║  Phase 4 sim vectors (out-of-tree)
Week-ish C:  Phase 3 (L1 primitives) ║  RTL continues independently
```

Critical path for “interact with blast chambers”: **Phase 2**. Critical path for “OS around chambers”: **2 → 3**. Workloads and RTL do not block the monitor.

---

## GSD recommendation

| Question | Answer |
|----------|--------|
| Onboarded? | **Yes** (2026-12-01) — `.planning/` refreshed (codebase map, PROJECT/REQUIREMENTS/ROADMAP/STATE, `onboarding/SUMMARY.md`); docs here remain source of truth. M1 not claimed done. |
| Would it help? | **Yes** for this multi-track arc — STATE/ROADMAP/phase plans, parallel workstreams, resume without CHECKPOINT archaeology. |
| Cost | One onboard pass (map → ingest PURPOSE/ARCHITECTURE/this doc → PROJECT/REQUIREMENTS/ROADMAP/STATE). |
| Alternative | Stay CHECKPOINT + this roadmap (worked for SoftISA/rot4 arc). |

**Recommendation:** GSD Phase 0 done. Prefer `/gsd-plan-phase` for residual monitor polish (MON-04) only if needed; critical path remains **3A M1**. Phase 1 workloads shipped (`sum4`/`cmp4`/`lenN`/`pack2`).

---

## BilISA / Crucible evolution (Track E)

Parallel to SoftISA monitor/primitives: staged ISA + µarch plan in  
[`3a-bilisa-crucible-evolution.md`](3a-bilisa-crucible-evolution.md) (research 2026-11-30).  
Default next on that track: **M0** (ADR-0002 + doc freezes), then **M1** (`bilisa/2` weaken/out).

---

## Immediate next actions (pick)

1. **3A M0 / M1** — Crucible contract hardening ([`3a-bilisa-crucible-evolution.md`](3a-bilisa-crucible-evolution.md)).
2. ~~**Onboard GSD** — Phase 0; then plan-phase monitor + primitives.~~ **Done** (2026-12-01) — see `.planning/onboarding/SUMMARY.md`; monitor + primitives already landed.
3. **PARITY sim vectors in sibling** — Phase 4; docs + scaffold landed ([`1d-fpga.md`](1d-fpga.md), [bil-softcpu-rtl](https://github.com/nonont1010/bil-softcpu-rtl)); BilISA RTL remains 3A **M4** later.
4. **Monitor vertical slice** — Phase 2 (largest guest UX jump).
5. ~~**SoftCPU live** — optional `SOFTCPU=1` for SoftISA greps.~~ **Done** (seven chamber jobs; see Phase 1 note).

Default recommendation if doing one thing next: **(1) 3A M1** or **(4) monitor**, depending on ISA vs UX priority.