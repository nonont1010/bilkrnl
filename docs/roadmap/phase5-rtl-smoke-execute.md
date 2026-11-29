# Execute plan — Phase 5 converge + RTL smoke (parallel)

**Saved:** 2026-11-28  
**Status:** DONE (both tracks; pushing)  
**Parent:** [`next-arc.md`](next-arc.md) Phase 5 + Track B smoke follow-on  

## Track split

| Track | Repo | Owns |
|-------|------|------|
| **A — Phase 5 converge** | bilkrnl | Named `blast <job>` in monitor; demo doc; GSD/CHECKPOINT |
| **B — RTL smoke** | bil-softcpu-rtl | Install Verilator; green `make -C sim smoke` |

Independent checkouts. Do not commit unless integrate asks. Main thread integrates + pushes.

---

## Track A — Phase 5

### Outcome

Monitor can blast any registered job by name; attestation log records each; documented narrative demo.

### Acceptance

- [x] `blast` / `blast <name>` in `kernel/src/cli.rs` (PolicyStore + fixtures + budgets; AttestationLog)
- [x] Help documents `blast [job]`
- [x] `docs/roadmap/phase5-demo.md` narrative
- [x] Phase 5 checked in `.planning/ROADMAP.md` + STATE updated
- [ ] CHECKPOINT after integrate (main thread)

### Verify

```bash
cd /home/bill/src/os/bilkrnl
cargo test -p bilkrnl-core
cargo build -p bilkrnl --features monitor
./scripts/verify.sh --quick
```

---

## Track B — RTL smoke

### Outcome

`make -C sim smoke` prints PASS for MAGIC/VERSION/STATUS idle.

### Work

1. Install Verilator if missing (`sudo apt-get install -y verilator` or equivalent).
2. Fix SV/TB until smoke green.
3. Note Verilator version in tb/README or CONTRACTS.
4. Do not claim PARITY digests.

### Verify

```bash
cd /home/bill/src/os/bil-softcpu-rtl
make -C sim smoke
# expect: PASS: mmio MAGIC/VERSION/STATUS idle smoke
```

## Report

≤10 lines: status · files · verify · blockers.
