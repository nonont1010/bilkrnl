# BilISA digest parity (path-tagged)

Sibling to [`softcpu/PARITY.md`](../../softcpu/PARITY.md). SoftISA rows stay on the stock verify path; BilISA fixtures use **`PATH_TAG=bilisa`** (`bilkrnl_core::bilisa::PATH_TAG`) so goldens never alias SoftISA digests.

![BilISA architecture: monitor, PolicyStore, BilVm, chamber_ratify, digests, SoftISA sibling path](../assets/examples/bilisa-architecture.svg)

*BilISA kernel path today: `BilVm::run` → `zeroize` → `chamber_ratify` (no `EnclaveSlot` yet). Path tag `bilisa` keeps goldens apart from `softisa`. More figures: [BILISA-GRAPHICS.md](BILISA-GRAPHICS.md).*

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

Pinned digests are listed in the golden files (and asserted by the host test); they are filled in when Task 4 lands.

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