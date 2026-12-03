# BilISA V1 — RV32I-compatible base

[← Documentation hub](../README.md)

**Doc status:** Phase 1 research datasheet · **ISA posture:** RISC-V–compatible, **not** certified or trademark-branded  
**ADR:** [`adr/0001-bilisa-rv-crucible.md`](../adr/0001-bilisa-rv-crucible.md)

---

## 1. Purpose and status

**BilISA** is the staged strategic ISA for Crucible sealed workloads: an **RV32I-compatible** 32-bit integer base, with **XL_GFX** and **XL_SYS** customs confined to the RISC-V **custom** opcode quadrants (see [§7](#7-custom-opcode-reservation)). This document defines **V1 = RV32I subset only**; extension op sketches live in [`xl-gfx.md`](xl-gfx.md) and [`xl-sys.md`](xl-sys.md) (Phase 2–3).

| Claim | Posture |
|-------|---------|
| Instruction semantics (V1) | Match published **RV32I** behavior for the included mnemonics |
| Product naming | **BilISA** (project brand); describe as “RISC-V–compatible research BilISA” |
| Certification / logo | None; no “official RISC-V” or ratified-profile claims unless membership + conformance are pursued later |
| Default sealed path | **[`SOFTISA.md`](../SOFTISA.md)** (ACC/`u8` PC, 11 opcodes, **BIL1**) remains the sealed default until a BilISA Crucible path reaches **PARITY-class** digests |

*(Licensing and trademark notes in ADR and [`2a-bilisa-crucible.md`](../roadmap/2a-bilisa-crucible.md) are informational, not legal advice.)*

---

## 2. Crucible trust order

Isolation substrate: **Crucible** (alias: blast chamber). Trust is **not** granted on halt alone.

```
load → run → dispose → crucible_ratify → digest
```

| Stage | Role |
|-------|------|
| **load** | Copy sealed image + policy (`max_cycles`, `max_out_bytes`, caps ceiling, mem budget) into the guest arena |
| **run** | Interpret until `Halt`, budget fault, or architectural trap |
| **dispose** | Tear down mutable guest state; freeze attested fields (`out`, digests, exit tag, cycles, caps_at_exit) |
| **crucible_ratify** | `RatifySpec`: allowed exits, ceilings, caps monotonicity, **OutPred** |
| **digest** | `artifact_digest` over exit + cycles + `out` + `code_digest` + `out_digest` (path-tagged; see [§7](#7-digests--outpred-v1)) |

BilISA does not relax dispose-before-ratify. Host escape via guest “syscall” encodings is out of scope for V1 (illegal or chamber-defined fault).

---

## 3. Machine model

Direct, sequential execution: one architectural commit per instruction retire (no branch speculation in the reference model).

| Resource | V1 model | Notes |
|----------|----------|-------|
| **GPRs** | `x0`–`x31`, `x0` hard-wired **zero** | RV32I calling convention applies to demos; ABI doc deferred |
| **PC** | `u32` | Current instruction address; 4-byte aligned fetches for 32-bit instructions |
| **RAM** | Little-endian linear byte array | Load/store width LE; misaligned access policy = **RV32I** (allowed at byte/halfword/word granularity per spec) |
| **Cycles** | `u64` architectural tariff budget | V1 charges a deterministic flat tariff of `1` before cap/fetch; see [§6](#6-architectural-time) |
| **`out`** | Bounded byte FIFO | `max_out_bytes`; overflow → architectural fault |
| **Caps** | `Cap` poset (Crucible) | Same weaken-only ratchet as SoftISA: `None < Compute < IoOutBounded`; see [SOFTISA.md — Capability ratchet](../SOFTISA.md#capability-ratchet) |

![BilISA CPU model: architectural state, accounting, XL tile state and Crucible trust order](../assets/examples/bilisa-cpu-model.svg)

*Figure 1 — `BilVm` machine model. Every access feeds the same `BudgetAccount` (first and last byte → page high-water); `sys.drain_acc` is the only writer of `out` and needs `IoOutBounded`. See also the [graphics gallery](BILISA-GRAPHICS.md).*

**Endianness:** all multi-byte quantities in RAM and instruction immediates are **little-endian** (RISC-V default).

**Image container:** BilISA supports two load shapes:

1. **Raw RV32I blob** (legacy fixtures): bytes passed directly to `BilVm::new` / `BilVm::new_v2` (entry 4-byte-aligned; no header). `code_digest` is SHA-256 of those raw bytes only.
2. **Sealed `BI32` image** (`bilkrnl-core::bilisa::image::BilIsaImage`): 32-byte header + code. Reserved and pad bytes are **zero-checked** (non-zero ⇒ `BilIsaImageError::ReservedNonZero`). SoftISA `BIL1` is **not** accepted (`BadMagic`). Use [`BilIsaEnclaveSlot::load_sealed`] or decode then `load`.

**`BI32` header layout (`BILISA_HEADER_LEN = 32`, max code **64 KiB**):**

| Off | Size | Field |
|-----|------|-------|
| 0 | 4 | magic `BI32` |
| 4 | 4 | `entry` LE `u32` |
| 8 | 4 | `code_len` LE `u32` |
| 12 | 1 | `path_tag` (`0` = `bilisa`, `1` = `bilisa/2`) |
| 13 | 1 | `initial_caps` (`0/1/2`) |
| 14 | 2 | reserved (must be `0`) |
| 16 | 8 | `max_cycles` LE `u64` |
| 24 | 4 | `max_out_bytes` LE `u32` |
| 28 | 2 | `max_mem_pages` LE `u16` |
| 30 | 2 | pad (must be `0`) |
| 32… | `code_len` | RV32I code |

**Collision note:** the first little-endian word of a `BIL1` header (`"BIL1"` = `0x314c4942`) and of `BI32` (`0x32334942`) are **not** valid RV32I opcodes under strict decode, so a mistaken SoftISA or sealed blob fed as raw RV32I faults as illegal rather than executing (host-tested in `bilisa::tests`).

---

## 4. V1 RV32I subset

V1 implements the **RV32I** base integer ISA only. Mnemonics and encodings follow the public RISC-V specification for the operations listed below.

### Included (V1)

| Class | Mnemonics |
|-------|-----------|
| **U-type** | `LUI`, `AUIPC` |
| **J-type** | `JAL` |
| **I-type (jump/load/immediate)** | `JALR`; `LB`, `LH`, `LW`, `LBU`, `LHU`; `ADDI`, `SLTI`, `SLTIU`, `XORI`, `ORI`, `ANDI`; `SLLI`, `SRLI`, `SRAI` |
| **S-type** | `SB`, `SH`, `SW` |
| **B-type** | `BEQ`, `BNE`, `BLT`, `BGE`, `BLTU`, `BGEU` |
| **R-type** | `ADD`, `SUB`, `SLL`, `SLT`, `SLTU`, `XOR`, `SRL`, `SRA`, `OR`, `AND` |
| **Synchronization** | `FENCE` (I/O `fence` subset as RV32I; `fence.tso` / `pause` = **illegal** unless added explicitly) |
| **System (minimal)** | **V1 (`bilisa`)**: `ECALL` and `EBREAK` both retire as **Halt** (frozen stub; no host syscall). **`bilisa/2`**: `EBREAK` (`0x00100073`) → **Halt**; `ECALL` (`0x00000073`) → fault **`EnvCall`**; every other `SYSTEM` word is illegal. See [§7.1](#71-custom-3-crucible-control-bilisa2) and [§8.1](#81-bilisa2-bkart2-framing) |

### Explicitly excluded (V1)

| Extension | Reason |
|-----------|--------|
| **M** | Integer multiply/divide/rem |
| **A** | Atomics (`LR`/`SC`, `AMO*`) |
| **F** / **D** | Single/double float |
| **C** | Compressed (`RVC`) 16-bit instructions |
| **V** | Vector |
| **Zicsr** / **Zifencei** | CSR and `fence.i` (no PC/CSR model in V1 crucible stub) |
| **RV64** | `*W` ops, 64-bit registers, `LD`/`SD`, upper XLEN |
| **H** | Hypervisor |
| **B** (bitmanip), **K** (crypto), **P** (packed SIMD), etc. | Standard and semi-standard extensions not in RV32I base |

Any encoding reserved for the above or for unallocated **custom** quadrants decodes as **illegal instruction** in V1 (see [§5](#5-encoding--illegal-instruction)).

---

## 5. Encoding and illegal-instruction

### Strict-decode profile (V1)

BilISA V1 names its decoding policy the **Strict-decode profile (V1)**. Any encoding not explicitly defined by the V1 table decodes to `IllegalOpcode`, including `pause`, noncanonical `SYSTEM` encodings, unknown custom function fields, and encodings from excluded extensions. This is an intentional stricter-than-loose-compatible policy: reserved or undefined encodings are never accepted as NOPs or aliases.

- **Instruction length:** 32 bits, little-endian in memory (`inst[7:0]` at `PC`).
- **Illegal instruction:** any 32-bit word that is not a listed V1 RV32I encoding, any **16-bit** fetch pattern (compressed not supported), any opcode routed to unallocated custom space (§7), and any excluded extension opcode.
- **Undefined `funct3`/`funct7`/`opcode` combinations:** illegal (do not treat as NOP). V1 reports `IllegalOpcode(opcode)`; **`bilisa/2`** reports `IllegalInsn(word)` (full 32-bit word) — see [§7.1](#71-custom-3-crucible-control-bilisa2).
- **Writes to `x0`:** no architectural register write (RV32I rule).
- **`JALR` LSB of target:** cleared to 0 per RISC-V.
- **Shift immediate encodings:** `SLLI`/`SRLI`/`SRAI` shamt range per RV32I; illegal shamt → illegal instruction (implementation choice must match goldens).
- **PC alignment:** `JAL`/`branch` targets follow RV32I; PC-on-fault reporting is implementation-defined but stable per fixture.

Reference bit patterns: use the canonical RISC-V instruction encoding chapters; this repo does not duplicate opcode hex tables in V1.

---

## 6. Architectural time

Architectural time follows [ADR-0002](../adr/0002-architectural-time-tariff.md): `cycles` is a deterministic tariff counter, not wall-clock or implementation timing. Every V1 step follows the normative order **charge → cap → fetch → decode → execute**. The V1 tariff is flat `1` per instruction, including instructions that subsequently fault. `bilisa/2` keeps **`tariff_id = 1`** (flat 1 cycle / insn, including XL ops) — a non-flat XL tariff (closed-form cost by descriptor counts) **requires a new `tariff_id`** and new goldens; it must not silently re-price `tariff_id = 1`. 3A M3 ships exactly that: **`tariff_id = 2`**, the XL pulse profile ([§8.3](#83-tariff_id--2-xl-pulse-profile-m3)).

![BilISA target microarchitecture: in-order core, retire-time accounting, post-commit XL engines, base+bound SRAM, MICRORESET](../assets/examples/bilisa-microarchitecture.svg)

*Figure 3 — **Target model, not shipped RTL** (ADR-0002 + [3A research](../research/2026-11-30-bilisa-crucible-isa-microarch.md)). Physical speedups (pipelining, banking, array width) may change wall time but never tariff `cycles`, `out`, or digests.*

---

## 7. Custom-opcode reservation

Custom BilISA extensions use only the RISC-V **custom-0 … custom-3** primary-opcode quadrants (`inst[6:0]` in the ratified unprivileged encoding map). Hex values in the table below are the RISC-V unprivileged **custom-*** major opcodes; BilISA assigns **owners** for compatible research use — not RVI certification or trademark claims.

In the V1 `BilVm` (`PATH_TAG=bilisa`), custom space is **not** all-illegal: `gfx.pack_rgba8` (custom-0) and `sys.cfg_tile` / `sys.pulse_mac` / `sys.drain_acc` (custom-2) are live. Every other custom-0..3 encoding (unknown `funct3`/`funct7`, all of custom-1 and custom-3) remains **illegal**. Under **`bilisa/2`** (`PATH_TAG_V2`), custom-3 additionally decodes the three Crucible control ops in [§7.1](#71-custom-3-crucible-control-bilisa2); custom-1 stays illegal. Under **`bilisa/2` `tariff_id = 2`** the custom-2 space is the int8 tile v2 profile of [`xl-sys.md`](xl-sys.md#m3--int8-tile-v2-bilisa2-tariff_id--2) (`load_row_a` / `load_col_b` / `store_slice_c` live; `cfg_tile` / `pulse_mac` redefined; `drain_acc` illegal) — see [§8.3](#83-tariff_id--2-xl-pulse-profile-m3).

![BilISA ISA map: RV32I base, custom-0 XL_GFX, custom-1 AME reserve, custom-2 XL_SYS, custom-3 future control](../assets/examples/bilisa-isa-map.svg)

*Figure 2 — Opcode map. Solid green = decoded (`dot4`/`madd4`/`pack_rgba8`, `cfg_tile`/`pulse_mac`/`drain_acc` in V1; custom-3 `bil.weaken`/`bil.out`/`bil.out_buf` under `bilisa/2` only). Dashed amber = reserved/empty. V1 custom-3 stays illegal.*

### Allocation table (frozen)

| Quadrant | `opcode[6:0]` (binary) | Hex (`inst[6:0]`) | Owner | V1 behavior |
|----------|------------------------|-------------------|-------|-------------|
| **custom-0** | `0001011` | `0x0B` | **XL_GFX** | `pack_rgba8` live (`funct3=0`, `funct7=0b0000101`); all else illegal; see [`xl-gfx.md`](xl-gfx.md) |
| **custom-1** | `0101011` | `0x2B` | **AME collision reserve** | Illegal and intentionally empty because draft AME also uses opcode `0x2B`; never XL_GFX overflow |
| **custom-2** | `1011011` | `0x5B` | **XL_SYS** | `cfg_tile` / `pulse_mac` / `drain_acc` live (`funct3=0`); all else illegal; `drain_acc` needs `IoOutBounded`; see [`xl-sys.md`](xl-sys.md) |
| **custom-3** | `1111011` | `0x7B` | **Crucible control** (`bilisa/2`) | **V1: illegal.** `bilisa/2`: `bil.weaken` / `bil.out` / `bil.out_buf` live (`funct3=000`); all else illegal; see [§7.1](#71-custom-3-crucible-control-bilisa2) |

Rules:

1. No XL_GFX / XL_SYS opcode ships in the RV32I V1 interpreter without an update to this table.
2. Do not repurpose standard RV32I encodings for customs.
3. **funct3 / funct7 / immediate layouts** for XL ops are **not** fixed here — see Encoding sections in [`xl-gfx.md`](xl-gfx.md) and [`xl-sys.md`](xl-sys.md).
4. XL_GFX growth remains on custom-0 under new `funct7` assignments, or may use a future custom-3 allocation; it must not use custom-1.

Older RISC-V manuals associated custom-2/custom-3 with RV128 encoding lore. Current guidance reserves all four custom major opcodes for non-standard extensions. BilISA therefore uses custom-2 for XL_SYS and assigns custom-3 to Crucible control (`bilisa/2`).

### 7.1 custom-3 Crucible control (`bilisa/2`)

Closes the Crucible gap that kept V1 from expressing SoftISA's `weaken` + `out` pattern. Only decoded when the VM runs under **`bilisa/2`**; the V1 interpreter (`PATH_TAG=bilisa`) keeps custom-3 illegal so V1 goldens cannot churn. custom-1 (`0x2B`, AME collision reserve) remains illegal under both paths.

**Common rules.** `opcode = 0x7B`, `funct3 = 000`, **`rd = x0`**. Undefined `funct7`, non-zero `funct3`, `rd ≠ x0`, or any operand field that the table requires to be `x0` but is not ⇒ illegal (strict-decode; faults `IllegalInsn(word)` under `bilisa/2`). Charge order is unchanged (charge tariff → `Compute` cap → fetch → decode → execute, [ADR-0002](../adr/0002-architectural-time-tariff.md)); the per-op capability and `out`-budget checks below are part of *execute*.

| Mnemonic | `funct7` | Form | Semantics |
|----------|----------|------|-----------|
| `bil.weaken` | `0000001` | I-type shape: `imm[11:5] = 0000001` (the `funct7` field), **`imm[4:0]` = Cap byte** (`0` None, `1` Compute, `2` IoOutBounded; the `rs2` field slot), `rs1 = x0`, `rd = x0` | `caps ← CapPoset::weaken(caps, Cap::from_u8(imm[4:0]))`. A strengthen attempt **or** an unknown Cap byte (`3..=31`) ⇒ fault `MissingCap`; `caps` unchanged. Encoding of `bil.weaken Compute` = `0x0210007B` |
| `bil.out` | `0000010` | R-type: `rs1` = value, `rs2 = x0`, `rd = x0` | Requires `caps ≥ IoOutBounded` (else `MissingCap`). Charge **1** out byte first (overflow ⇒ `OutOverflow`, nothing appended); append **low 8 bits** of `x[rs1]` to `out` |
| `bil.out_buf` | `0000011` | R-type: `rs1` = guest `ptr`, `rs2` = `len`, `rd = x0` | Requires `caps ≥ IoOutBounded`. Charge **`len`** out bytes first (overflow ⇒ `OutOverflow`); then bounds-check `[ptr, ptr+len)` through the normal memory path (OOB ⇒ `MemOob`; first and last byte feed the page high-water). **All-or-nothing:** `out` is appended only if both succeed. `len = 0` is a no-op (no charge beyond the tariff, no bounds check). When both would fault, `OutOverflow` wins (charge-first) |

Once any of these faults, the run ends (`ExitReason::Fault`); a partially-charged out budget on a faulted op is not observable except through the fault. Weakening to `None` makes the **next** step fault `MissingCap` (the `Compute` gate), so sealed workloads weaken to `Compute` immediately before `EBREAK`.

**Fault taxonomy (additive).** `FaultKind` (shared enum) gains `EnvCall` and `IllegalInsn(u32)`; SoftISA never produces them and keeps `IllegalOpcode(u8)`.

| `FaultKind` | Produced by | Meaning |
|-------------|-------------|---------|
| `EnvCall` | `bilisa/2` | `ECALL` retired |
| `IllegalInsn(u32)` | `bilisa/2` | Undefined/illegal encoding; payload = the **full 32-bit instruction word** (V1 truncated this to `IllegalOpcode(u8)`) |
| `IllegalOpcode(u8)` | SoftISA, V1 BilISA | unchanged |

`XlDescriptor`, `XlState`, `MisalignedFetch` from the research table are **deferred** (not wired in M1; `PcOob` keeps its name for misaligned/out-of-range fetch).

**Pinned f32 (XL_GFX; restated, no behavior change).** IEEE-754 binary32, round-to-nearest-even, **no FP contraction** (`gfx.madd4` is `RNE(RNE(a*b)+c)`, not fused), lanes folded **left to right**, NaN results canonicalised to `0x7fc00000` (RISC-V F canonical NaN). A second body (C, RTL) must disable contraction (`-ffp-contract=off` or equivalent). See [`xl-gfx.md`](xl-gfx.md). **Conformance note:** the Rust oracle implements RNE, no contraction and left-fold lane order today; NaN *canonicalisation* is a normative requirement that the oracle does **not** yet enforce (NaN inputs are not exercised by any golden and no XL result reaches `out` before M3) — closing that gap is deferred to the M2 second-body / M3 work and must not change any pinned digest.

---

## 8. Digests / OutPred (V1)

Crucible artifacts remain comparable to SoftISA framing (`code_digest`, `out_digest`, `artifact_digest`) but **verification paths must be tagged** so SoftISA goldens and BilISA goldens never silently alias.

| Field | BilISA V1 policy |
|-------|------------------|
| `code_digest` | SHA-256(sealed **code** bytes only, not header) |
| `out_digest` | SHA-256(`out`) |
| `artifact_digest` | Same composition as SoftISA (`exit_tag ‖ cycles ‖ out ‖ code_digest ‖ out_digest`) |
| Path tag | Fixtures, CI greps, and [`PARITY.md`](PARITY.md) siblings keyed **`bilisa/`** vs **`softisa/`** |

**OutPred (V1 demos):** default **`ExactBytes`** — ratify compares disposed `out` to a constant byte sequence (same pattern as [`SOFTISA-GUIDE.md`](../SOFTISA-GUIDE.md) workloads). **Sha256Eq** / **LenLe** are reserved for XL_GFX / XL_SYS tensor outputs (ADR-0001); not required for RV32I-only smoke tests. From 3A M3 the `bilisa/2` `tariff_id = 2` tensor jobs ratify with `OutPred::Sha256Eq` over the honest `bil.out_buf` bytes ([§8.3](#83-tariff_id--2-xl-pulse-profile-m3)).

Until BilISA PARITY exists, production sealed jobs and verify gates remain on the SoftISA path.

### 8.1 `bilisa/2` BKART2 framing

Path tag **`bilisa/2`** (`PATH_TAG_V2`) is a **new** path; V1 `bilisa` and SoftISA keep today's `artifact_bytes` (no prefix) and their goldens. Under `bilisa/2` the artifact digest is `SHA-256(BKART2 bytes)`:

```text
"BKART2\0" ‖ isa_id_u32_le ‖ isa_version_u16_le ‖ tariff_id_u16_le ‖ fault_kind_u16_le
  ‖ exit_tag_u8 ‖ cycles_u64_le ‖ out_len_u32_le ‖ out ‖ code_digest ‖ out_digest
```

| Field | Width | `bilisa/2` value |
|-------|-------|------------------|
| magic | 7 B | `"BKART2\0"` (`42 4b 41 52 54 32 00`) |
| `isa_id` | u32 LE | `2` (BilISA; SoftISA would be `1`) |
| `isa_version` | u16 LE | `2` |
| `tariff_id` | u16 LE | `1` — flat 1 cycle / insn (see [§6](#6-architectural-time)); **`2`** — XL pulse profile ([§8.3](#83-tariff_id--2-xl-pulse-profile-m3)); a different tariff ⇒ a different id; `0xD002` — **DRAFT / UNSEALED** XL_SYS systolic draft profile, ids `0xD…` are never sealed ([`xl-sys.md` DRAFT](xl-sys.md#draft--systolic-extension-profile-bilisa2-tariff_id--0xd002)) |
| `fault_kind` | u16 LE | `0` for `Halt` / `BudgetExceeded`; otherwise the code below |
| `exit_tag` | u8 | `0` Halt, `1` BudgetExceeded, `2` Fault (same as legacy `artifact_bytes`) |
| `cycles`, `out_len`, `out`, `code_digest`, `out_digest` | as legacy | same widths/encoding as SoftISA `artifact_bytes` |

Total length = 7 + 4 + 2 + 2 + 2 + 1 + 8 + 4 + `out_len` + 32 + 32 = `94 + out_len`.

**`fault_kind_u16` map (stable; additive only):**

| Code | `FaultKind` |
|------|-------------|
| `0` | none (Halt / BudgetExceeded) |
| `1` | `IllegalOpcode(_)` (payload not bound) |
| `2` | `PcOob` |
| `3` | `MemOob` |
| `4` | `HostEscapeAttempt(_)` (payload not bound) |
| `5` | `MissingCap` |
| `6` | `OutOverflow` |
| `7` | `EnvCall` |
| `8` | `IllegalInsn(_)` (the word is bound only indirectly via `code_digest`) |

**Ratify.** `bilisa::digest::bilisa_ratify(res, spec)` applies the same `chamber_ratify` policy checks, then replaces the returned `artifact_digest` with the BKART2 digest. V1 BilISA jobs keep calling `chamber_ratify` unchanged.

**Registry.** `bilisa/2` jobs are named `bilisa2_<workload>` (`bilisa2_policy`, `bilisa2_rev4`, `bilisa2_rot4`, `bilisa2_sum4`, `bilisa2_cmp4`, `bilisa2_lenN`, `bilisa2_pack2`). Their sealed payloads and `ExactBytes` equal the SoftISA twins; **`cycles` and `code_digest` (hence the artifact digest) differ** because the guest is RV32I, not SoftISA. Goldens: `tests/bilisa/golden/v2_*`.

### 8.2 Dispose lifecycle and zeroize manifest (M2)

BilISA has the same single-flight lifecycle as the SoftISA `EnclaveSlot`, as a separate type so SoftISA behaviour is untouched: `bilisa::slot::BilIsaEnclaveSlot` — phases `Loaded` → `Ran` → `Disposed`. Second `load` while not disposed → `BilLoadError::Busy`; a bad sealed header → `BilLoadError::Image`; a bad raw image → `BilLoadError::Init(FaultKind)`; `run` twice → `RunError::AlreadyRan`; `run` after dispose → `RunError::Disposed`; `dispose` is idempotent and also valid straight from `Loaded`. `bil_blast(slot, path, code, entry, budget, caps)` = load → run → dispose. **The caller ratifies only after dispose** (`bilisa_ratify` for `bilisa/2`, `chamber_ratify` for V1). Unlike SoftISA's slot (which zeroes a memory clone), `dispose` calls the real `BilVm::zeroize` on the live VM and then snapshots every manifest field into a `BilResidue` (`disposed_residue(id)`, TC-14 probe).

**Normative zeroize manifest** — a conforming second body (e.g. C `bil_bilisa.c`) must clear exactly these on dispose:

| # | State (`BilVm` field) | After dispose | C body field |
|---|-----------------------|---------------|--------------|
| 1 | `mem` — whole arena, all `max_mem_pages × 4096` bytes (code, sealed data, stack/scratch) | every byte `0x00`; length kept | `mem` |
| 2 | `out` — guest output buffer | emptied (bytes zeroed first) | `out`, `out_len` |
| 3 | `x[0..32]` — integer register file | all `0` | `x[32]` |
| 4 | `pc` | `0` | `pc` |
| 5 | `caps` | `Cap::None` | `caps` |
| 6 | `account` — `cycles`, `out_bytes`, `mem_high_water_pages` | all `0` (`BudgetAccount::default()`) | `account` |
| 7 | `xl_sys` — tile cfg (`m,n,k,accum_w_bits,a_base`), `pulse_ctr`, private `configured`, private `acc`; **M3 tile v2:** `a_stage` / `b_stage` int8 staging, `acc` i32 tile, `rows` / `cols` / `k_ctr` counters, operand kind | `XlSysState::default()` (staging and accumulator bytes are overwritten with `0` before release) | `xl_sys` (C body: fixed-size tile arrays + counters, all zero) |

**Retained (non-secret configuration, not residue):** `budget` (the ratify contract), `path` (`V1`/`V2`), `tariff` (`tariff_id`, part of the artifact), `code_digest` / `code_len` (public image identity — they appear in the artifact). The returned `EnclaveResult` (`out` copy, digests) is the *intended* output and outlives dispose; everything above does not.

TC-14 for BilISA (`tests/integration/test_bilisa_dispose.rs`) drives a workload that dirties all seven rows (control test proves it on a bare VM), disposes through the slot, and asserts each row; `BilResidue::is_clear` is checked field-by-field for non-vacuity.

**Retire-trace hook (future, not implemented).** A per-retire record `(pc, insn_word, rd, rd_value, mem_addr?, cycles_after)` emitted by `BilVm::step` is the intended DPI/Spike differential interface. M2 lockstep compares final results only (`code_digest`, `out_digest`, BKART2 artifact digest, `exit`/fault, `cycles`).

### 8.3 `tariff_id = 2` XL pulse profile (M3)

Adds a second `bilisa/2` tariff **without touching `tariff_id = 1`**: V1 `bilisa`, SoftISA and every frozen `tests/bilisa/golden/v2_*` digest keep flat-1 semantics and bytes. A VM runs under one tariff for its whole life: `BilVm::new_v2` / `BilIsaEnclaveSlot::load` ⇒ `BilTariff::Flat1` (`tariff_id = 1`, default); `BilVm::new_v2_tariff2` / `BilIsaEnclaveSlot::load_with_tariff(…, BilTariff::XlPulse, …)` ⇒ `tariff_id = 2`, **`bilisa/2` only** (V1 + tariff 2 is refused at load). Ratify with `bilisa_ratify_tariff(res, spec, tariff)`; BKART2 bytes carry the tariff in the `tariff_id` field (`02 00`), so a tariff-1 and a tariff-2 artifact of the same bytes can never share a digest.

| Aspect | `tariff_id = 2` |
|--------|-----------------|
| RV32I + custom-3 (`bil.*`) + XL_GFX | identical to `tariff_id = 1`, flat 1 cycle per retired instruction |
| XL_SYS (custom-2) | int8 tile v2 profile: descriptors, cfg, `load_row_a` / `load_col_b` / `pulse_mac` / `store_slice_c`, **normative in [`xl-sys.md`](xl-sys.md#m3--int8-tile-v2-bilisa2-tariff_id--2)** |
| Base charge | unchanged — 1 cycle, charged **first** for every instruction (ADR-0002 order), including faulting ones |
| XL surcharge | one extra tariff event inside *execute* of a live tile op, after the op's state preconditions and before any descriptor/data access or state change; closed form of `M,N,K` only |
| Surcharge over budget | `BudgetExceeded` exit, `pc` unchanged, `cycles` keeps the over-limit total (as the base charge) |

Surcharge table (extra cycles; `⌈·⌉` = ceiling division): `cfg_tile` `0` · `load_row_a` / `load_col_b` `⌈K/4⌉` · `pulse_mac` `⌈M·N/16⌉` · `store_slice_c` `⌈M·N/4⌉`; a full epoch of tile ops costs `T(M,N,K) = 1 + (M+N)(1+⌈K/4⌉) + K(1+⌈M·N/16⌉) + (1+⌈M·N/4⌉)`. This is an architectural tariff, **not** the physical array's cycle count (ADR-0002 §4: RTL may pipeline/bank/widen freely).

**Registry.** Tensor jobs are `bilisa2_xl_tile_small` and `bilisa2_xl_tile_large`: path tag stays `bilisa/2`, tariff `2`, `OutPred::Sha256Eq` over the `4·M·N`-byte i32 tile. Goldens: `tests/bilisa/golden/v2t2_*` (new prefix; `v2_*` are frozen). A second body must implement the same profile; the C body does for the M3 fixtures (`bil_bilisa_init_tariff`).

---

## 9. SoftISA comparison (V1)

| Dimension | SoftISA (sealed default) | BilISA V1 (Crucible research) |
|-----------|--------------------------|----------------------------------|
| **Registers** | `ACC` (`u8`) | `x0`–`x31` (32-bit) |
| **PC** | `u32`, byte-oriented fetch | `u32`, 32-bit instruction fetch |
| **Addressing** | `u16` absolute in 11 opcodes | RISC-V load/store / branch / `AUIPC`+`JALR` |
| **Opcode count** | 11 + `Weaken` + host-trap range | Full RV32I listed set (§4) |
| **Image** | **BIL1**, max 64 KiB code | BIL1-compatible staging; BilISA magic TBD |
| **Caps** | `None < Compute < IoOutBounded` | Same poset at Crucible boundary |
| **Chamber boundary** | `chamber_ratify` + dispose gate | Identical trust order; Crucible naming preferred |
| **Verify default** | `softcpu/PARITY.md`, in-tree goldens | Experimental; no churn on SoftISA greps |

---

## 10. Future RV64 path

The sealed V1 base remains RV32I. Any RV64 evolution is a separate `bilisa64/` path with separate fixtures and digests, not an in-place widening of `bilisa/`. XL descriptors are frozen as **`u32` arena offsets**, so their memory representation remains stable across RV32 and any future RV64 host-register model.

---

## 11. Non-goals

- Full **RV64GC**, **V**, privileged multi-hart, or hypervisor profiles.
- In-tree FPGA / RTL mandatory for BilISA day one.
- Replacing SoftISA goldens or BIL1 demos without dual-path policy.
- Vulkan-class GPU stack, driver model, or Google TPU clone (**XL_SYS** is a dataflow sketch, not third-party IP).
- Disney / **TRON** trademarks; neon “grid” aesthetic only (see intent doc).

### Related documents

| Doc | Link |
|-----|------|
| ADR-0001 (BilISA + Crucible + XL_*) | [`../adr/0001-bilisa-rv-crucible.md`](../adr/0001-bilisa-rv-crucible.md) |
| Roadmap Phase 0–5 | [`../roadmap/2a-bilisa-crucible.md`](../roadmap/2a-bilisa-crucible.md) |
| SoftISA datasheet (default body) | [`../SOFTISA.md`](../SOFTISA.md) |
| XL_GFX sketch (Phase 2) | [`xl-gfx.md`](xl-gfx.md) |
| XL_SYS sketch (Phase 3) | [`xl-sys.md`](xl-sys.md) |

---

*V1 is documentation-only until Phase 4–5 interpreter stub and first sealed BilISA crucible fixture exist.*