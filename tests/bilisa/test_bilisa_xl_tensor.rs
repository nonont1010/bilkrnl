//! 3A M3: int8×int8→i32 tensor jobs under `bilisa/2` `tariff_id = 2`.
//!
//! The guest `store_slice_c`s the accumulator tile and emits it with `bil.out_buf`; ratify is
//! `OutPred::Sha256Eq` over those honest bytes. Every expectation is derived from an
//! independent host matmul written in this file (never from a VM run). `tariff_id = 1`, V1 and
//! SoftISA goldens are untouched: new goldens live under `tests/bilisa/golden/v2t2_*`.
//!
//! Regenerate goldens after an intentional contract change:
//! `BILISA_BLESS=1 cargo test -p bilkrnl-tests --test test_bilisa_xl_tensor`.

use std::env;
use std::fs;
use std::path::PathBuf;

use bilkrnl_core::bilisa::digest::{
    bilisa_artifact_bytes_tariff, bilisa_artifact_digest, bilisa_artifact_digest_tariff,
    bilisa_ratify, bilisa_ratify_tariff,
};
use bilkrnl_core::bilisa::tensor::{
    fixture_s8_tile, glue_cycles, reference_c_bytes, xl_tile_workload, Twin, XlTileWorkload,
    XL_TILE_WORKLOADS,
};
use bilkrnl_core::bilisa::workloads::{run_v2_tariff2_with, run_v2_with};
use bilkrnl_core::bilisa::xl_sys::epoch_cycles;
use bilkrnl_core::bilisa::BilTariff;
use bilkrnl_core::budget::ResourceBudget;
use bilkrnl_core::cap::Cap;
use bilkrnl_core::chamber::{ChamberDecision, ChamberReject, OutPred};
use bilkrnl_core::digest::{hex32, sha256};
use bilkrnl_core::isa::{EnclaveResult, ExitReason, FaultKind};
use bilkrnl_core::{job_by_name, PolicyStore};

fn golden_dir() -> PathBuf {
    PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"))
        .join("bilisa")
        .join("golden")
}

fn bless() -> bool {
    env::var("BILISA_BLESS").is_ok()
}

fn golden(name: &str, got: &str) {
    let path = golden_dir().join(name);
    if bless() {
        fs::write(&path, format!("{got}\n"))
            .unwrap_or_else(|e| panic!("write {}: {e}", path.display()));
        return;
    }
    let want = fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
        .trim()
        .to_string();
    assert_eq!(got, want, "golden {name}");
}

fn golden_result(prefix: &str, res: &EnclaveResult) {
    golden(
        &format!("{prefix}.code_digest"),
        hex32(&res.code_digest).as_str(),
    );
    golden(
        &format!("{prefix}.out_digest"),
        hex32(&res.out_digest).as_str(),
    );
    golden(
        &format!("{prefix}.artifact_digest"),
        hex32(&bilisa_artifact_digest_tariff(res, BilTariff::XlPulse)).as_str(),
    );
}

fn run(w: &XlTileWorkload, twin: Twin) -> (Vec<u8>, EnclaveResult) {
    let (entry, code) = w.image(twin);
    let res = run_v2_tariff2_with(entry, &code, w.budget(), Cap::IoOutBounded).expect(w.job);
    (code, res)
}

/// Independent host matmul (i64 accumulate, i32 result), LE bytes.
fn host_matmul(m: usize, n: usize, k: usize, a: &[i8], b: &[i8]) -> Vec<u8> {
    let mut out = Vec::new();
    for i in 0..m {
        for j in 0..n {
            let mut s = 0i64;
            for l in 0..k {
                s += i64::from(a[i * k + l]) * i64::from(b[l * n + j]);
            }
            out.extend_from_slice(&(s as i32).to_le_bytes());
        }
    }
    out
}

/// Pinned `cycles` (pass, fail) — tile ops `T(M,N,K)` + guest glue `12 + 2(M+N+K)`.
const CYCLES: [(&str, u64); 2] = [("tile_small", 52), ("tile_large", 254)];

#[test]
fn small_tile_matches_hand_computed_element_and_independent_matmul() {
    let w = xl_tile_workload("bilisa2_xl_tile_small").unwrap();
    let (a, b) = w.operands(Twin::Pass);
    let want = host_matmul(2, 3, 4, &a, &b);
    assert_eq!(w.expected_out(Twin::Pass), want);
    assert_eq!(reference_c_bytes(2, 3, 4, &a, &b), want);
    // C[0][0] = -128·127 + 127·(-1) + 5·7 + (-3)·3, worked by hand.
    assert_eq!(&want[..4], &(-16357i32).to_le_bytes());
    let (_, res) = run(w, Twin::Pass);
    assert_eq!(res.exit, ExitReason::Halt);
    assert_eq!(res.out, want);
}

