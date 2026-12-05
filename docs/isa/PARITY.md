# BilISA digest parity (path-tagged)

Sibling to [`softcpu/PARITY.md`](../../softcpu/PARITY.md). SoftISA rows stay on the stock verify path; BilISA fixtures use **`PATH_TAG=bilisa`** (`bilkrnl_core::bilisa::PATH_TAG`) so goldens never alias SoftISA digests.

![BilISA architecture: monitor, PolicyStore, BilVm, chamber_ratify, digests, SoftISA sibling path](../assets/examples/bilisa-architecture.svg)

*BilISA kernel path today: `BilIsaEnclaveSlot` load → `BilVm::run` → dispose (`BilVm::zeroize` + `BilResidue` probe, 3A M2) → `chamber_ratify` / `bilisa_ratify` (SoftISA keeps its own `EnclaveSlot`). Path tags `bilisa` / `bilisa/2` keep goldens apart from `softisa`. More figures: [BILISA-GRAPHICS.md](BILISA-GRAPHICS.md).*

| API | Role |
|-----|------|
| `bilkrnl_core::bilisa::BilVm` | RV32I host interpreter |
| `fixture_addi42_ebreak` | Sealed code bytes + entry `0` |
| `demo_addi42_spec` | `chamber_ratify` spec for the fixture |
| `fixture_pack8_ebreak` | Self-contained `gfx.pack_rgba8` image + entry `0` |
| `demo_pack8_spec` | `chamber_ratify` spec for `pack8` |
| `fixture_dotpack_ebreak` | Self-contained `gfx.dot4` + `gfx.pack_rgba8` image + entry `0` |
| `demo_dotpack_spec` | `chamber_ratify` spec for `dotpack` |

## RV32I completeness

`BilVm` implements the full V1 RV32I subset from [`bilisa-rv32i.md`](bilisa-rv32i.md) §4: `LUI`/`AUIPC`/`JAL`/`JALR`; branches `BEQ`/`BNE`/`BLT`/`BGE`/`BLTU`/`BGEU`; loads `LB`/`LH`/`LW`/`LBU`/`LHU`; stores `SB`/`SH`/`SW`; OP-IMM incl. `SLTI`/`SLTIU`/`XORI`/`ORI`/`ANDI`/`SLLI`/`SRLI`/`SRAI`; all R-type ops; `FENCE` (NOP).

| Behavior | V1 stub policy |
|----------|----------------|
| `ECALL` / `EBREAK` | Both retire as `Halt` (no host syscall); M1/`bilisa/2` will make `ECALL` a typed fault — V1 stub only |
| Misaligned load/store | Allowed, little-endian; out-of-range → `MemOob` |
| Shift-imm `shamt > 31` / bad `funct7` | `IllegalOpcode(0x13)` |
| R-type with unknown `funct7`/`funct3` (incl. M-ext) | `IllegalOpcode(0x33)` |
| `fence.i`, `fence.tso`, `pause` | `IllegalOpcode(0x0f)` |
| Compressed (16-bit), **custom-1** (AME reserve, `0x2B`), custom-3, unknown custom-0/2 funct | `IllegalOpcode(opcode)` |
| `gfx.dot4` (custom-0, `funct7=0b0000001`) | Live; reads four `f32` lanes from each source descriptor and writes scalar result bits to `x[rd]` |
| `gfx.madd4` (custom-0, `funct7=0b0000010`) | Live; `x[rd]` supplies the destination descriptor address for four-lane read-modify-write |
| `gfx.pack_rgba8` (custom-0, `funct7=0b0000101`) | Live; descriptor loads use the RV32I `LW` path (same bounds + `mem_high_water` accounting) |
| `sys.cfg_tile` / `sys.pulse_mac` (custom-2) | Live; need `Compute`; `cfg_tile` resets scalar accumulator |
| `sys.drain_acc` (custom-2) | Live; needs `IoOutBounded` (`MissingCap` otherwise), charges `out` budget before write |
| `BilVm::zeroize` | Clears mem/out/regs/pc/caps/account **and** XL_SYS tile state |

Unit tests: `cargo test -p bilkrnl-core --lib bilisa::`.

**M0 anchors:** Architectural tariff time — [`ADR-0002`](../adr/0002-architectural-time-tariff.md) (Accepted). V1 **strict-decode** profile (undefined SYSTEM incl. `pause`, noncanonical encodings) → `IllegalOpcode`; charge order and tariff wording in [`bilisa-rv32i.md`](bilisa-rv32i.md). **custom-1** stays **illegal and unallocated** (draft AME opcode collision on `0x2B`; GFX growth on custom-0 `funct7` or future custom-3, not custom-1).

## `bilisa/2` (3A M1) — path-tagged sibling

New work lives under **`PATH_TAG_V2 = "bilisa/2"`** (`bilkrnl_core::bilisa::PATH_TAG_V2`); the V1 rows and `tests/bilisa/golden/{addi42,pack8,dotpack}_*` above are **frozen**. Spec: [`bilisa-rv32i.md`](bilisa-rv32i.md) §7.1 (custom-3) and §8.1 (`BKART2`).

| Behavior | V1 `bilisa` | `bilisa/2` |
|----------|-------------|------------|
| Entry point | `BilVm::new` | `BilVm::new_v2` (same image bytes; separate path) |
| `ECALL` (`0x00000073`) | `Halt` (stub) | fault **`EnvCall`** |
| `EBREAK` (`0x00100073`) | `Halt` | `Halt` |
| custom-3 (`0x7B`) | `IllegalOpcode(0x7b)` | `bil.weaken` (`funct7=1`), `bil.out` (`2`), `bil.out_buf` (`3`); rest illegal |
| custom-1 (`0x2B`) | illegal | illegal |
| Illegal encoding | `IllegalOpcode(opcode)` | **`IllegalInsn(word)`** |
| Tariff | flat 1 | flat 1 (`tariff_id = 1`) |
| Artifact digest | legacy `artifact_bytes` | **`BKART2`** framing (`isa_id=2`, `isa_version=2`, `tariff_id=1`, `fault_kind`) |

