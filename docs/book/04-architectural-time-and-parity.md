# Architectural Time and Multi-Body Parity

Two ideas make the rest of the project possible. The first is that the cycle count is a *price*, not a measurement. The second is that a specification is only as good as the number of independent implementations that are forced to agree with it.

## The problem with real cycles

The artifact digest includes `cycles`. Suppose `cycles` counted hardware clock edges. Then adding a pipeline stage, moving to a wider accelerator, stalling on a memory port or compiling for a different FPGA would change every digest. A golden value would identify one build of one chip.

[ADR-0002](../adr/0002-architectural-time-tariff.md) removes the dependency:

> `cycles` is an architectural tariff counter, not a clock. It depends only on the retired instruction stream and architecturally visible operands (descriptor shapes, explicit lengths).

Four rules follow.

1. The charge order is fixed: **charge → capability check → fetch → decode → execute**.
2. The first tariff is one unit per instruction, including instructions that then fault.
3. A non-flat price needs a new tariff identifier, so old goldens never move.
4. Physical speedups are free to happen and must not change `cycles`, output or digests.

The consequence is that a multi-cycle state machine, a forwarding pipeline, a 2×2 systolic array on a small FPGA and a large array on an imagined ASIC must all report the same number for the same image.

## What the tariff is not

The tariff is not a performance model. Under the flat price, a divide costs what an add costs. It is not an energy model. And it is not a secrecy mechanism: a guest whose branches depend on secret data leaks that dependence through `cycles` to anyone who can read the digest's inputs. Chapter 12 returns to this.

## Tariffs in use

| `tariff_id` | Name | Price | Status |
|---:|---|---|---|
| 1 | `Flat1` | 1 per instruction, accelerator operations included | Sealed; default |
| 2 | `XlPulse` | 1 per instruction plus a closed-form surcharge on tile operations | Sealed, `bilisa/2` only |
| `0xD002` | `XlDraft` | Tariff 2 plus five draft operations | Unsealed |

Identifiers beginning `0xD` are reserved for drafts: they are never pinned by a golden and may change without notice.

Under tariff 2, with a tile of `M` rows, `N` columns and depth `K`:

| Operation | Surcharge beyond the base unit |
|---|---:|
| `sys.cfg_tile` | 0 |
| `sys.load_row_a`, `sys.load_col_b` | ⌈K/4⌉ |
| `sys.pulse_mac` | ⌈M·N/16⌉ |
| `sys.store_slice_c` | ⌈M·N/4⌉ |

The constant 16 in the pulse price is a property of the tariff, not of any array. A 2×2 array takes many more physical steps and charges the same.

One complete epoch of tile operations therefore costs

```text
T(M,N,K) = 1 + (M+N)·(1 + ⌈K/4⌉) + K·(1 + ⌈M·N/16⌉) + (1 + ⌈M·N/4⌉)
```

For the small tensor job, `M=2, N=3, K=4`: `1 + 5·2 + 4·2 + 3 = 22`. The pinned run costs 52, because the guest's own loop and pointer instructions add `12 + 2·(M+N+K) = 30`. Appendix W shows each charge.

The surcharge is levied after the operation's state preconditions pass and before any memory is touched. A precondition failure pays only the base unit. If the surcharge overruns the budget, the run ends `BudgetExceeded`, the over-limit total is kept, `pc` does not advance and nothing else happens.

## Parity: why several bodies

A test suite written against one implementation cannot tell a bug from a definition. Two implementations written separately, compared on the same inputs, can. The project runs this at several levels, each with a different blind spot.

| Comparison | What it can catch | What it cannot |
|---|---|---|
| Rust vs C | A slip in either implementation | A shared misreading of the spec |
| Rust/C vs Spike or QEMU | A shared misreading of RISC-V | Anything Crucible-specific |
| Software vs RTL simulation | Divergence in the hardware description | Timing closure, silicon |
| Negative controls | A comparison that cannot fail | — |

### Rust and C

`bil_bilisa.c` implements `bilisa/2` from the specification, sharing only SHA-256 and constants with the SoftISA C file. The Rust side is the oracle: it writes fixture files, and a C harness with no Rust at run time must reproduce them. For scalar `bilisa/2` the set is the seven workload pairs, six exit-path fixtures and a 256-case deterministic random corpus. For each case the C body must match the artifact digest, exit, cycle count and an **end-state digest**: SHA-256 over all registers, `pc` and a hash of memory, taken before dispose. That end-state digest is much stronger than the artifact digest, because it sees wrong values the guest never emitted.

The accelerator profiles add their own corpora (320 graphics cases, 552 tile cases and 400 draft-profile cases, according to [`PARITY.md`](../isa/PARITY.md)).

### Testing the tests

A lockstep harness that always passes is indistinguishable from one that works. The repository records **mutation checks**: a deliberate single-line bug is introduced, and the harness must fail. For the scalar C body, 23 mutations covering signed versus unsigned compares, load sign extension, the `JALR` low bit, shift masks, `AUIPC`, charge-before-bounds ordering, fault-code binding, capability checks and dispose were each caught.

A mutation applied to **both** bodies, followed by regenerating the fixtures, is the sharper test. Lockstep then stays green by construction, and only an outside reference can object.

### Outside references

No off-the-shelf simulator knows `custom-3`. Three techniques get an outside opinion anyway.

- **NOP shim.** Successful control operations do not change registers or memory, so they can be replaced by no-ops and the rest of the image run on Spike or `qemu-system-riscv32`. Registers and `pc` are compared at `EBREAK`. All seven passing workloads agree on both.
- **Host interceptor.** A separately written small RV32I engine that does execute `custom-3`, compared with the C body on registers, output, cycles, capabilities and `BKART2` digest across 20 cases. It is not Spike and does not claim to be.
- **Trap shim with real execution** (RV64, Chapter 7). The reference runs the unmodified image and traps on custom words.

These differentials are opt-in scripts. They are **not** part of `verify.sh`, and they print `SKIP` and exit successfully when their tools are missing. A green run of the stock gate says nothing about them.

### RTL

The hardware repository replays vectors generated from `bilkrnl` through a Verilator simulation of the device's register interface. On 2026-12-25, all eight BilISA simulation targets passed on a build of the current output-buffer change (Chapter 10). An optional target also compares the RTL with the C body after every retired instruction.

## Gates

`./scripts/verify.sh` is the repository's definition of green. It builds the kernel, runs unit, security, integration and host system tests, builds and runs the C bodies, boots the kernel under QEMU, checks the serial digests, kills QEMU mid-boot to confirm that a killed run is not reported as success, and regenerates documentation graphics. It also runs the formal specifications and Lean proofs **if their tools are found**, and prints `SKIP` otherwise.

There is no continuous-integration service on either repository, so "green" always means that someone ran the script on some machine. A record of a run should name the date and what was skipped.

![Verification tiers](../assets/examples/verify-tiers.svg)

## The limit of agreement

Parity establishes that implementations agree. It does not establish that they are correct, and agreement between bodies written by the same author from the same reading of the same document is weaker evidence than the case counts suggest. The outside references narrow that gap for the RISC-V subset. For the Crucible-specific operations, the accelerators and the digest framing there is no outside reference, and the specification text is the only court of appeal. That is a good reason for the specification to be exact about orderings such as charge-before-bounds, and an equally good reason to treat a stale sentence in it as a defect.
