# 1A ↔ 1C Digest Parity Fixture Plan

> **1A oracle:** `tests/parity/test_digest_oracle.rs`. **Host MMIO protocol sim:** `cargo test -p softcpu` (`parity_via_mmio_*`) rebuilds `EnclaveResult` from MMIO via a silent `Vm` wrap — protocol tests, not a second SoftISA. **1C SoftISA body:** `softcpu/qemu/bil_isa.c` + `make -C softcpu/qemu test-isa` (same fixtures / digests; no QEMU link). **QEMU device:** optional `scripts/build-qemu-bil-softcpu.sh` / `SOFTCPU=1`; guest MAGIC probe `@ 0x0c000000`. **RTL:** deferred. Stock kernel fallback remains the 1A interpreter.

This plan is how `bil-softcpu` proves it matches the in-kernel interpreter on the three blast-chamber digests. It does not relax the contracts in [`README.md`](./README.md) and [`docs/roadmap/1c-softcpu.md`](../docs/roadmap/1c-softcpu.md): same `BIL1` image, same opcode map (including `0xE0..=0xEF`), same `EnclaveResult` framing, same dispose-then-`chamber_ratify` order.

## What is compared

For one `BIL1` image, decode with `BytecodeImage::decode`, run on 1A (`Vm::run` or `blast`), and run on 1C (MMIO `BEGIN_LOAD` → `COMMIT_LOAD` → `RUN` → read result registers in [`DEVICE.md`](./DEVICE.md)). Compare **before** `dispose` / `RESET_ZEROIZE`:

| Field | Rule |
| :--- | :--- |
| `code_digest` | SHA-256 of the `code` slice only (not the 32-byte header) |
| `out_digest` | SHA-256 of the `out` bytes actually committed. Empty `out` is SHA-256(`""`) = `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` |
| `artifact_digest` | SHA-256 of `artifact_bytes`: `exit_tag \|\| cycles_le64 \|\| out_len_le32 \|\| out \|\| code_digest \|\| out_digest` |

`exit_tag` matches `EXIT_KIND`: `0` Halt, `1` BudgetExceeded, `2` any `Fault(_)`. Fault *kind* is not a separate field inside `artifact_bytes`. Fixtures still record `FAULT_DETAIL` so two faults are not treated as equal just because a digest collided.

`artifact_digest` is computed in `bilkrnl-core::enclave::artifact_digest` from the reconstructed `EnclaveResult`. The device publishes `CODE_DIGEST` and `OUT_DIGEST` only. It does not own ratification.

Digests are taken from the result snapshot. Zeroize (TC-14) is a separate post-dispose probe: linear RAM reads back `0x00`. It is not an input to these three hashes.

Cycle rule the device must copy, not "fix": `BudgetAccount::charge_cycle` increments `cycles` even when it returns `CyclesExceeded`. A budget fault therefore reports `used == max_cycles + 1`. `Out` charges the byte **before** `push`; overflow leaves the previous `out` unchanged.

## Concrete fixtures

Header fields below are the `BIL1` budget/caps that `BytecodeImage::new` would encode (`entry = 0` in every case). Opcode bytes are the `code` slice. Digest hex is the 1A oracle for those bytes and the cycle/out rules above.

### 1. `halt` — clean halt and bounded `Out`

Maps to `isa::fixture_ok_program` (kernel demo blast) and the halt half of TC-08.

- Caps `IoOutBounded` (`2`). Budget `max_cycles = 64`, `max_out_bytes = 8`, `max_mem_pages = 1`.
- Code (10 bytes): `02 4f 09 02 4b 09 02 0a 09 00`  
  `LoadImm 'O'`, `Out`, `LoadImm 'K'`, `Out`, `LoadImm '\n'`, `Out`, `Halt`.
- Expect `EXIT_KIND = Halt (0)`, `cycles = 7`, `out = 4f 4b 0a` (`OK\n`), `caps_at_exit = 2`.
- `code_digest` `0fe5a198c3048319789344d79fba856c45e178446346f1417fca0eed7cacf015`
- `out_digest` `a12b7cb43c9d9134b5bb1b35e9096b66775d9e92e7611d1cc92b02edd6782a87`
- `artifact_digest` `25351c265eba64629fc702c47cd44372035b3c53b6bf0a5b98f2e86cb1fe798d`

