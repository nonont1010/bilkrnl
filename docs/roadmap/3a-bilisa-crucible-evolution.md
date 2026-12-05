# 3A — BilISA / Crucible evolution (RV32+RV64, large math, µarch)

**Status:** **M0 Done** (2026-12-01, docs-only) · **M1 Done** (2026-12-01, `bilisa/2`) · **M2 Done (partial)** (2026-12-01, lifecycle + C second body; Spike/QEMU differential deferred) · **M3 Done (partial)** (2026-12-02, `tariff_id = 2` int8 tile + `Sha256Eq` tensor goldens on Rust + C) · **M4 Done (partial)** (2026-12-02, out-of-tree BilISA RTL sim on `tariff_id=1` `v2_*` + XL) · **M5 Done (partial)** (2026-12-02, banked BRAM + dirty-page zeroize + Yosys synth; no board) · **Next:** M5 leftovers (LiteX/board) or SoftISA physical board  

**Research:** [`research/2026-11-30-bilisa-crucible-isa-microarch.md`](../research/2026-11-30-bilisa-crucible-isa-microarch.md)  
**ADR seed:** [`adr/0002-architectural-time-tariff.md`](../adr/0002-architectural-time-tariff.md) (**Accepted** · M0 landing commit _TBD — controller_)  
**Depends on:** SoftISA + BilISA V1 path green (`./scripts/verify.sh --quick`); ADR-0001 Accepted  
**Supersedes (scope):** Non-goals in [`2a-bilisa-crucible.md`](2a-bilisa-crucible.md) that deferred “full RV64GC / matrix tomorrow” — this roadmap stages them honestly.

## Decisions (from research)

| Topic | Decision |
|-------|----------|
| Base ISA | **RV32I remains the only sealed BilISA base.** RV64I only as tagged sibling `bilisa64/` with own digests; **unsealed soft-emu may proceed now** under draft tag `bilisa64/draft` (see *Soft-emu tracks*). |
| Large math | **Keep XL_GFX (custom-0) + XL_SYS (custom-2)** through ≥2027; do **not** adopt unratified P / IME / AME / VME yet. |
| custom-1 (`0x2B`) | **Stay reserved/illegal** — draft AME claims this opcode. |
| custom-3 (`0x7B`) | Home for Crucible control: `bil.weaken`, `bil.out` / `bil.out_buf` (in `bilisa/2`). |
| RVV | Defer gated `bilisa+rvv` (Zve32x, pinned VLEN/agnostic policy) until 2027 review + real workload. |
| Crucible gap | BilISA V1 cannot express SoftISA’s `weaken`+`out` pattern; fix contract **before** widening ISA/hardware. |
| µarch | In-order non-speculative scalar + **retire-time tariff accounting** + post-commit XL engines; **no caches/MMU** in sealed guest; `cycles` ≠ wall clock. |

## Milestone table