#[test]
fn tensor_jobs_ratify_with_sha256eq_pinned_cycles_and_tariff2_bkart2() {
    for (w, (name, cycles)) in XL_TILE_WORKLOADS.iter().zip(CYCLES) {
        assert_eq!(w.name, name);
        let (m, n, k) = (w.m as usize, w.n as usize, w.k as usize);
        let (a, b) = w.operands(Twin::Pass);
        let want = host_matmul(m, n, k, &a, &b);
        let (_, res) = run(w, Twin::Pass);

        assert_eq!(res.exit, ExitReason::Halt, "{}", w.job);
        assert_eq!(res.caps_at_exit, Cap::Compute, "{}", w.job);
        // Honest bil.out_buf bytes: exactly the 4·M·N LE i32 tile.
        assert_eq!(res.out, want, "{}", w.job);
        assert_eq!(res.out.len(), 4 * m * n);
        assert_eq!(res.out_digest, sha256(&want));
        if !bless() {
            assert_eq!(res.cycles, cycles, "{} cycles", w.job);
        } else {
            println!("CYCLES {name}={}", res.cycles);
        }
        assert_eq!(res.cycles, w.expected_cycles(), "closed form T + glue");
        assert_eq!(
            res.cycles,
            epoch_cycles(w.m, w.n, w.k) + glue_cycles(w.m, w.n, w.k)
        );
        assert!(res.cycles <= w.max_cycles);

        let spec = w.spec_pass();
        match &spec.out_predicate {
            OutPred::Sha256Eq(d) => assert_eq!(*d, sha256(&want), "{}", w.job),
            other => panic!("{}: expected Sha256Eq, got {other:?}", w.job),
        }
        match bilisa_ratify_tariff(&res, &spec, BilTariff::XlPulse) {
            ChamberDecision::Ratified { artifact_digest } => {
                assert_eq!(
                    artifact_digest,
                    bilisa_artifact_digest_tariff(&res, BilTariff::XlPulse)
                );
                // tariff_id = 2 is bound into BKART2 …
                let bytes = bilisa_artifact_bytes_tariff(&res, BilTariff::XlPulse);
                assert_eq!(&bytes[13..15], &2u16.to_le_bytes(), "tariff_id field");
                // … so the same result cannot alias a tariff_id = 1 artifact.
                assert_ne!(artifact_digest, bilisa_artifact_digest(&res));
                assert_ne!(
                    bilisa_ratify(&res, &spec),
                    ChamberDecision::Ratified { artifact_digest }
                );
            }
            other => panic!("{}: expected Ratified, got {other:?}", w.job),
        }
        golden_result(&format!("v2t2_{}_pass", w.name), &res);
    }
}

#[test]
fn fail_twin_is_rejected_by_the_pass_spec_and_differs_only_in_sealed_data() {
    for w in XL_TILE_WORKLOADS.iter() {
        let (_, pass_code) = w.image(Twin::Pass);
        let (_, fail_code) = w.image(Twin::Fail);
        assert_eq!(pass_code.len(), fail_code.len());
        assert_eq!(
            pass_code[..0x100],
            fail_code[..0x100],
            "{} code region",
            w.job
        );
        let diff: Vec<usize> = (0..pass_code.len())
            .filter(|&i| pass_code[i] != fail_code[i])
            .collect();
        assert_eq!(
            diff.len(),
            1,
            "{}: exactly one sealed operand byte differs",
            w.job
        );
        assert!(diff[0] >= 0x100);

        let (_, pass) = run(w, Twin::Pass);
        let (_, fail) = run(w, Twin::Fail);
        assert_eq!(fail.exit, ExitReason::Halt);
        assert_eq!(fail.cycles, pass.cycles, "data-independent tariff");
        assert_ne!(fail.out, pass.out);
        assert_ne!(pass.code_digest, fail.code_digest);
        assert_eq!(
            bilisa_ratify_tariff(&fail, &w.spec_pass(), BilTariff::XlPulse),
            ChamberDecision::Reject {
                reason: ChamberReject::OutPredicateFailed
            },
            "{} fail twin vs pass spec",
            w.job
        );
        assert!(matches!(
            bilisa_ratify_tariff(&fail, &w.spec(Twin::Fail), BilTariff::XlPulse),
            ChamberDecision::Ratified { .. }
        ));
        golden_result(&format!("v2t2_{}_fail", w.name), &fail);
    }
}