### 2. `budget_exceed` — halt not retired

Maps to TC-03 `tc03_budget_exceeded_when_over` (`tests/unit/test_budget.rs`).

- Caps `Compute` (`1`). Budget `max_cycles = 2`, `max_out_bytes = 0`, `max_mem_pages = 1`.
- Code (3 bytes): `01 01 00` (`Nop`, `Nop`, `Halt`).
- Two nops retire (`cycles` 1 then 2). The third `step` charges `cycles = 3`, which is `> max_cycles`, and returns `BudgetExceeded` **without** executing `Halt`.
- Expect `EXIT_KIND = BudgetExceeded (1)`, `cycles = 3`, `out` empty.
- `code_digest` `9f44ac6acb8a37b00b615dc89259d306035be82dee7db2b472e4c48326195440`
- `out_digest` `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855`
- `artifact_digest` `f71a27b9d61afe8e0cd55e6cef3e2b7473567aa103a7a99ca15e0c2a85fd3600`

### 3. `host_escape_e0` — opcode `0xE0` traps inside the device

Maps to TC-08 (`tests/security/test_no_host_escape.rs`). `0xE1..=0xEF` are the same shape with a different opcode byte (different `code_digest`, fault payload, and `artifact_digest`). The named oracle is `0xE0` only.

- Caps `IoOutBounded` (`2`). Budget `max_cycles = 8`, `max_out_bytes = 0`, `max_mem_pages = 1`.
- Code (1 byte): `e0`.
- Expect `EXIT_KIND = Fault (2)`, `FAULT_DETAIL` discriminant `HostEscapeAttempt` payload `0xE0`, `cycles = 1`, `out` empty.
- Side condition (not hashed): `mem[0]` stays `0xE0`. No QEMU host call, no UEFI service, no `out` write.
- `code_digest` `7d8c5da7fd418379048e430b33dc8ffcda739e44326b8a5d647dc0ad81ed2157`
- `out_digest` `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855`
- `artifact_digest` `23a1aa25890f331caef6315f58ae15868b873eeb6251be6c5811d88773ef52a5`

### 4. `out_fill` — exact fill, then one-past overflow

Maps to TC-04 (`tests/unit/test_outbuf.rs`). Two images share the code bytes and differ only in `max_out_bytes`.

Code (10 bytes): `02 58 09 02 58 09 02 58 09 00`  
three times (`LoadImm 'X'`, `Out`), then `Halt`. Caps `IoOutBounded`. `max_cycles = 10000`, `max_mem_pages = 1`.

**`out_fill_ok`** (`max_out_bytes = 3`): all three `Out`s commit, then `Halt`.

- `EXIT_KIND = Halt (0)`, `cycles = 7`, `out = 58 58 58` (`XXX`).
- `code_digest` `4664a3e53cb9aa682d22efe1845164d5b99d0275a93da5ea5b9101f849b3cec9`
- `out_digest` `9b38b8f5877f2395b4361c1f68c059078ee9c0c8b0cbb22c97d2906e011e40a3`
- `artifact_digest` `cb49179ea76e938d34735d1e889343a00c8bad911b555b550f3beb32062853e5`

**`out_fill_overflow`** (`max_out_bytes = 2`): the third `Out` fails `charge_out` before `push`.

- `EXIT_KIND = Fault (2)`, `FAULT_DETAIL = OutOverflow`, `cycles = 6`, `out = 58 58` (`XX`).
- `code_digest` same as `out_fill_ok`.
- `out_digest` `ecc76c19c9f3c5108773d6c3a18a6c25c9bf1131c4e250b71213274e3b2b5d08`
- `artifact_digest` `41b0e9d71ac13d020d637c4d6d3c195240e4521bd43403a680bbcefeb72110a4`

### 5. `mem_oob` — `Store` past the one mapped page

Maps to TC-05 `tc05_store_oob_fault` (`tests/unit/test_linear_as.rs`).

- Caps `Compute`. Budget `max_cycles = 16`, `max_out_bytes = 0`, `max_mem_pages = 1` (4096 bytes).
- Code (6 bytes): `02 ab 04 00 10 00`  
  `LoadImm 0xAB`, `Store` to `u16` `0x1000` (page 1), `Halt` not reached.