| Phase | Scope | Exit gate |
|-------|--------|-----------|
| **M0 — Doc hygiene & freezes** | Resolve `ECALL` doc vs stub; `madd4` fused wording; `gfx.` naming; exact descriptor OOB; real or delete `bilisa+xl_*` tags; reserve custom-1 (AME); note custom-2/3 vs RV128 lore; name strict-decode profile; replace “RVM23” → RVM30 draft; “Future: RV64” paragraph; accept ADR-0002 architectural time | **Done** — goldens unchanged; ADR-0002 Accepted; [`CHECKPOINT.md`](../CHECKPOINT.md) |
| **M1 — `bilisa/2` Crucible contract** | `bil.weaken` + `bil.out`/`out_buf` on custom-3; `ECALL`→fault; additive faults; `BKART2` framing (`isa_id`/`tariff_id`/fault); versioned tariff; new image magic; pinned f32 rules | **Done** — seven SoftISA workloads ratify on BilISA `bilisa/2` with same `ExactBytes` (+ fail twins); budget/`ECALL`(host-escape analog)/illegal-funct/cap/out fixtures pinned; V1 + SoftISA goldens unchanged; commits `173d6a9..97ac219` ([`PARITY.md`](../isa/PARITY.md), [`bilisa-rv32i.md`](../isa/bilisa-rv32i.md) §7.1/§8.1) |
| **M2 — Lifecycle + second body** | BilISA `EnclaveSlot` (dispose lifecycle); state manifest; C `bil_bilisa.c`; Spike/QEMU differential on RV32I subset; retire traces | C↔Rust digest agreement on `bilisa/2`; TC-14-style residue for BilISA | **Done (partial)** — `BilIsaEnclaveSlot` + TC-14 residue ([`bilisa-rv32i.md`](../isa/bilisa-rv32i.md) §8.2 manifest); C `bil_bilisa.c` agrees on all 20 `v2_*` goldens (seven pass workloads + fail twins + exit fixtures) and a 256-case random corpus incl. end-state; **Spike/QEMU differential and retire traces deferred** (no toolchain; stub + acceptance criteria in [`PARITY.md`](../isa/PARITY.md)); commits `2be802c..` on `sdd/bilisa-m2` |
| **M3 — Large math v2 (custom)** | Freeze XLEN-neutral 32-bit arena-offset descriptors; XL_SYS ingest encodings; int8×int8→i32 tile + closed-form pulse tariff; `Sha256Eq` via honest `bil.out_buf` | Tensor goldens on both bodies | **Done (partial)** — descriptors frozen ([`xl-gfx.md`](../isa/xl-gfx.md), [`xl-sys.md`](../isa/xl-sys.md) M3); `tariff_id = 2` XL pulse tariff + int8 tile (`BilVm::new_v2_tariff2`); `bilisa2_xl_tile_{small,large}` ratify with `Sha256Eq` via `bil.out_buf` on the Rust oracle **and** C `bil_bilisa.c` (4 named + 552-case corpus, all digests/end-state agree); `v2_*`/V1/SoftISA goldens unchanged; **post-M3:** XL_GFX→C + Spike expand landed; full Spike/QEMU still open; commits `4c61142..` on `sdd/bilisa-m3` ([`PARITY.md`](../isa/PARITY.md)) |
| **M4 — RTL simulation** (out of tree) | In-order RV32I BilISA + retire accounting + streaming SHA + scalar XL_SYS stub; DPI lockstep vs C | **Done (partial+)** — [#4](https://github.com/nonont1010/bil-softcpu-rtl/pull/4) tariff-1 `v2_*`; [#5](https://github.com/nonont1010/bil-softcpu-rtl/pull/5) `tariff_id=2` XL_SYS + `v2t2_*`; SoftISA suites unchanged; **still open:** DPI per-retire lockstep; BilISA sim-only (not in synth) |
| **M5 — FPGA** (opt-in) | Banked BRAM, base-and-bound, dirty-page zeroize, LiteX host, small weight-stationary XL_SYS array | **Partial:** sibling synth/sim (BRAM + `zero_verified_o` + Yosys); LiteX/array/board deferred; goldens unchanged; **no on-silicon** |
| **M6 — 2027 gate review** (~2027-Q3) | **Sealed-product** go/no-go ADR (freezing goldens/tags; does **not** gate draft soft-emu): `bilisa+rvv`, `bilisa64/`, AME encoding re-check after IME/P/AME/RVM30 milestones | Written ADRs |
| **M7 — ASIC-class** | Dual-issue in-order; post-commit XL_GFX; MICRORESET of non-arch flops; parallel zeroize; OoO only with dispose fence + own path tag | Formal/lockstep ≡ tariff model |

### M1 scope notes (landed vs deferred)

| Item | Status |
|------|--------|
| `bil.weaken` / `bil.out` / `bil.out_buf` (custom-3), `ECALL`→`EnvCall`, `IllegalInsn(u32)`, `BKART2` (`isa_id`/`tariff_id`/`fault_kind`) | Landed under `PATH_TAG_V2 = "bilisa/2"` (`BilVm::new_v2`) |
| Versioned tariff | `tariff_id = 1` (flat) pinned in `BKART2`; non-flat XL tariff = new id + goldens (not in M1) |
| New image magic with zero-checked reserved bytes | **`BI32`** sealed loader (`bilisa/image.rs`); raw RV32I fixtures unchanged |
| Pinned f32 | Restated in ISA doc; NaN canonicalisation is normative but **not yet enforced** by the Rust oracle (deferred, M2/M3) |
| `XlDescriptor` / `XlState` / `MisalignedFetch` faults | Deferred (`PcOob`/`MemOob` keep their names) |

### M3 scope notes (landed vs deferred)

| Item | Status |
|------|--------|
| XLEN-neutral u32 arena-offset 16-byte descriptors `{base,len_elems,stride_bytes,width_bytes}` (GFX + SYS) | Frozen in docs |
| `tariff_id = 2` (`BilTariff::XlPulse`), tile surcharges, `BudgetAccount::charge_cycles` | Landed (Rust); ADR-0002 charge order unchanged (surcharge after state preconditions, before side effects) |
| XL_SYS int8×int8→i32 tile v2 (`cfg_tile`/`load_row_a`/`load_col_b`/`pulse_mac`/`store_slice_c`; `drain_acc` illegal) | Landed in Rust + C; tile state in zeroize row 7 |
| Tensor jobs, `Sha256Eq` | `bilisa2_xl_tile_small` (2×3×4), `bilisa2_xl_tile_large` (8×8×16); PolicyStore, `job_list` (19), kernel CLI |
| XL_GFX in C | Landed post-M3 (`exec_xl_gfx`, `v2g_*` lockstep) |
| Spike differential / retire traces | Opt-in prologue expanded; full workload / QEMU / retire traces still open |

### M4 scope notes (landed vs deferred)

| Item | Status |
|------|--------|
| BilISA RTL core + retire accounting + streaming SHA (shared SoftISA SHA) | Landed out-of-tree (`bil_bilisa_{core,acct,top}.sv`); SoftISA RTL untouched |
| `make -C sim bilisa-parity` vs bilkrnl `v2_*` goldens + corpus | Green (end-state digests / exit / fault / cycles / zeroize); vectors pinned to bilkrnl tip at generation |
| SoftISA `parity` / `synth` | Still green |
| XL_SYS / `tariff_id=2` | Landed in sibling [#5](https://github.com/nonont1010/bil-softcpu-rtl/pull/5) (`v2t2_*`); XL_GFX still illegal in RTL |
| DPI / per-retire lockstep vs `bil_bilisa.c` | Deferred (end-state digests only) |
| Synth / board for BilISA | **Partial (M5):** banked BRAM + `make -C synth bilisa` (Yosys); HX8K P&R does not fit; LiteX/board open |

### M2 scope notes (landed vs deferred)

| Item | Status |
|------|--------|
| `BilIsaEnclaveSlot` load→run→dispose, typed `Disposed`, `BilResidue` probe; kernel BilISA blasts use it | Landed (SoftISA `EnclaveSlot` unchanged) |
| State manifest (7 rows) | Landed (`bilisa-rv32i.md` §8.2) |
| C `bil_bilisa.c` (RV32I + custom-3 + EnvCall + BKART2) lockstep | Landed; `make -C softcpu/qemu test-bilisa` in `verify.sh --quick` |
| XL_GFX / XL_SYS in C | M3: XL_SYS int8 tile **ported** (tariff 2); post-M3: XL_GFX **ported** (`v2g_*`); tariff-1 scalar XL_SYS stub still `IllegalInsn` in C |
| NaN canonicalisation in the Rust oracle | Still deferred (separate track) |
| Spike/QEMU differential | Opt-in Spike RAM@0 + QEMU `-machine none` prologue + sealed custom-3 NOP-shim (7/7 SoftISA-port pass, regs/PC) landed; native custom-3 execute / `out` compare optional |
| Retire traces | **Deferred** — doc hook only |

## Soft-emu tracks (unsealed, may proceed now)

M6 (~2027) is the **sealed product ADR** — it decides what gets frozen, not what may be emulated. Soft-emulation of future ISA work proceeds immediately under **draft path tags**; draft digests/goldens are explicitly **DRAFT** and may change without notice.

- **RV64 — `bilisa64/draft`** (landed, bounded spike): `bilkrnl-core/src/bilisa/bilisa64.rs` — `BilVm64` RV64I (64-bit `x[]`/PC, `*W`, `LWU`/`LD`/`SD`, 6-bit shamt), `BKART64D` framing with explicit `isa_id = 3`, `isa_version = 0` (draft), `xlen = 64`; cannot alias `bilisa` / `bilisa/2`. Unit tests `cargo test -p bilkrnl-core --lib bilisa64` (in `verify.sh --quick`): same bytes diverge from RV32 (`slli` shamt 32 legal only on RV64; `srli` of all-ones) + one DRAFT smoke golden. **custom-3 Crucible control** (`bil.weaken` / `bil.out` / `bil.out_buf`) is live on the draft with the sealed `bilisa/2` encodings, strict decode and charge order; draft-only XLEN rules: `bil.out` takes the low 8 bits of the 64-bit register, `bil.out_buf` `len > u32::MAX` ⇒ `OutOverflow` (nothing charged), 64-bit `ptr` is bounds-checked untruncated (`MemOob`), `len = 0` stays a no-op. **Cross-XLEN differential:** all 14 sealed chamber workloads (`policy`/`rev4`/`rot4`/`sum4`/`cmp4`/`lenN`/`pack2`, pass + fail) run unchanged on RV64 with identical exit / cycles / out / high-water / caps-at-exit to `bilisa/2`, and BKART64D never aliases BKART2 (`bilisa64_chamber_workloads_match_rv32`). custom-1 stays illegal (unallocated). **RV64A + RV64C (landed 2026-12-04):** `LR`/`SC`/`AMO*` (`.W`/`.D`, `aq`/`rl` ignored, misaligned ⇒ `MemOob`, `SC` succeeds iff it hits the exact `LR` address) and every RV64C parcel except the F/D forms (IALIGN = 16, reserved parcel ⇒ `IllegalInsn(parcel)`); Rust `expand_c` + an independent C expander whose 49152-parcel table digest must match (`tests/bilisa64/fixtures/cexpand.txt`). **XL on RV64 (landed 2026-12-04):** XL_GFX (`custom-0`, every tariff) and the XL_SYS int8 tile v2 (`custom-2`, `BilVm64::new_tariff2`, `tariff_id = 2` in BKART64D) through one Rust engine shared with `bilisa/2` (`xl_host::XlHost`) plus an independent C port. Draft XLEN rules: untruncated 64-bit operands (`≥ 2^32` ⇒ `MemOob`), sign-extended 32-bit results. All 910 sealed `bilisa/2` XL fixtures agree per instruction on RV64 ([`PARITY.md`](../isa/PARITY.md#xl-on-rv64-bilisa64draft)). The `0xD002` systolic draft profile runs on RV64 too (`BilVm64::new_xl_draft`, C `BILISA64_TARIFF_XL_DRAFT`): its 400-case corpus agrees per instruction with RV32 and replays on the RV64 C body. **RV64M (landed 2026-12-04):** `MUL`/`MULH`/`MULHSU`/`MULHU`/`DIV`/`DIVU`/`REM`/`REMU` and `MULW`/`DIVW`/`DIVUW`/`REMW`/`REMUW` with standard RISC-V results (no trap on `/0` or `MIN/-1`) at the flat 1-cycle draft tariff (a non-flat M tariff would be a new `tariff_id`); `OP-32` `funct7 = 1`, `funct3` ∈ {1,2,3} stays `IllegalInsn`. Rust `mext64`/`mext32` + C twin; spec-vector unit test `bilisa64_m_extension_results`.
- **RV64 C body (DRAFT):** `softcpu/qemu/bil_bilisa64.{c,h}` is the C sibling of `bil_bilisa.c` for `bilisa64/draft` (same RV64IM scope, `BKART64D` digest, flat tariff). Lockstep vs the Rust `BilVm64` oracle: `tests/bilisa/test_bilisa64_c_fixtures.rs` generates `tests/bilisa64/fixtures/{manifest,corpus}.txt` (112 named cases — RV64I edges, 6 RV64M cases, 29 RV64A and 18 RV64C cases, 21 custom-3 edge cases incl. 64-bit-only `out_buf` operand shapes, and the 14 chamber workloads on RV64 — + 320-case deterministic RV64IM + custom-3 corpus and 160 RV64A/C cases: per-case exit / fault / cycles / mem high-water / caps-at-exit / BKART64D digest (binds `out`) / full end-state digest) and `make -C softcpu/qemu test-bilisa64` replays them (both in `verify.sh --quick`). `BILISA_BLESS=1 cargo test -p bilkrnl-tests --test test_bilisa64_c_fixtures` regenerates. Draft digests are unsealed and may change.
- **RV64 reference differential (DRAFT):** [`scripts/bilisa64-ref-diff.sh`](../../scripts/bilisa64-ref-diff.sh) (not in `verify.sh`) checks the C body **and** the Rust golden `state_digest`s against Spike and `qemu-system-riscv64`, using every `tests/bilisa64/fixtures/` row. It compares regs, `mepc`, trap cause, full arena and the re-digested end state. Results (2026-12-04, with RV64IMAC and XL): Spike 1457 pass, QEMU 1333 pass, 0 fail. XL ops (GFX, tile v2, `0xD002`) run through an XL interceptor on the reference (its FPU, its memory); 1051 of the 1330 `xl.txt` cases pass on both. 3 cases are XFAIL for the one remaining documented deviation (`DEV-FENCE`; `DEV-JALIGN` retired by IALIGN = 16). It catches a shared Rust+C bug that lockstep misses. Details: [`PARITY.md`](../isa/PARITY.md#bilisa64draft-reference-differential-spike--qemu-rv64).
- **XL (systolic / new encodings):** new systolic *encodings* may be soft-emulated under draft tags. Sealed `tariff_id = 2` encodings (custom-2 int8 tile v2) stay **frozen**. The PE array itself is µarch, not architecture.
- **XL_SYS draft (landed):** `BilTariff::XlDraft` / BKART2 `tariff_id = 0xD002` (`0xD…` = unsealed range) is a strict superset of sealed `tariff_id = 2` adding `sys.sync_tile`, `sys.zero_tile`, `sys.halt_tile`, `sys.atomic_add_c` (K-tiling past `K_MAX`) and a new `sys.pulse_run` (all `custom-2`; **no custom-1**). Rust `xl_sys/draft.rs` + C twin `bil_bilisa.c` (`BILISA_TARIFF_XL_DRAFT`) in lockstep via `tests/bilisa/fixtures/corpus_xl_draft.txt`. Spec/status: [`xl-sys.md` DRAFT](../isa/xl-sys.md#draft--systolic-extension-profile-bilisa2-tariff_id--0xd002). Sealed tariff 1/2, `v2_*` and SoftISA goldens unchanged; draft ids/costs may change without notice.
- SoftISA remains the product default (ADR-0003); sealed `v2_*`, V1 and SoftISA goldens are untouched.

## Non-goals (this arc)

- Claiming RISC-V certification, RVA23 conformance, or RVI logo use.
- SoftISA digest churn; Cap discriminant renumbering.
- In-tree FPGA/bitstream required by stock `verify.sh`.
- Replacing SoftISA as default before M2 exit gate (**met**, partial); the flip itself is still a separate decision — M2 did **not** change the default.

## Immediate next (pick one)

0. ~~**M4** — out-of-tree BilISA RTL sim.~~ **Done (partial)** — see M4 row / [bil-softcpu-rtl#4](https://github.com/nonont1010/bil-softcpu-rtl/pull/4).  
1. ~~**M3** — large math v2.~~ **Done (partial)** — see M3 row.  
2. ~~**M2** — BilISA `EnclaveSlot` lifecycle + state manifest + C second body.~~ **Done (partial)** — Spike/QEMU differential deferred (see M2 scope notes).  
3. ~~SoftCPU live `SOFTCPU=1` for existing SoftISA jobs (orthogonal Track D).~~ **Done** (2026-12-01) — all seven SoftISA chamber workloads green under opt-in `softcpu-qemu`; see [`CHECKPOINT.md`](../CHECKPOINT.md).
4. SoftISA **physical** board bring-up (Track D) — bus bridge sim/synth via [bil-softcpu-rtl#6](https://github.com/nonont1010/bil-softcpu-rtl/pull/6); see [`1d-fpga.md`](1d-fpga.md).
5. Leftovers: native Spike/QEMU custom-3 extension (optional); DPI retire lockstep. ~~RTL XL/`tariff_id=2`~~ / ~~XL_GFX→C~~ / ~~prologue + sealed NOP-shim Spike·QEMU~~ landed.

**Default:** **M5** (opt-in FPGA) when ready, or SoftISA physical board; SoftISA stays product default (ADR-0003).

## See also

- Research narrative: [`../research/2026-11-30-bilisa-crucible-isa-microarch.md`](../research/2026-11-30-bilisa-crucible-isa-microarch.md)  
- Prior arc: [`2a-bilisa-crucible.md`](2a-bilisa-crucible.md)  
- SoftCPU/FPGA: [`1c-softcpu.md`](1c-softcpu.md), [`1d-fpga.md`](1d-fpga.md)  
- Chamber UX arc: [`next-arc.md`](next-arc.md)