#[test]
fn one_flipped_output_bit_is_rejected_by_sha256eq() {
    let w = xl_tile_workload("bilisa2_xl_tile_small").unwrap();
    let (_, mut res) = run(w, Twin::Pass);
    let spec = w.spec_pass();
    assert!(matches!(
        bilisa_ratify_tariff(&res, &spec, BilTariff::XlPulse),
        ChamberDecision::Ratified { .. }
    ));
    res.out[9] ^= 0x01;
    assert_eq!(
        bilisa_ratify_tariff(&res, &spec, BilTariff::XlPulse),
        ChamberDecision::Reject {
            reason: ChamberReject::OutPredicateFailed
        }
    );
}

#[test]
fn same_image_under_tariff1_faults_instead_of_aliasing() {
    for w in XL_TILE_WORKLOADS.iter() {
        let (entry, code) = w.image(Twin::Pass);
        let res = run_v2_with(entry, &code, w.budget(), Cap::IoOutBounded).unwrap();
        // Under tariff 1 the tile funct7s are not scalar-stub ops: the image faults, never
        // producing a tensor.
        assert!(
            matches!(res.exit, ExitReason::Fault(FaultKind::IllegalInsn(_))),
            "{}",
            w.job
        );
        assert!(res.out.is_empty());
        assert_eq!(
            bilisa_ratify(&res, &w.spec_pass()),
            ChamberDecision::Reject {
                reason: ChamberReject::ExitNotAllowed
            }
        );
    }
}

#[test]
fn surcharge_budget_and_out_budget_edges() {
    let w = xl_tile_workload("bilisa2_xl_tile_small").unwrap();
    let (entry, code) = w.image(Twin::Pass);
    let exact = w.expected_cycles();
    let run_with = |max_cycles: u64, max_out: u32| {
        run_v2_tariff2_with(
            entry,
            &code,
            ResourceBudget::new(max_cycles, max_out, 1),
            Cap::IoOutBounded,
        )
        .unwrap()
    };
    assert_eq!(run_with(exact, 24).exit, ExitReason::Halt);
    // One cycle short: the final instruction (EBREAK) trips the base charge.
    let short = run_with(exact - 1, 24);
    assert_eq!(short.exit, ExitReason::BudgetExceeded);
    // Mid-tile budget exhaustion through a *surcharge* (not the base charge): the budget ends
    // inside the pulse loop, where a flat-1 tariff would still have headroom.
    let mid = run_with(30, 24);
    assert_eq!(mid.exit, ExitReason::BudgetExceeded);
    assert!(mid.out.is_empty());
    // out budget one byte short of the tile: OutOverflow, nothing emitted.
    let over = run_with(64, 23);
    assert_eq!(over.exit, ExitReason::Fault(FaultKind::OutOverflow));
    assert!(over.out.is_empty());
    // Without IoOutBounded the guest cannot emit the tensor.
    let nocap = run_v2_tariff2_with(entry, &code, w.budget(), Cap::Compute).unwrap();
    assert_eq!(nocap.exit, ExitReason::Fault(FaultKind::MissingCap));
    assert!(nocap.out.is_empty());
}

#[test]
fn registry_policy_store_and_job_list_carry_the_tensor_jobs() {
    for (i, w) in XL_TILE_WORKLOADS.iter().enumerate() {
        let e = PolicyStore::lookup(w.job).unwrap_or_else(|| panic!("policy {}", w.job));
        assert_eq!(e.name, w.job);
        assert_eq!(e.spec.max_cycles, w.max_cycles);
        assert_eq!(e.spec.max_out_bytes, w.max_out_bytes());
        assert!(
            matches!(e.spec.out_predicate, OutPred::Sha256Eq(_)),
            "{}",
            w.job
        );
        assert_eq!(e.spec.out_predicate, w.spec_pass().out_predicate);
        let j = job_by_name(w.job).unwrap_or_else(|| panic!("job {}", w.job));
        assert_eq!(j.id as usize, 17 + i);
        let (_, code) = w.image(Twin::Pass);
        assert_eq!(j.image_digest, sha256(&code));
    }
    assert!(xl_tile_workload("bilisa2_policy").is_none());
}

#[test]
fn fixture_builder_layout_and_operand_checks() {
    // 1×1×1: smallest legal tile, hand-checked (-128 · -128 = 16384).
    let (entry, code) = fixture_s8_tile(1, 1, 1, &[-128], &[-128]);
    assert_eq!(entry, 0);
    let res = run_v2_tariff2_with(
        entry,
        &code,
        ResourceBudget::new(64, 4, 1),
        Cap::IoOutBounded,
    )
    .unwrap();
    assert_eq!(res.exit, ExitReason::Halt);
    assert_eq!(res.out, 16384i32.to_le_bytes());
    assert_eq!(res.cycles, epoch_cycles(1, 1, 1) + glue_cycles(1, 1, 1));
}