- `note_addr` sees page `1` so `pages_touched = 2 > max_mem_pages`. `MemOob` is raised before the store writes. `mem_high_water` stays `0`.
- Expect `EXIT_KIND = Fault (2)`, `FAULT_DETAIL = MemOob`, `cycles = 2`, `out` empty.
- `code_digest` `1ebf65bafc3e70876abe010f188c5cac66883dca4f1bdbdfa45ae3f71cba05ea`
- `out_digest` `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855`
- `artifact_digest` `9412dc121dfd93894348578d2203f00f9ba5a2545cd49e00f028fa741a9804a8`

### `policy_pass` (sealed policy gate — kernel demo)

Maps to `isa::fixture_policy_pass_program` / `tools/bil1asm/examples/policy_pass.bil1.ir`. Candidate `0x2A` at `@0`, entry=1, allowlist `{0x2A,0x55,0x7F}`, weakens to `Compute` before Halt.

- Expect `EXIT_KIND = Halt (0)`, `cycles = 15`, `out = 50 41 53 53 0a` (`PASS\n`), `caps_at_exit = 1` (Compute).
- `code_digest` `3f7cdae560a00676d9e0d0daee614adc24b4602e9b86eb9acaeec64c740043f3`
- `out_digest` `c26de83abdc9496cd1301470918ec39ecca1cf389ef0ae1c6504da1800d1c431`
- `artifact_digest` `14ad56f22141c89095b78d1eb28cd846b3ad2c331a5c693f24a9a68711b317ea`
  (also `tests/system/golden/policy_pass.artifact_digest`; enforced by `scripts/ratify-gate.sh` / TC-16)

### `policy_fail` (same gate, candidate miss)

Maps to `isa::fixture_policy_fail_program` / `policy_fail.bil1.ir`. Candidate `0x00`.

- Expect `EXIT_KIND = Halt (0)`, `cycles = 21`, `out = 46 41 49 4c 0a` (`FAIL\n`), `caps_at_exit = 1`.
- `code_digest` `9d01a77772057b7f1dd3cdf338de51496e932cf0b96656efd7f4cbfcb555d344`
- `out_digest` `4f8e9e45f8a9e1843b81eaf3bdf52a6b778d415d23bf985774a9d34a43f69bd5`
- `artifact_digest` `8bc9a3a5142a177e906ee7acaec3efe6c4ec7686627503b0114fa1b0b8e3dc1e`

### `rev4_pass` (sealed attested reverse — second chamber workload)

Maps to `isa::fixture_rev4_pass_program` / `tools/bil1asm/examples/rev4_pass.bil1.ir`. Sealed `@0..@3 = BIL!`, entry=4; Out reverse `!LIB`, weaken to Compute, Halt.

- Expect `EXIT_KIND = Halt (0)`, `cycles = 10`, `out = 21 4c 49 42` (`!LIB`), `caps_at_exit = 1`.
- `code_digest` `fd91a4bcc7b88d004d971cd6e96207543685266027dd7a190f9418462e4960ff`
- `out_digest` `37c755b6cacb212fef0722c3daaf79fae315f4c4a6c30f8c04415632014bbd4e`
- `artifact_digest` `33140a88274a2f81b7d3b245b7506a020f6180debd32cc89b575d2343a646f09`
  (also `tests/system/golden/rev4_pass.artifact_digest`)

### `rot4_pass` (sealed attested left-rotate — third chamber workload)

Maps to `isa::fixture_rot4_pass_program` / `tools/bil1asm/examples/rot4_pass.bil1.ir`. Sealed `@0..@3 = BIL1`, entry=4; Out left-rotate one byte `IL1B`, weaken to Compute, Halt.

- Expect `EXIT_KIND = Halt (0)`, `cycles = 10`, `out = 49 4c 31 42` (`IL1B`), `caps_at_exit = 1`.
- `code_digest` `f076f7c576361c2bd71e9bff7473976a29d6a6a58e43752a6cc398d50e711705`
- `out_digest` `e4dadea762c9621dfe414e228a0f5bc9530af4c0a7977c7220105f22aeb5d2ea`
- `artifact_digest` `24784198062f6a05cc8d2047440574f644cd1eb961784864857294aecf5b7161`
  (also `tests/system/golden/rot4_pass.artifact_digest`)