### SoftISA workload ports (acceptance suite)

Seven SoftISA workloads ported to idiomatic RV32I + `bil.out*` + `bil.weaken Compute` + `ebreak`; **same sealed payloads and `ExactBytes`** as SoftISA, same fail twins (mutated sealed payload only). Cycles / `code_digest` / `artifact_digest` **differ from SoftISA by design** (different ISA, BKART2 framing). Registry names `bilisa2_<name>`; goldens `tests/bilisa/golden/v2_<name>_pass.*`; host check `cargo test -p bilkrnl-tests --test test_bilisa2_workloads`.

| Job | `ExactBytes` | Fail twin (sealed mutation) → out |
|-----|--------------|------------------------------------|
| `bilisa2_policy` | `PASS\n` | candidate `0x00` → `FAIL\n` |
| `bilisa2_rev4` | `!LIB` | `XXXX` → `XXXX` |
| `bilisa2_rot4` | `IL1B` | `XXXX` → `XXXX` |
| `bilisa2_sum4` | `\x10` | zeros → `\x00` |
| `bilisa2_cmp4` | `\x01` | `B[0]=0` → `\x00` |
| `bilisa2_lenN` | `ABC` | `N=2` → `AB` |
| `bilisa2_pack2` | `\xab` | `lo=0` → `\xa0` |

| Job | pass cycles / fail cycles | pass `code_digest` | pass `artifact_digest` (BKART2) |
|-----|---------------------------|--------------------|-------------------------------|
| `bilisa2_policy` | 9 / 14 | `fbb9c29a183e1dbdd7fb4f73249c0b97c7a008447600350b5e1e4fcb0ce6e24f` | `bb9270c9032dd5cd020222b64d7becb6d3083e877b92c6856a684ee374e396ee` |
| `bilisa2_rev4` | 11 / 11 | `9bc7477a02058daf9701dba2ce161a0e85f8894f8a463e151ffac760d792281d` | `8873d7675375fd6f9ddf33263020c7d25063ae94a7c133e381b7690807e7cdad` |
| `bilisa2_rot4` | 8 / 8 | `b15da4c073ad0f82f2761fe84393e7d1265d8df45d49c5bd9c6d025ebff0c21d` | `0360365ea0b0417f0190a6afc39d492dacf49059c3b96c01780376084b3657ef` |
| `bilisa2_sum4` | 23 / 23 | `25f7d4223792d8d1ff656211db69d063f5d141313c068d81f19d6cb437267692` | `514ab7b32d3a851b567e827737ebb8e0dd5571b479cdce278fa26e1d099fac46` |
| `bilisa2_cmp4` | 33 / 10 | `32cb07d762dacfd80b44222a7e43fee63380de2a7c7a45506af047dde841ce4f` | `b79a04014e091144aeb9e66ee4d6ce284faf43c85563e9698c9866556eefcabe` |
| `bilisa2_lenN` | 6 / 6 | `d342bbd61292e10ac87c0dc15a6138febcdb2c30d539b338f2e5a34e88329175` | `4b011373e2f11d51f3b6d919035f7f0616b0ba0c6b908cc1104f045c44f3fd94` |
| `bilisa2_pack2` | 8 / 8 | `937171abf67a30d092024dbca56bd123614732939810dba8bb053da0b693dfe4` | `ac0b0baba2d3dbb8dd1d0a8797b68153749f02f6f419c09a5b01d3045d77c628` |

Fail-twin digests (`v2_<name>_fail.*`) and exit-path fixtures are pinned alongside in `tests/bilisa/golden/`.

### Exit-path fixtures (`bilisa/2`)

Each is run under `bilisa/2`, pinned (`v2_fixture_<name>.*`), and rejected by a Halt-only spec (`ExitNotAllowed`).

| Fixture | Exit | BKART2 `exit_tag` / `fault_kind` |
|---------|------|----------------------------------|
| `budget_exceeded` (`jal x0,0` spin, 16-cycle budget) | `BudgetExceeded` | `1` / `0` |
| `ecall` (host-escape analog) | `Fault(EnvCall)` | `2` / `7` |
| `illegal_custom3` (custom-3 `funct7=4`) | `Fault(IllegalInsn(word))` | `2` / `8` |
| `missing_cap` (`bil.out` after `bil.weaken Compute`) | `Fault(MissingCap)` | `2` / `5` |
| `out_overflow` (3× `bil.out`, `max_out_bytes=2`) | `Fault(OutOverflow)` | `2` / `6` |
| `out_buf_oob` (`bil.out_buf` straddling the arena end) | `Fault(MemOob)` | `2` / `3` |

SoftISA `host-escape` (`0xE0..0xEF`) has no BilISA analog; `ECALL → EnvCall` is the stand-in.

## `bilisa/2` second body — C `bil_bilisa.c` (3A M2)

A second, independently written implementation of the `bilisa/2` contract: [`softcpu/qemu/bil_bilisa.{h,c}`](../../softcpu/qemu/bil_bilisa.c) (RV32I base + custom-3 `bil.weaken` / `bil.out` / `bil.out_buf` + `ECALL → EnvCall` + `EBREAK → Halt` + BKART2). It shares only `sha256.c` and constants with SoftISA's `bil_isa.c`, which is untouched. XL_GFX (custom-0) is ported (see [XL_GFX in C](#xl_gfx-custom-0-in-c-3a-m3-leftover)); XL_SYS (custom-2) runs only under `tariff_id = 2` (M3) and decodes as `IllegalInsn(word)` under `tariff_id = 1`. V1 `bilisa` (ECALL→Halt, custom-3 illegal) is not ported. The original `v2_*` / `corpus.txt` lockstep set never uses XL ops and stays frozen.

