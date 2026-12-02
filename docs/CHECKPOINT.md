---
status: 3A M2 Done (partial) — BilISA `EnclaveSlot` + TC-14 + C second body lockstep; Spike/QEMU differential deferred
next: 3A M3 (large math v2) — or land deferred M2 Spike differential
depends: []
---

# Checkpoint — bilkrnl — 2026-12-01

**Status:** 3A **M0 + M1 complete**, **M2 Done (partial — Spike/QEMU differential deferred)** (M1: `bilisa/2`, commits `173d6a9..97ac219` on `sdd/bilisa-m1`; M2: `2be802c..` on `sdd/bilisa-m2`; V1/SoftISA goldens unchanged) · **Next:** [`roadmap/3a-bilisa-crucible-evolution.md`](roadmap/3a-bilisa-crucible-evolution.md) **M3** (or the deferred M2 Spike differential) · **Branch:** `main`

## Goal (this arc)

Accept ADR-0001; ship Crucible glossary + BilISA docs; host `BilVm` stub; first path-tagged crucible golden; freeze custom opcodes; register `bilisa_addi42` in PolicyStore/`job_list`.

## Done (evidence)

| Landed | Proof |
|--------|-------|
| SoftISA baseline | `./scripts/verify.sh --quick` → OK |
| Phases 0–4 | commit `2da2339` |
| Phase 5 golden | commit `7094141` — artifact `434ecc78…` |
| Custom opcode table | `docs/isa/bilisa-rv32i.md` §7 — custom-0 GFX, custom-1 **reserved (AME)**, custom-2 SYS, custom-3 UNALLOC |
| Dual-path registry | `PolicyStore` + `job_list` (ten handles incl. `cmp4`, `bilisa_addi42`, `bilisa_pack8`, `bilisa_dotpack`); bilvis uses BKPOL1 digest |
| `cmp4` sealed job | `job_list` id 4; bil1asm/core fixture + e2e golden |
| XL funct encode | [`xl-gfx.md`](isa/xl-gfx.md) / [`xl-sys.md`](isa/xl-sys.md) frozen sketches + §7 primary-opcode table |
| BilVm monitor blast | opt-in UEFI monitor `blast bilisa_addi42` → `BilVm` → RATIFIED + BKPOL1 policy digest |
| BilISA `pack8` golden | `bilisa_pack8` (`gfx.pack_rgba8`, `x5 = 0x40ff8000`); artifact `0171b044…`; `tests/bilisa/golden/pack8_*`; `test_pack8_golden`; monitor `blast bilisa_pack8` |
| BilISA `dotpack` golden | `bilisa_dotpack` (`gfx.dot4` → 4× `sw` → `gfx.pack_rgba8`; `x6 = 0.5f32`, `x5 = 0x80808080`; 15 cycles); artifact `a024e9b6…`; `tests/bilisa/golden/dotpack_*`; `test_dotpack_golden`; monitor `blast bilisa_dotpack`; `Sha256Eq` deferred |
| **3A M0 doc freezes** | ADR-0002 **Accepted** (2026-12-01); PARITY confirms V1 `ECALL`/`EBREAK` → **Halt**; strict-decode + architectural-time pointers; custom-1 AME reserve; XL doc freezes — **no** `tests/bilisa/golden` / SoftISA churn; merge tip `2994335` (pre-PR) |
| **SoftCPU live (Track D / 1C opt-in)** | Forked QEMU e2e ratifies all **seven** SoftISA chamber jobs (`policy`, `rev4`, `rot4`, `sum4`, `cmp4`, `lenN`, `pack2`); evidence: `PASS: softcpu QEMU e2e (policy + rev4 + rot4 + sum4 + cmp4 + lenN + pack2)` from `SOFTCPU=1 ./scripts/verify.sh --only softcpu-qemu` (controller pre-check; still opt-in — stock `verify.sh` unchanged) |
| **GSD onboarded** | `.planning/` refreshed 2026-12-01 (docs-only; `codebase/`, PROJECT/REQUIREMENTS/ROADMAP/STATE, `onboarding/SUMMARY.md`) |
| **3A M1 `bilisa/2` contract** | `PATH_TAG_V2 = "bilisa/2"` (`BilVm::new_v2`): custom-3 `bil.weaken`/`bil.out`/`bil.out_buf`; `ECALL`→`FaultKind::EnvCall` (`EBREAK` halts); `IllegalInsn(word)`; **`BKART2`** framing (`isa_id=2`, `isa_version=2`, `tariff_id=1`, `fault_kind`) in `bilisa/digest.rs`; seven SoftISA workloads ported (`bilisa2_policy/rev4/rot4/sum4/cmp4/lenN/pack2`, same `ExactBytes` + fail twins) + exit-path fixtures; goldens `tests/bilisa/golden/v2_*`; `test_bilisa2_workloads` in `verify.sh --quick`; PolicyStore/`job_list` (17 handles) + monitor `blast bilisa2_*`; V1 `bilisa` + SoftISA goldens unchanged |
| **3A M2 lifecycle + second body** | `bilisa::slot::BilIsaEnclaveSlot` (`Loaded`→`Ran`→`Disposed`, `bil_blast`, `BilResidue` zero probe; real `BilVm::zeroize`, not a memory clone); kernel `cli.rs` BilISA blasts + `run_v2_with` go through it (dispose before ratify); TC-14 `test_bilisa_dispose` (control proves all 7 manifest rows dirty); normative zeroize manifest in `bilisa-rv32i.md` §8.2; C `softcpu/qemu/bil_bilisa.{h,c}` (RV32I + custom-3 + EnvCall + BKART2; XL ops not ported) reproduces BKART2/code/out digests + cycles + exit/fault + architectural end-state on **all 20 `v2_*` golden cases (the seven pass workloads, 7 fail twins, 6 exit fixtures)** and a 256-case random corpus (`make -C softcpu/qemu test-bilisa`, `test_bilisa_c_fixtures`, in `verify.sh --quick`); C harness mutation-checked (23/23 mutants killed); SoftISA `EnclaveSlot`, `bil_isa.c`, V1/SoftISA/`v2_*` goldens unchanged; SoftISA still the default |

