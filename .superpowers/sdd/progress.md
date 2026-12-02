# SDD progress — 3A M1 `bilisa/2` Crucible contract

Plan: `docs/superpowers/plans/2026-12-01-bilisa-m1-crucible-contract.md` · Branch: `sdd/bilisa-m1` · Base: `fd6735c`

| Task | Status | Commit | Notes |
|------|--------|--------|-------|
| 1 Spec custom-3 + ECALL + BKART2 | done | `173d6a9` | `bilisa-rv32i.md` §7.1/§8.1, PARITY `bilisa/2` section. Weaken: funct7 in imm[11:5], Cap byte in imm[4:0] (rs2 slot) → `0x0210007B` = weaken Compute |
| 2 Faults + ECALL + custom-3 ops | done | `8d283b8` | `FaultKind::{EnvCall, IllegalInsn(u32)}`; `BilVm::new_v2`; `bilisa/xl_ctrl.rs`; softcpu `pack_fault` arm for exhaustiveness. `verify --quick` OK |
| 3 BKART2 digest path | done | `04373da` | `bilisa/digest.rs` (`bilisa_artifact_bytes/digest`, `bilisa_ratify`); SoftISA `artifact_digest` untouched. `verify --quick` OK |
| 4 Workload ports + goldens + registry | done | `97ac219` | `bilisa/workloads.rs` (Asm + 7 ports), `bilisa2_*` in PolicyStore/`job_list` (17), kernel `cli.rs`, `tests/bilisa/test_bilisa2_workloads.rs`, `golden/v2_*`, `verify.sh` unit list. `verify --quick` OK |
| 5 Hub closeout | done | see `git log` (`docs: mark 3A M1 bilisa/2 contract status`) | CHECKPOINT (M1 bullets only), 3A roadmap, milestones index, BILISA-GRAPHICS one-liner |

## Decisions / deviations

- V1 vs `bilisa/2` selected by `BilPath` (`BilVm::new` = V1, frozen incl. `ECALL`→Halt and custom-3 illegal; `BilVm::new_v2`). Plan said "prefer runtime/path constant".
- `IllegalInsn(word)` implemented (V2 re-tags `IllegalOpcode` using the unchanged `pc`).
- NaN canonicalisation documented as normative, not enforced by the Rust oracle (deferred).
- Image magic: design note + `BIL1`-word-is-illegal test only.
- Goldens produced with `BILISA_BLESS=1` and cross-checked: BKART2 digest of `bilisa2_rev4` recomputed independently in Python.
- `verify.sh` docs refresh regenerates tracked assets; those were reverted, not committed.
