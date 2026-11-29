# Execute plan — Phase 3 L1 + RTL sim (parallel)

**Saved:** 2026-11-28  
**Status:** DONE (both tracks landed; uncommitted)  
**Parent:** [`next-arc.md`](next-arc.md) · GSD Phase 3 + Phase 4 sim follow-on  
**Checkpoint:** [`CHECKPOINT.md`](../CHECKPOINT.md)

## Goal

Ship **Chamber OS primitives L1** in `bilkrnl` and the first **RTL sim skeleton** in sibling `bil-softcpu-rtl`, in parallel, without breaking stock `verify.sh` or digest contracts.

## Track split (parallel)

| Track | Repo | Owns | Does not touch |
|-------|------|------|----------------|
| **A — L1 primitives** | `/home/bill/src/os/bilkrnl` | `bilkrnl-core` primitives + monitor `jobs`/`log` | `bil-softcpu-rtl/**`, SoftISA opcodes, PARITY digests |
| **B — RTL sim** | `/home/bill/src/os/bil-softcpu-rtl` | SV core/MMIO stubs + Verilator/cocotb harness | `bilkrnl/**` source (read contracts only) |

**Integration (main thread only):** after both return — run `./scripts/verify.sh --quick`, update CHECKPOINT/STATE, optionally commit.

---

## Track A — Phase 3 L1 primitives (PRI-01..03)

### Outcome

Host + kernel share thin services wrapping chamber (no bypass of dispose→ratify).

| Primitive | Role |
|-----------|------|
| `PolicyStore` | Named `RatifySpec` + policy digest (compile-time registry OK) |
| `AttestationLog` | Append-only `(image_digest, policy_digest, artifact_digest, decision)` |
| `JobHandle` | Stable id ↔ image digest for monitor commands |

Optional: keep last `EnclaveResult` for explicit `chamber-ratify` after `blast`.

### Non-goals

N-slot multiplex, IPC, scheduler, loadable policy blobs, bilOS, SoftISA opcode changes.

### Implementation sketch

1. New module(s) under `bilkrnl-core/src/` (e.g. `policy_store.rs`, `attestation.rs`, `job.rs`) — `no_std` + `alloc` as existing core.
2. Compile-time registry of named fixtures already used by boot (`policy`, `rev4`, `rot4`, `sum4`) with stable string ids / handles.
3. `AttestationLog`: fixed-capacity ring or growable vec (bounded); append on each successful/failed ratify from monitor/`blast` path.
4. Wire monitor (`kernel/src/cli.rs`, `#[cfg(feature = "monitor")]`): add `jobs` and `log` commands; keep `blast`/`help`/`quit`.
5. Unit tests in core; stock verify must stay green **without** `monitor` feature.

### Acceptance

- [x] PRI-01: PolicyStore lookup by name returns `RatifySpec` (+ digest)
- [x] PRI-02: AttestationLog append + iterate; unit tests
- [x] PRI-03: JobHandle list exposed via monitor `jobs`
- [x] Monitor `log` prints recent attestation lines
- [x] Dispose→`chamber_ratify` path unchanged (no trust bypass)
- [x] `./scripts/verify.sh --quick` green

### Verify

```bash
cd /home/bill/src/os/bilkrnl
cargo test -p bilkrnl-core
./scripts/verify.sh --quick
# manual: MONITOR=1 INTERACTIVE=1 ./scripts/run-qemu.sh → jobs / log / blast / quit
```

---

## Track B — RTL sim skeleton (`bil-softcpu-rtl`)

### Outcome

Out-of-tree SoftISA+MMIO stubs targeting `DEVICE.md` + first PARITY vectors; **not** part of bilkrnl stock verify.

### Contract sources (read-only from bilkrnl)

- `/home/bill/src/os/bilkrnl/softcpu/DEVICE.md`
- `/home/bill/src/os/bilkrnl/softcpu/PARITY.md`
- `/home/bill/src/os/bilkrnl/docs/roadmap/1d-fpga.md`
- Pin tip in `CONTRACTS.md` (currently bilkrnl `5186ed8`; refresh if needed)

### Implementation sketch

1. `rtl/bil_softcpu_mmio.sv` — register file matching DEVICE offsets (MAGIC/VERSION/STATUS/CMD stubs OK).
2. `rtl/bil_softisa_core.sv` — minimal core stub or decode skeleton (full ISA not required day-one if MMIO STATUS/MAGIC probe works).
3. `tb/` Verilator (preferred) or cocotb: assert MAGIC=`0x314C4942`, VERSION=`0x0001_0000`; smoke STATUS idle.
4. Optional stretch: drive halt fixture from PARITY if feasible; otherwise document next vectors.
5. `sim/` Makefile or script; `README` how to build/run.
6. Do **not** claim full PARITY digests until SHA-256 + run path exist.

### Acceptance

- [x] SV modules present under `rtl/`
- [x] At least one automated sim that probes MAGIC/VERSION (blocked locally: Verilator not installed; script fails clearly with install hint)
- [x] README / tb docs explain how to run
- [x] `CONTRACTS.md` still pins bilkrnl tip used for the claim (`f5bebc9`)
- [x] No changes required inside bilkrnl for stock verify

### Verify

```bash
cd /home/bill/src/os/bil-softcpu-rtl
# whatever the track adds, e.g.:
make -C sim smoke || ./sim/run-smoke.sh
```

---

## Constraints (both tracks)

- Dispose → `chamber_ratify` → digest; never trust “looked fine.”
- Dual-marker greps unchanged: `chamber: RATIFIED` ≠ `chamber:<name>:`.
- Monitor remains compile-time opt-in (`monitor` feature).
- RTL stays out-of-tree; stock bilkrnl verify never needs Verilator/bitstreams.
- License: GPL-3.0-or-later.
- **Do not commit or push** unless the main thread / user asks.

## Report contract (each subagent)

≤10 lines: status · files changed · verify output · blockers.
