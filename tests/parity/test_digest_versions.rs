//! Versioned artifact framings and the dotpack job that emits its results.
//!
//! The expected hex was computed from the byte layout alone; `softcpu/qemu` pins the same values
//! for the C bodies, so Rust and C cannot drift apart unnoticed.

use bilkrnl_core::bilisa::digest::{bilisa_artifact_digest_v3, bilisa_ratify_tariff};
use bilkrnl_core::bilisa::fixture_dotpack_out_ebreak;
use bilkrnl_core::bilisa::BilPath;
use bilkrnl_core::cap::Cap;
use bilkrnl_core::chamber::ChamberDecision;
use bilkrnl_core::digest::{hex32, sha256};
use bilkrnl_core::enclave::artifact_digest_v2;
use bilkrnl_core::isa::{EnclaveResult, ExitReason, FaultKind};
use bilkrnl_core::{bil_blast, BilIsaEnclaveSlot, BilTariff, PolicyStore, ResourceBudget};

fn sample(fault: FaultKind) -> EnclaveResult {
    EnclaveResult {
        exit: ExitReason::Fault(fault),
        out: b"hi".to_vec(),
        cycles: 0x0102_0304_0506_0708,
        mem_high_water: 1,
        code_digest: [0xc0; 32],
        out_digest: sha256(b"hi"),
        caps_at_exit: Cap::Compute,
    }
}

#[test]
fn softisa_v2_vector() {
    let d = artifact_digest_v2(&sample(FaultKind::IllegalOpcode(0x07)));
    assert_eq!(
        hex32(&d).as_str(),
        "5ce2406ba1b1cff2b16153e051c733e7ab20b7b5245738d021dd25ad6ad2152d"
    );
}

#[test]
fn bilisa_v3_vector() {
    let r = sample(FaultKind::IllegalInsn(0xdead_beef));
    let d = bilisa_artifact_digest_v3(&r, BilTariff::Flat1);
    assert_eq!(
        hex32(&d).as_str(),
        "786c55c459ffd85790f9e74d22a34609946a800c87d5ced9da2b5f00d7688663"
    );
}

#[test]
fn dotpack_job_emits_and_ratifies_both_results() {
    let (entry, code) = fixture_dotpack_out_ebreak();
    let mut slot = BilIsaEnclaveSlot::new();
    let result = bil_blast(
        &mut slot,
        BilPath::V2,
        &code,
        entry,
        ResourceBudget::new(128, 8, 1),
        Cap::IoOutBounded,
    )
    .unwrap();
    assert_eq!(result.exit, ExitReason::Halt);
    assert_eq!(result.out, [0x00, 0x00, 0x00, 0x3f, 0x80, 0x80, 0x80, 0x80]);
    assert_eq!(
        hex32(&result.out_digest).as_str(),
        "b9f73e44186e09f9e6cc5f92548acff0a55f9b519a5427ea42b60ceeb6a2d3ea"
    );
    let spec = PolicyStore::lookup("bilisa2_dotpack").unwrap().spec;
    assert!(matches!(
        bilisa_ratify_tariff(&result, &spec, BilTariff::Flat1),
        ChamberDecision::Ratified { .. }
    ));

    // A wrong number is now a rejected job.
    let mut wrong = result.clone();
    wrong.out[4] ^= 1;
    assert!(matches!(
        bilisa_ratify_tariff(&wrong, &spec, BilTariff::Flat1),
        ChamberDecision::Reject { .. }
    ));
}

/// The C body reads this image (`softcpu/qemu/test_bil_bilisa.c`); it must be the registry's.
#[test]
fn dotpack_fixture_file_is_current() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/bilisa/fixtures/v2d_dotpack.bin"
    );
    let (_, code) = fixture_dotpack_out_ebreak();
    if std::env::var("BILISA_BLESS").is_ok() {
        std::fs::write(path, &code).unwrap();
    }
    assert_eq!(
        std::fs::read(path).unwrap(),
        code,
        "run with BILISA_BLESS=1"
    );
}

#[test]
fn dotpack_job_bkart2_vector() {
    let (entry, code) = fixture_dotpack_out_ebreak();
    let mut slot = BilIsaEnclaveSlot::new();
    let budget = ResourceBudget::new(128, 8, 1);
    let result = bil_blast(
        &mut slot,
        BilPath::V2,
        &code,
        entry,
        budget,
        Cap::IoOutBounded,
    )
    .unwrap();
    let digest = bilkrnl_core::bilisa::digest::bilisa_artifact_digest(&result);
    assert_eq!(
        (result.cycles, hex32(&digest).as_str()),
        (
            21,
            "1a4ef6cbad8a25adbc4a39c3c1d369175dc64dca27984cb5d567074095b7b8f1"
        )
    );
}