## Durable decisions

- SoftISA remains default sealed-job path in product demos / UEFI blast.
- BilISA digests path-tagged under `tests/bilisa/` + `PATH_TAG=bilisa`.
- **[`ADR-0002`](adr/0002-architectural-time-tariff.md) Accepted:** `cycles` are **architectural tariff** time (V1 flat `1` per retired insn); charge order charge → cap → fetch → decode → execute; physical speed must not change digests.
- custom-0=`0x0B` → XL_GFX; **custom-1=`0x2B` → reserved empty** (draft AME collision; illegal in V1); custom-2=`0x5B` → XL_SYS; custom-3=`0x7B` → **Crucible control under `bilisa/2` only** (V1: illegal).
- V1 **strict-decode:** undefined encodings (incl. `pause`, noncanonical SYSTEM) → `IllegalOpcode` — intentional stricter-than-loose policy.
- **`bilisa/2` (M1):** new path tag; V1 `ECALL`→Halt stub and legacy digest framing stay frozen under `bilisa`. `BKART2` digests only for `bilisa2_*`; tariff stays flat (`tariff_id=1`) — a non-flat XL tariff needs a new `tariff_id`.
- **BilISA lifecycle (M2):** separate `BilIsaEnclaveSlot` (SoftISA `EnclaveSlot` untouched); caller ratifies only after dispose. A second body must clear exactly the §8.2 zeroize manifest. The C body is the ground-truth cross-check for `bilisa/2` digests; the Rust oracle remains the source of fixtures.
- `bilisa_addi42` policy digest is BKPOL1 (not ad-hoc `sha256(b"bilisa/addi42")`).

## Failed / blocked

- None. The opt-in kernel monitor runs `blast bilisa_addi42` through `BilVm`; the default boot demo remains SoftISA-only.

## Next steps

<<<<<<< HEAD
1. **3A M3** — large math v2 (XL descriptors/XL_SYS ingest, tensor goldens on **both** bodies; needs XL ops ported to `bil_bilisa.c`): [`roadmap/3a-bilisa-crucible-evolution.md`](roadmap/3a-bilisa-crucible-evolution.md). Open from M1/M2: NaN canonicalisation in the Rust XL oracle, BilISA image magic, non-flat XL tariff (new `tariff_id`).
   - **Deferred from M2:** Spike/QEMU differential on the RV32I subset (no `spike`/`riscv*-gcc` in the M2 environment; stub [`scripts/bilisa-spike-diff.sh`](../scripts/bilisa-spike-diff.sh) + acceptance criteria in [`isa/PARITY.md`](isa/PARITY.md)), retire-trace hook (doc only, `bilisa-rv32i.md` §8.2), multi-page-budget C coverage.
2. Out-of-tree SoftISA RTL / FPGA (Track D) — orthogonal; PARITY sim vectors in sibling still open — see [`roadmap/1d-fpga.md`](roadmap/1d-fpga.md).
=======
1. **3A M2** — BilISA `EnclaveSlot` (dispose lifecycle), state manifest, C `bil_bilisa.c`, Spike/QEMU differential on `bilisa/2`: [`roadmap/3a-bilisa-crucible-evolution.md`](roadmap/3a-bilisa-crucible-evolution.md). Also open from M1: NaN canonicalisation in the Rust XL oracle, BilISA image magic, non-flat XL tariff (new `tariff_id`).
2. Out-of-tree SoftISA RTL / FPGA (Track D) — Phase A PARITY sim **green** in [bil-softcpu-rtl#1](https://github.com/nonont1010/bil-softcpu-rtl/pull/1); next synth/board — see [`roadmap/1d-fpga.md`](roadmap/1d-fpga.md).
>>>>>>> origin/main

## Resume

```bash
cd /home/bill/src/os/bilkrnl && ./scripts/verify.sh --quick
cargo test -p bilkrnl-tests --test test_addi42_golden --test test_bilisa2_workloads --test test_bilisa_dispose --test test_bilisa_c_fixtures
make -C softcpu/qemu test-bilisa
cargo test -p bilkrnl-core --lib job::
# docs: docs/roadmap/3a-bilisa-crucible-evolution.md · docs/isa/PARITY.md · docs/adr/0002-architectural-time-tariff.md
```