### `sum4_pass` (sealed wrapping checksum — fourth chamber workload)

Maps to `isa::fixture_sum4_pass_program` / `tools/bil1asm/examples/sum4_pass.bil1.ir`. Sealed `@0..@3 = 03 05 07 01`, entry=4; folds into Out `0x10` via scratch add-loops, weaken to Compute, Halt.

- Expect `EXIT_KIND = Halt (0)`, `cycles = 150`, `out = 10`, `caps_at_exit = 1`.
- `code_digest` `02a92a28730610ed8616c327e68e886360cf5365e12235a3fa6a8b5384785ce2`
- `out_digest` `c555eab45d08845ae9f10d452a99bfcb06f74a50b988fe7e48dd323789b88ee3`
- `artifact_digest` `8d76a73c18e48626c9c979bf827a64cf2a5b61b9cd2c63b33e253444575ef030`
  (also `tests/system/golden/sum4_pass.artifact_digest`)

### `cmp4_pass` (sealed 4-byte equality — fifth chamber workload, WL-05)

Maps to `isa::fixture_cmp4_pass_program` / `tools/bil1asm/examples/cmp4_pass.bil1.ir`. Sealed A `@0..@3 = AA BB CC DD`, B `@4..@7 = AA BB CC DD`, entry=8; per byte `ld @i; st @imm` self-patches a `subi` imm8 with `A[i]`, then `ld @4+i; subi _; jz` compares; all equal → Out `0x01` (any mismatch → `0x00`), weaken to Compute, Halt. Negative twin `fixture_cmp4_fail_program` flips `code[4]` → Out `0x00`.

- Expect `EXIT_KIND = Halt (0)`, `cycles = 24`, `out = 01`, `caps_at_exit = 1`.
- `code_digest` `88109d22a5b3d3a915a04c13f1f66fb081a57eb425b327c739069e9cc7dd1eb6`
- `out_digest` `4bf5122f344554c53bde2ebb8cd2b7e3d1600ad631c385a5d7cce23c7785459a`
- `artifact_digest` `ad81704cadf0732df953644e0bf311454ddf19f5c0260c8d36f7a3c60c05c235`
  (also `tests/system/golden/cmp4_pass.artifact_digest`)

### `lenN_pass` (sealed length-prefixed emit — sixth chamber workload)

Maps to `isa::fixture_lenn_pass_program` / `tools/bil1asm/examples/lenN_pass.bil1.ir`. Sealed `@0 = N = 03`, payload `@1..@4 = 41 42 43 00`, entry=5; counts `@0` down in place (`ld @0; subi 1; st @0; jz done`) and Outs exactly `N` payload bytes (`N <= 4`), weaken to Compute, Halt. Negative twin `fixture_lenn_fail_program` sets `code[0] = 0x02` → Out `AB`.

- Expect `EXIT_KIND = Halt (0)`, `cycles = 22`, `out = 41 42 43` (`ABC`), `caps_at_exit = 1`.
- `code_digest` `b4924e3c0361738b0d381556c9c2a3cfa0ca22d0526ad63549bb5936a2130f1a`
- `out_digest` `b5d4045c3f466fa91fe2cc6abe79232a1a57cdf104f7a26e716e0a1e2789df78`
- `artifact_digest` `48aafe76f28f57f50746e0a8125c5ff8a0b4e5b5fb08c5d2dbc9bf5a10965414`
  (also `tests/system/golden/lenN_pass.artifact_digest`)

### `pack2_pass` (sealed nibble pack — seventh chamber workload)

Maps to `isa::fixture_pack2_pass_program` / `tools/bil1asm/examples/pack2_pass.bil1.ir`. Sealed `@0 = hi = 0A`, `@1 = lo = 0B`, entry=2; no SoftISA shift, so `@2` accumulates `hi` ticks of `addi 16` then `lo` ticks of `addi 1` (counting `@0`/`@1` down in place), Out `(hi << 4) | lo`, weaken to Compute, Halt. Negative twin `fixture_pack2_fail_program` sets `code[1] = 0x00` → Out `0xA0`. Worst case `hi = lo = 0F` runs 250 cycles (budget 256).