**Lockstep (`make -C softcpu/qemu test-bilisa`, also in `verify.sh` unit tier).** The Rust oracle is the source of truth; `cargo test -p bilkrnl-tests --test test_bilisa_c_fixtures` proves the committed files under `tests/bilisa/fixtures/` are exactly what Rust generates *and* that Rust reproduces the frozen `v2_*` goldens for those bytes. The C harness (no Rust at run time) then reproduces, per case:

| Case set | Count | C must match |
|----------|-------|--------------|
| `v2_<workload>_pass` (seven SoftISA ports) | 7 | `code_digest`, `out_digest`, BKART2 `artifact_digest` (from `golden/`), exit/fault, cycles, end-state digest |
| `v2_<workload>_fail` twins | 7 | same |
| `v2_fixture_*` exit-path fixtures | 6 | same (BudgetExceeded, EnvCall, IllegalInsn, MissingCap, OutOverflow, MemOob) |
| `corpus.txt` deterministic random RV32I + custom-3 programs (xorshift64\*, caps/`max_out`/`max_cycles` vary) | 256 | BKART2 `artifact_digest`, exit/fault, cycles, end-state digest |

*End-state digest* = `SHA-256(x[0..32] LE ‖ pc LE ‖ SHA-256(mem))` taken before dispose (`state_digest` in Rust, `bil_bilisa_state_digest` in C) — the full architectural result, not just the attested artifact. Every case also checks the TC-14 manifest after `bil_bilisa_zeroize` ([`bilisa-rv32i.md` §8.2](bilisa-rv32i.md)). Regenerate fixtures after an intentional contract change: `BILISA_BLESS=1 cargo test -p bilkrnl-tests --test test_bilisa_c_fixtures` (goldens are blessed separately by `test_bilisa2_workloads`). The harness was mutation-checked: 23 single-line C mutations (signed/unsigned compares, load sign-extension, `JALR` bit-0, shift masks, `AUIPC`, charge-before-OOB, fault-code binding, cap checks, dispose of `mem`/`x`/`caps`) are each caught. **Multi-page budgets:** `manifest_multipage.txt` adds `v2_fixture_multipage_ok` (2-page budget, store at `0x1000`) and `v2_fixture_multipage_oob` (1-page budget, same store → `MemOob`); locksteped by `make test-bilisa` alongside the 20 `v2_*` named cases. The deterministic corpus remains 1-page-only.

### Spike / QEMU differential (3A M2 Task 5)

**Landed (partial, expanded):** two opt-in host differentials — neither is in `verify.sh --quick`.

**Spike** — [`scripts/bilisa-spike-diff.sh`](../../scripts/bilisa-spike-diff.sh) / [`softcpu/qemu/spike_diff/`](../../softcpu/qemu/spike_diff/) (`make -C softcpu/qemu spike-diff`). Default `v2_rot4_pass`; `BILISA_SPIKE_ALL=1` walks [`cases.txt`](../../softcpu/qemu/spike_diff/cases.txt). Register-only prefixes still use stock Spike at RAM `0x8000` + `EBREAK`. Memory-bearing prefixes (`DATA@0x100`, etc.) use **RAM@0** with `--no-dm --disable-dtb` (debug module otherwise owns `[0,0x1000)`), fixture page preserved, Spike image ends in a `jal x0,0` spin + `--instructions=N`; BilISA still sees `EBREAK→Halt`. Taken-path CFG escape past the first custom/`SYSTEM` site (prologue mode today: `v2_policy_pass`) is honest `SKIP`/unsupported, not faked green. `BILISA_SPIKE_PROBE=1` works without tools.