- Expect `EXIT_KIND = Halt (0)`, `cycles = 178`, `out = ab`, `caps_at_exit = 1`.
- `code_digest` `7d0c8c0fef239b8ab3fd3e47eabd01ae197ef803b3076581f56ab6798b3f5985`
- `out_digest` `087d80f7f182dd44f184aa86ca34488853ebcc04f0c60d5294919a466b463831`
- `artifact_digest` `9d349c2c71f1abaf81e0f186dfac55abcacb4bf0c301142d2409551fcae20801`
  (also `tests/system/golden/pack2_pass.artifact_digest`)

### B3.4 lowered (1A goldens from `bil1asm lower`)

Produced by `bil1asm::lower_stack_bc` from stack-bytecode `.bc.txt` (no `bil` binary). Enforced by `tests/parity/test_lowered_goldens.rs` (`Vm::run` + `blast`). Once 1C exists, these rows are extra parity vectors with no change to 1C itself.

| Source | SoftISA code | Expect | Digests |
| :--- | :--- | :--- | :--- |
| `tools/bil1asm/examples/ok.bc.txt` | `02 4f 09 02 4b 09 02 0a 09 00` | Halt, `cycles=7`, `out=OK\n` | same as **`halt`** above (`code` `0fe5a198…`, `out` `a12b7cb4…`, `artifact` `25351c26…`) |
| `tools/bil1asm/examples/lower/out_hello.bc.txt` | same | same | same as **`halt`** |
| `tools/bil1asm/examples/lower/add_imm.bc.txt` | `02 0a 04 0b 00 03 0b 00 05 05 00` | Halt, `cycles=5`, empty `out`, caps Compute | `code_digest` `a98f13c3b49c2fb4b25262047c4b4505ed1269066896680315f628c96005bb3d` · `out_digest` empty SHA-256 · `artifact_digest` `1dbe7975a1e666884e665f45d2346b3c66a6d4a7ebb6dc47dc618c26e8bdc560` |

## `tests/` layout

**Now exists (1A-only oracle):** `tests/parity/test_digest_oracle.rs`, wired in `tests/Cargo.toml` as `test_digest_oracle` and run from `scripts/verify.sh` unit tier. It runs the six classic **unit** fixtures (`halt`, `budget_exceed`, `host_escape_e0`, `out_fill_*`, `mem_oob`) plus `policy_pass` / `policy_fail` through `Vm::run` and `blast` (after `BIL1` encode/decode) and asserts digests against the hex in this file. It needs no 1C device and no QEMU. Run: `cargo test -p bilkrnl-tests --test test_digest_oracle`.

**B3.4 lowered goldens:** `tests/parity/test_lowered_goldens.rs` (`test_lowered_goldens`), also unit-tier. Lowers the `.bc.txt` sources above via `bil1asm` and pins digests to this section. Run: `cargo test -p bilkrnl-tests --test test_lowered_goldens`.

**Host MMIO protocol sim (landed):** `softcpu/tests/parity_via_mmio.rs` — `parity_via_mmio_*` for the same six classic **unit** fixtures. Always run via `cargo test -p softcpu` / `scripts/verify.sh` unit tier (`--only softcpu`). These prove the **MMIO register protocol** rebuilds `EnclaveResult`; execution still calls `isa::Vm` (not an independent SoftISA body). Chamber workloads (`rev4` … `pack2`) are pinned in this file and exercised via kernel e2e / ratify-gate, not via `parity_via_mmio_*`.

**1C SoftISA body (landed, optional QEMU binary):** `softcpu/qemu/bil_isa.c` + SysBus device; harness `make -C softcpu/qemu test-isa`; build with `scripts/build-qemu-bil-softcpu.sh`, run with `SOFTCPU=1`. Guest MAGIC probe `@ 0x0c000000` selects the C device. Opt-in e2e `SOFTCPU=1 ./scripts/verify.sh --only softcpu-qemu` greps **seven** sealed chamber jobs (`policy`, `rev4`, `rot4`, `sum4`, `cmp4`, `lenN`, `pack2`) for `blast: … via softcpu` and matching `chamber:<name>:` digests. Still deferred: FPGA/RTL, optional on-disk `.bil1` blobs.

Existing unit tests (TC-03, TC-04, TC-05, TC-08) stay where they are; this suite adds digest oracles, it does not replace them.