**QEMU** — [`scripts/bilisa-qemu-diff.sh`](../../scripts/bilisa-qemu-diff.sh) / [`softcpu/qemu/qemu_diff/`](../../softcpu/qemu/qemu_diff/) (`make -C softcpu/qemu qemu-diff`). `qemu-system-riscv32 -machine none,memory-backend=…` + loader at `addr=0` compares BilISA vs QEMU `-d cpu` end regs/PC on the same ebreak/spin-truncated fixture page (default `v2_sum4_pass`; `BILISA_QEMU_ALL=1` for all seven pass rows). Missing `qemu-system-riscv32` → honest `SKIP`. The script auto-detects a user-local install (`~/tools/bilisa-qemu/root/usr/bin/qemu-system-riscv32`, `$BILISA_QEMU_DIR` / `$BILISA_QEMU_BIN`), accepts a candidate only if it reports `QEMU emulator version` and lists an `rv32` CPU, and ignores anything else; recipe in [`qemu_diff/README.md`](../../softcpu/qemu/qemu_diff/README.md#user-local-qemu-no-sudo). **Exercised live 2026-12-03** with user-local QEMU 10.2.1 (Ubuntu `qemu-system-riscv` deb extracted with `dpkg -x`, no sudo): sealed NOP-shim `BILISA_QEMU_SEALED=1 BILISA_QEMU_ALL=1` 7/7 PASS (regs x1..x31 + PC vs C oracle); prologue 6 PASS / 1 unsupported (`v2_policy_pass`, CFG escape).

**Sealed full (custom-3 NOP shim):** `BILISA_SPIKE_SEALED=1` / `BILISA_QEMU_SEALED=1` run the **full** SoftISA-port `v2_*_pass` images (Spike: [`cases_sealed.txt`](../../softcpu/qemu/spike_diff/cases_sealed.txt); QEMU: same seven rows in [`cases.txt`](../../softcpu/qemu/qemu_diff/cases.txt)). Successful `bil.weaken` / `bil.out` / `bil.out_buf` are architectural NOPs on `x[]`/mem, so Spike/QEMU execute a NOP-shimmed image while BilISA runs the real custom-3 encoding; end-state compare is **regs + PC at `EBREAK`**. All seven pass rows are green on both hosts when tools are present (including `v2_policy_pass`, which prologue mode still marks unsupported). Not compared: cycles, `out`, BKART2, full `state_digest`/mem dumps. Missing tools → honest `SKIP` (exit 0); probe modes updated for sealed eligibility.

**Native custom-3 (opt-in, host interceptor):** `BILISA_SPIKE_NATIVE=1 ./scripts/bilisa-spike-diff.sh` (add `BILISA_SPIKE_ALL=1` for [`cases_native.txt`](../../softcpu/qemu/spike_diff/cases_native.txt); `BILISA_SPIKE_CASE=<name>` for one; `make -C softcpu/qemu native-diff`). Stock Spike/QEMU cannot execute custom-3 without patching their source trees, so [`bilisa_native_diff.c`](../../softcpu/qemu/spike_diff/bilisa_native_diff.c) is a host-side interceptor: a small RV32I engine (the slot Spike/QEMU fills in sealed mode) whose custom-3 handler *actually executes* `bil.weaken` / `bil.out` / `bil.out_buf` per §7.1, written from the spec and sharing no decode/execute code with `bil_bilisa.c`. Per job it compares native vs the C oracle on `x[0..31]`, PC, exit/fault kind, cycles, caps, `out` bytes, end-state (regs+pc+mem) digest and the **BKART2** digest, and additionally checks the Rust manifest row (exit/fault/cycles/`state_digest`) and the Rust `golden/<name>.artifact_digest`. Green on all seven SoftISA-port `v2_*_pass` jobs plus the fail twins and the budget/ecall/illegal/missing-cap/out-overflow/out_buf-OOB fixtures (20 rows). `BILISA_NATIVE_INJECT=1` corrupts `bil.out` as a negative control (must FAIL). Caveats: this is **not** a Spike/QEMU run and needs neither; the BKART2 `code_digest` field is taken from the C oracle; XL_GFX/XL_SYS and tariff 2 are out of scope. When `spike` + riscv gcc are present the script additionally runs the sealed NOP-shim cross-check (exercised live 2026-12-03 with a user-local Spike 1.1.1-dev + `riscv64-unknown-elf-gcc` 14.2: sealed NOP-shim 7/7 PASS vs real Spike, native 20/20 PASS, prologue 8 PASS / 1 unsupported); otherwise it prints an honest `SKIP` for the Spike leg. Probe: `BILISA_SPIKE_NATIVE=1 BILISA_SPIKE_PROBE=1` (rows without custom-3 before `EBREAK` are `SKIP`). The sealed NOP-shim stays the default Spike/QEMU path; SoftISA remains the product default; `verify.sh --quick` does not run any of this.

**Exit codes (both):** `0` = SKIP (missing tools) or summary with no hard failures; `2` = tools present but compare failed; unsupported prologues count as unsupported in `*_ALL` summaries (not failures).

**Install (Debian/Ubuntu):** `gcc-riscv64-unknown-elf`, `binutils-riscv64-unknown-elf`; build [riscv-isa-sim](https://github.com/riscv-software-src/riscv-isa-sim) for `spike` (**not** `apt install spike` — that is the unrelated SPIFFE tool); no-sudo recipe in [`spike_diff/README.md`](../../softcpu/qemu/spike_diff/README.md#user-local-toolchain-no-sudo) (user-local `~/tools/bilisa-spike`, auto-detected via `$BILISA_TOOLS_DIR`); `qemu-system-riscv` (not `qemu-system-misc` on current Ubuntu/Debian) for `qemu-system-riscv32`; no-sudo recipe in [`qemu_diff/README.md`](../../softcpu/qemu/qemu_diff/README.md#user-local-qemu-no-sudo) (user-local `~/tools/bilisa-qemu`). Optional vendored trees: `$REPO/.tools/spike`, `$REPO/.tools/riscv-deb`, `$REPO/.tools/qemu-riscv-deb`.

**Still open (acceptance backlog):**

1. ~~Full pass images with `bil.out*` / custom-3 (trap shim or Spike/QEMU extension), not just RV32I prologues.~~ **Done (partial):** sealed NOP-shim on Spike **and** QEMU for all seven SoftISA-port pass jobs (regs/PC), both exercised live 2026-12-03 with user-local installs. **Native custom-3 execute + `out`/BKART2 compare: done via host interceptor** (`BILISA_SPIKE_NATIVE=1`, see above). A true Spike extension / QEMU TCG helper (RV32I executed by Spike/QEMU *and* custom-3 executed in-tool) remains optional.
2. ~~Taken-path CFG that branches *over* the first custom op (`v2_policy_pass`) — needs a richer cut or trap shim.~~ **Done under sealed mode** (prologue path still honest `SKIP`).
3. Misaligned `lh/lw/sh/sw` vs Spike `--misaligned` per [`bilisa-rv32i.md` §3](bilisa-rv32i.md).
4. QEMU mem-dump / `state_digest` compare; icount-bounded runs without `timeout`.

## `bilisa64/draft` reference differential (Spike / QEMU, RV64)

**DRAFT, opt-in, not in `verify.sh --quick`.**
[`scripts/bilisa64-ref-diff.sh`](../../scripts/bilisa64-ref-diff.sh) runs
[`softcpu/qemu/ref64_diff/`](../../softcpu/qemu/ref64_diff/README.md) (`make -C softcpu/qemu ref64-diff`).
It checks the C `bil_bilisa64.c` body **and** the Rust `BilVm64` golden `state_digest`s against an
independent RV64IMAC implementation, using every row of `tests/bilisa64/fixtures/` (112 named,
480 corpus and 1330 XL cases). Spike runs `rv64imafc`, QEMU `rv64i,m=true,a=true,c=true,f=true`;
F is used only by the XL interceptor (the guest runs with `mstatus.FS` off, so a guest F
instruction still traps illegal, as in the draft).

The reference runs the unmodified guest image. A trap shim outside the arena skips only the
custom-3 words that the draft retired successfully. A custom-0 / custom-2 (XL) word goes to the
**XL interceptor** (below); any other trap stops the run with all GPRs intact.

For each case the harness compares:
- `x1..x31`
- the pc against `mepc`
- the trap cause the draft exit maps to: Halt→3, EnvCall→11, IllegalInsn→2 with `mtval`,
  MemOob→5 or 7 (24 for an XL op, reported by the interceptor), PcOob→1 (a misaligned LR/SC/AMO: 4 or 5 for LR, 6 or 7 for SC/AMO — the A spec
  allows either the misaligned trap or an access fault; Spike raises the access fault, QEMU the
  misaligned trap)
- every arena byte
- the reference end state re-digested in the `state_digest64` shape, against the Rust golden

Live 2026-12-04 (XL legs added; the base cases are unchanged from the RV64A/C run, Spike 406 /
QEMU 282 pass):

| Reference | Pass | Fail | XFAIL | Skip |
| :--- | :--- | :--- | :--- | :--- |
| Spike 1.1.1-dev | 1457 | 0 | 3 | 462 |
| QEMU 11.1.2 | 1333 | 0 | 3 | 586 |

**XL interceptor.** Neither reference has XL, so the harness loads a small freestanding RV64
program ([`ref64_diff/xl_intercept/`](../../softcpu/qemu/ref64_diff/xl_intercept/), checked in as a
generated header) at a 64 KiB region outside the arena. On the illegal-instruction trap of an XL
word it carries out the op on the reference: the `gfx.*` f32 lanes use the reference FPU
(`fmul.s` / `fadd.s` / `fcvt.wu.s`, no fused ops), and every guest byte goes through the
reference's own loads and stores against the exact arena size. The XL semantics (descriptors,
tile state, preconditions, the `0xD002` draft ops, fault order, partial stores) are a third
from-the-spec implementation, since no reference defines them; cycle surcharges are not modelled
(`BudgetExceeded` stays `SKIP`). Result: of the 1330 `xl.txt` cases, 1051 pass on **both**
references: XL_GFX 33 of 34 named and 272 of 320 corpus, tile v2 all 4 named and 469 of 552
corpus, `0xD002` 253 of 400 corpus, and all 20 RV64 edges. The other 279 end `BudgetExceeded`
or in a caps/out-channel fault. XL MemOob is compared on QEMU too, because
the interceptor checks the arena bound itself.

RV64A / RV64C coverage: Spike passes 29 of the named `d64_a_*`, all 18 `d64_c_*` and 145 of the
160 A/C corpus cases (lines 320..479); QEMU 28, 16 and 91. With IALIGN = 16 a jump can no longer
leave `pc` misaligned, so `DEV-JALIGN` is retired and its nine former XFAILs now pass.

RV64M coverage: all 6 named `d64_m_*` cases pass on both references. Of the corpus cases that
contain M words, 121 pass on Spike and 70 on QEMU (266 and 137 M words in total).

Skips have no reference analogue: Crucible budget, caps and out-channel exits, custom-3 decode
faults, and CSR access. Spike also skips `FENCE.I`. QEMU also skips arena faults and
self-modifying code.

The harness catches both an injected oracle bit flip and a **shared** Rust+C SRAW bug with
re-blessed fixtures. In the second case lockstep stays 3070/3070, so only this harness sees the
bug. The same holds for RV64M: a shared `REM x/0 ⇒ 0` bug (RISC-V says ⇒ dividend), re-blessed,
keeps lockstep at 3110/3110 and fails `d64_m_div` on both Spike and QEMU. And for RV64A: a shared
`AMOMAXU`-as-signed bug, re-blessed, keeps lockstep at 12155/12155 and fails `d64_a_amomaxu_{w,d}`
on both references (and the spec test `bilisa64_ac_named_semantics`).

**Documented deviations (draft vs RISC-V).** These are deliberate draft semantics, run as
`XFAIL`; the case must actually differ, otherwise it counts as `XPASS` and fails:

| Tag | Draft | RISC-V (Spike / QEMU) |
| :--- | :--- | :--- |
| `DEV-FENCE` | `FENCE` with `fm != 0` (incl. `FENCE.TSO`) and `PAUSE` (`0x0100000f`) are `IllegalInsn`. | Both execute as fences/hints. |

**Differences that are not deviations** (the harness models them):
- `IllegalInsn` payload: the 32-bit word, or the 16-bit parcel for a reserved RV64C encoding —
  the same value RISC-V puts in `mtval`. It is bound into neither BKART64D nor `state_digest64`.
- Misaligned `LR`/`SC`/`AMO`: the draft faults `MemOob`; RISC-V raises the address-misaligned or
  the access-fault trap (both allowed), and the harness accepts either.
- `LR`/`SC` reservation: the draft (like Spike) lets `SC` succeed iff it targets the exact address
  of the last `LR`, at either width, even after an ordinary store by the same hart. QEMU's `SC` is
  a compare-exchange against the value `LR` loaded, so its outcome then depends on data; QEMU skips
  cases with a mixed-width, misaligned or store-intervened `SC` on a held reservation.
- Fetch coherence: the draft and Spike fetch coherently with stores. RISC-V without `FENCE.I`
  allows a stale fetch, and QEMU's TB cache shows it, so QEMU skips self-modifying cases.
- Misaligned data access within a page is allowed by the draft, by Spike with `zicclsm`, and by
  QEMU natively.

Not compared: cycles and budget, `out` and BKART64D (Crucible-only), and page-crossing
misaligned accesses that Spike would trap on. None occurred in the current corpus.

## XL on RV64 (`bilisa64/draft`)

**DRAFT, unsealed (2026-12-04).** XL_GFX (`custom-0`, every tariff) and the XL_SYS int8 tile v2
(`custom-2`, `tariff_id = 2`) run on the RV64 draft, and so does the unsealed XL_SYS systolic
draft profile (`tariff_id = 0xD002`, `BilVm64::new_xl_draft`, added later the same day).

- **One Rust engine, two XLENs.** `xl_gfx.rs` and `xl_sys/tile.rs` are generic over
  `bilisa/xl_host.rs::XlHost`. `BilVm` (RV32) and `BilVm64` (RV64) implement it. The sealed
  `bilisa/2` goldens (`v2g_*`, `v2t2_*`, the corpora) are unchanged and still pass, which shows the
  refactor kept RV32 behaviour bit for bit. `xl_sys/draft.rs` (`0xD002`) is generic over `XlHost`
  too; the V1 scalar stub stays RV32-only (`custom-2` under the flat tariff is `IllegalInsn` on
  RV64).
- **XLEN rules (draft):** descriptors stay u32 arena offsets. A register operand is the full
  64-bit value, not truncated: `≥ 2^32` ⇒ `MemOob`. 32-bit results (`gfx.dot4`,
  `gfx.pack_rgba8`) are sign-extended. Bad encodings report `IllegalInsn(word)`. BKART64D binds
  `tariff_id` (1, 2 or `0xD002`).
- **Cross-XLEN lockstep** (`tests/bilisa/test_bilisa64_xl.rs`): all 910 sealed `bilisa/2` XL
  fixtures (34 + 320 XL_GFX, 4 + 552 tile) and the 400-case `0xD002` draft corpus
  (`corpus_xl_draft.txt`) are replayed on `BilVm64` beside `BilVm`, one instruction at a time.
  After every step the exit, `pc`, cycles (including tile and draft surcharges), every arena byte
  and `x64 == sext32(x32)` must match. All 1310 agree end to end, including `out`, high-water and
  caps; 1228 of them execute 8607 XL ops, and there are 0 base-ISA divergences.
- **RV64-only edges** (hand-written expectations): sign extension of `dot4` / `pack_rgba8`;
  operands with bit 32 set ⇒ `MemOob` for `dot4` / `pack_rgba8` / `madd4` destination (no partial
  store) / `cfg_tile` / `atomic_add_c` (C untouched); `custom-2` under the flat tariff ⇒
  `IllegalInsn`; a draft op under tariff 2 or flat ⇒ `IllegalInsn`; a full `0xD002` epoch
  (`pulse_run`, `atomic_add_c`, `zero_tile` re-run, `halt_tile` then re-`cfg_tile`) with
  hand-computed `C` and cycle count.
- **C body** `bil_bilisa64.c` (independent port, `bil_bilisa64_init_tariff`) replays
  `tests/bilisa64/fixtures/xl.txt` (1330 cases, 560 at tariff 2, 405 at `0xD002`): exit / fault /
  cycles / high-water / caps / BKART64D / end-state digest all match; `make -C softcpu/qemu
  test-bilisa64` 15411/15411 (with the base RV64 fixtures).
- **Mutation controls:** a C zero-extension of `dot4`, a C pulse surcharge with 8 PE lanes, and a
  Rust RV64 host that truncates operands to u32 are each caught. For `0xD002`: a C `pulse_run`
  surcharge one cycle high fails C lockstep, and a Rust `atomic_add_c` that subtracts fails the
  RV64 edges and the fixture check.
- **Spike / QEMU:** no reference has XL; since 2026-12-04 the reference differential runs XL
  through an interceptor on the reference (see
  [the reference differential](#bilisa64draft-reference-differential-spike--qemu-rv64)), and
  `xl.txt` is part of it: 1051 of the 1330 cases pass on both Spike and QEMU.

## `bilisa/2` `tariff_id = 2` — XL pulse tariff + int8 tile (3A M3)

Path tag stays **`bilisa/2`**; the BKART2 `tariff_id` field is **`2`** for these jobs. `tariff_id = 1` rows above (all `v2_*` goldens, `bilisa2_*` jobs) and the V1 / SoftISA goldens are **frozen**; new tensor goldens use the new prefix `tests/bilisa/golden/v2t2_*`. Spec (normative): [`xl-sys.md` M3](xl-sys.md#m3--int8-tile-v2-bilisa2-tariff_id--2), [`bilisa-rv32i.md` §8.3](bilisa-rv32i.md#83-tariff_id--2-xl-pulse-profile-m3), descriptor shape in [`xl-gfx.md`](xl-gfx.md).

| Behavior | `tariff_id = 1` | `tariff_id = 2` |
|----------|-----------------|-----------------|
| Entry point | `BilVm::new_v2` | `BilVm::new_v2_tariff2` (`BilTariff::XlPulse`; V2 only) |
| Cycles | flat 1 / insn | flat 1 / insn **+ surcharge** on tile ops: `load_row_a`/`load_col_b` `⌈K/4⌉`, `pulse_mac` `⌈M·N/16⌉`, `store_slice_c` `⌈M·N/4⌉`, `cfg_tile` `0` |
| `custom-2` | V1 scalar `cfg_tile`/`pulse_mac`/`drain_acc` | int8×int8→i32 tile: `cfg_tile` (v2 cfg), `load_row_a`, `load_col_b`, `pulse_mac`, `store_slice_c`; `drain_acc` illegal |
| `custom-0` (XL_GFX) | live, flat | live, flat (no surcharge) |
| Tensor → `out` | n/a | guest `store_slice_c` + `bil.out_buf`; ratify `OutPred::Sha256Eq` |
| C body (`bil_bilisa.c`) | custom-0 live; custom-2 ⇒ `IllegalInsn` | custom-2 tile ops executed (`bil_bilisa_init_tariff`); custom-0 live |

### Pinned tensor goldens (`tariff_id = 2`)

Jobs `bilisa2_xl_tile_small` (2×3×4, 52 cycles) and `bilisa2_xl_tile_large` (8×8×16, 254 cycles); `max_out_bytes` = `4·M·N`, `max_mem_pages = 1`, caps `IoOutBounded`. `out` = the LE i32 tile emitted by `bil.out_buf`; expectation is an independent host matmul → `Sha256Eq` (small's `C[0][0]` is hand-derived: −16357). Fail twins differ in one sealed operand byte. Files: `tests/bilisa/golden/v2t2_tile_{small,large}_{pass,fail}.{code,out,artifact}_digest`; the C twin reads `tests/bilisa/fixtures/manifest_xl.txt` + `v2t2_*.bin` (+ `corpus_xl.txt`).

| Case | `out_digest` | `artifact_digest` (BKART2, `tariff_id = 2`) |
|------|--------------|----------------------------------------------|
| `tile_small_pass` | `55a3240666a8cb08beadf866999125588fdc4e4763db9b962435e9232bd152cd` | `2fac26c167dd58cb6725aace1b06883a1e2021264be4cd833dcfb09c12df7352` |
| `tile_small_fail` | `d8356125da2deefdd9599d357d96a3e4e117847c1ec2e41bab25cb9c6cf4de8d` | `479dec2acad506c3a4bea6b06997dec9e0e29dc06f98e112f5254a48b82560dd` |
| `tile_large_pass` | `62a1b82e69caff40d4f620244499862bab434e848b1a0ad6dc3fe06f61df13c4` | `0ab74b296b404e78dbc96d767515302c36972731589c780721ea9684f5e61029` |
| `tile_large_fail` | `e93df7adeb852ab396eee3e4b2818bbec810220bcfe8fc0b0111c0ab3a68b290` | `2517ded2e5226894353a97c63682a04fb24df15f501d8ef35d81999c8b3c8d52` |

C↔Rust lockstep: 4 named cases + 552-case `corpus_xl.txt` (cycle-ceiling sweep through every surcharge boundary, cfg/descriptor/op-substitution sweeps, random mutations) agree on exit/fault/cycles/BKART2 digest/end-state; `make -C softcpu/qemu test-bilisa`.

## Fixture `addi42`

Instructions: `addi x1, x0, 42` ; `ebreak` (Halt).

| Field | Value |
|-------|-------|
| Caps | `Compute` (`1`) |
| Budget | `max_cycles = 64`, `max_out_bytes = 8`, `max_mem_pages = 1` |
| Exit | `Halt`, `cycles = 2`, `out` empty, `x1 = 42` |

Code (8 bytes, LE): `93 00 a0 02 73 00 10 00`.

### Pinned digests (1A / `BilVm::run`)

| Field | SHA-256 |
|-------|---------|
| `code_digest` | `95cada9649027b280f82d587cd0f185ebd31a2b61742eac8aa728e0d049d76f8` |
| `out_digest` | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` |
| `artifact_digest` | `434ecc7811148e9137fc1fdacb12f79812cdebb061491502b77ca45ac4a94a21` |

`artifact_digest` uses the same `artifact_bytes` layout as SoftISA (`exit_tag ‖ cycles_le64 ‖ out_len_le32 ‖ out ‖ code_digest ‖ out_digest`).

Golden files: `tests/bilisa/golden/` (path prefix `bilisa/`, not `tests/system/golden/`).

Host check:

```text
cargo test -p bilkrnl-tests --test test_addi42_golden
```

`scripts/verify.sh` and SoftISA sealed jobs (`policy` / `rev4` / `rot4` / `sum4`) are unchanged; BilISA does not replace SoftISA PARITY or ratify-gate goldens.

## Fixture `pack8`

Job `bilisa_pack8` (`PATH_TAG=bilisa`). Self-contained 96-byte LE image; entry `0`.

| Offset | Content |
|--------|---------|
| `0x00` | `lui x1, 0` (`0x000000b7`) |
| `0x04` | `addi x1, x1, 64` (`0x04008093`) — descriptor address |
| `0x08` | `pack_rgba8 x5, x1` (`0x0a00828b`, custom-0 `funct7=0000101`) |
| `0x0c` | `ebreak` (`0x00100073`) |
| `0x40` | descriptor: `base=0x50`, `len_elems=4`, `stride_bytes=0`, `width_bytes=4` |
| `0x50` | lanes `f32` `0.0, 0.5, 1.0, 0.25` |

| Field | Value |
|-------|-------|
| Caps | `Compute` (`1`) |
| Budget | `max_cycles = 64`, `max_out_bytes = 8`, `max_mem_pages = 1` |
| Exit | `Halt`, `cycles = 4`, `out` empty (`ExactBytes("")`), `x5 = 0x40ff8000` |

Packing uses the live `pack_rgba8` rounding (`clamp(0,1) * 255 + 0.5`, truncate): R=`0x00`, G=`0x80`, B=`0xff`, A=`0x40`.

### Pinned digests (1A / `BilVm::run`)

| Field | SHA-256 |
|-------|---------|
| `code_digest` | `11fa2693f3b4fb50eeca416997505d4add25ccf985a4f4ffa136282f33942ff8` |
| `out_digest` | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` |
| `artifact_digest` | `0171b044c726fe890edc0573babde26745e46f006676339a6972fb81c4d32904` |

Golden files: `tests/bilisa/golden/pack8_pass.*`. Host check:

```text
cargo test -p bilkrnl-tests --test test_pack8_golden
```

## Fixture `dotpack`

Job `bilisa_dotpack` (`PATH_TAG=bilisa`). Self-contained 160-byte (`0xA0`) LE image; entry `0`. Chain: `dot4` → four `SW` of the scalar result → `pack_rgba8` → `ebreak`.

| Offset | Content |
|--------|---------|
| `0x00..0x3C` | 15 insns: `dot4 x6, x1, x2` (`0x0220830b`), 4× `sw x6, n(x3)`, `pack_rgba8 x5, x1` (`0x0a00828b`), `ebreak` |
| `0x40` / `0x50` / `0x60` | descriptors A / B / P: `base=0x70/0x80/0x90`, `len_elems=4`, `stride_bytes=0`, `width_bytes=4` |
| `0x70` | lanes A `f32` `1.0, 0.0, 0.0, 0.0` |
| `0x80` | lanes B `f32` `0.5, 0.0, 0.0, 0.0` |
| `0x90` | lanes P: zero initially; SW writes `0.5` bits ×4 |

| Field | Value |
|-------|-------|
| Caps | `Compute` (`1`) |
| Budget | `max_cycles = 64`, `max_out_bytes = 8`, `max_mem_pages = 1` |
| Exit | `Halt`, `cycles = 15`, `out` empty (`ExactBytes("")`), `x6 = 0x3f000000` (`0.5f32`), `x5 = 0x80808080` |

### Pinned digests (1A / `BilVm::run`)

| Field | SHA-256 |
|-------|---------|
| `code_digest` | `846e06663e6e75522d129e4ac081db97e226c0e1cd00363129f2dbbb5673243c` |
| `out_digest` | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` |
| `artifact_digest` | `a024e9b6c9e93ff945c6efeb3c79127e2c12b1cd979be9f4350a29a85b0cce65` |

Golden files: `tests/bilisa/golden/dotpack_pass.*`. Host check:

```text
cargo test -p bilkrnl-tests --test test_dotpack_golden
```

`Sha256Eq` over crucible `out` is deferred (no GFX→`out` path without XL_SYS `drain_acc`).

See also: [`bilisa-rv32i.md`](bilisa-rv32i.md) §7 (digests / path tag).

## XL_GFX (`custom-0`) in C (3A M3 leftover)

`gfx.dot4` / `gfx.madd4` / `gfx.pack_rgba8` are ported to `bil_bilisa.c` (`exec_xl_gfx`), mirroring `bilkrnl-core/src/bilisa/xl_gfx.rs` branch for branch. `custom-0` is tariff-independent (flat 1 cycle, no surcharge), so it runs under both `BILISA_TARIFF_FLAT1` and `BILISA_TARIFF_XL_PULSE`. SoftISA (`bil_isa.c`), V1 goldens, `v2_*` and `v2t2_*` goldens are **frozen**; the V1 `pack8` / `dotpack` goldens are V1 BKART digests, so the C (V2-only) twin is proven with *new* path-tagged fixtures instead (new prefix `v2g_*`).

| Contract point | C implementation |
|----------------|------------------|
| NaN canon | `dot4` result and every `madd4` lane store: any NaN (sign / payload / signalling) ⇒ `0x7fc00000`; non-NaN (incl. ±0, ±inf, denormals) bit-exact. `pack_rgba8` writes an integer, never a float |
| No FP contraction | `a*b` is rounded to f32 through a `volatile` before the add (`RNE(RNE(a*b)+c)`), independent of `-ffp-contract` / target FMA; verified under `-O3 -march=native -ffp-contract=fast` |
| Lane order | `dot4` folds lanes 0..3 left to right from `+0.0`; `madd4` does all loads (per lane: C, A, B) before any store, so overlapping lanes read the pre-op snapshot; faulted `madd4` stores nothing |
| `pack_rgba8` | `(u32)(clamp(v,0,1)*255 + 0.5)`; NaN lane ⇒ `0` (Rust `NaN as u32`, explicit in C — no UB); lane 0 = low byte; `rs2` ignored |
| Descriptor | 16 B `{base, len_elems, stride_bytes, width_bytes}`; `len_elems ≥ 4 && width_bytes == 4` else `MemOob`; `stride 0 ⇒ 4`; `lane*stride` / `base+off` overflow ⇒ `MemOob`; each word/lane load uses `LW` bounds + page high-water |
| Decode | `funct3 != 0` or `funct7 ∉ {1,2,5}` ⇒ `IllegalInsn(word)`; `rd = x0` discards |

**Lockstep.** `cargo test -p bilkrnl-tests --test test_bilisa_xl_gfx_c` (a) checks 34 named cases against hand-written expectations independent of the interpreter, (b) generates a 320-case deterministic corpus (NaN / inf / denormal / payload lanes, mutated descriptors, junk `custom-0` words), (c) asserts tariff 1 ≡ tariff 2 architectural results, and (d) pins `tests/bilisa/fixtures/{manifest_gfx.txt,corpus_gfx.txt,v2g_*.bin}` + `tests/bilisa/golden/v2g_*`. `make -C softcpu/qemu test-bilisa` then reproduces exit / fault / cycles / BKART2 / full end-state digest per case in C, and replays the same cases under tariff 2 (architectural fields only; BKART2 binds `tariff_id`). Regenerate after an intentional contract change: `BILISA_BLESS=1 cargo test -p bilkrnl-tests --test test_bilisa_xl_gfx_c`.
