//! Host-side e2e of load→run→dispose→ratify (mirrors TC-01 pipeline).

use bilkrnl_core::budget::ResourceBudget;
use bilkrnl_core::cap::Cap;
use bilkrnl_core::chamber::{
    chamber_ratify, demo_cmp4_fail_spec, demo_cmp4_pass_spec, demo_lenn_fail_spec,
    demo_lenn_pass_spec, demo_pack2_fail_spec, demo_pack2_pass_spec, demo_policy_fail_spec,
    demo_policy_pass_spec, demo_rev4_fail_spec, demo_rev4_pass_spec, demo_rot4_fail_spec,
    demo_rot4_pass_spec, demo_sum4_fail_spec, demo_sum4_pass_spec, ChamberDecision,
    ChamberReject,
};
use bilkrnl_core::digest::hex32;
use bilkrnl_core::enclave::{artifact_digest, blast, EnclaveSlot};
use bilkrnl_core::image::BytecodeImage;
use bilkrnl_core::isa::{
    fixture_cmp4_fail_program, fixture_cmp4_pass_program, fixture_lenn_fail_program,
    fixture_lenn_pass_program, fixture_pack2_fail_program, fixture_pack2_pass_program,
    fixture_policy_fail_program, fixture_policy_pass_program, fixture_rev4_fail_program,
    fixture_rev4_pass_program, fixture_rot4_fail_program, fixture_rot4_pass_program,
    fixture_sum4_fail_program, fixture_sum4_pass_program,
};

// Keep in lockstep with tests/system/golden/policy_pass.artifact_digest (TC-16 host gate).
const POLICY_PASS_ARTIFACT: &str =
    "14ad56f22141c89095b78d1eb28cd846b3ad2c331a5c693f24a9a68711b317ea";

#[test]
fn tc01_blast_chamber_pipeline() {
    let mut slot = EnclaveSlot::new();
    let (entry, code) = fixture_policy_pass_program();
    let img = BytecodeImage::new(
        entry,
        code,
        Cap::IoOutBounded,
        ResourceBudget::new(128, 8, 1),
    )
    .unwrap();
    let result = blast(&mut slot, img).unwrap();
    assert_eq!(result.out, b"PASS\n");
    assert_eq!(result.caps_at_exit, Cap::Compute);
    assert_eq!(result.cycles, 15);
    match chamber_ratify(&result, &demo_policy_pass_spec()) {
        ChamberDecision::Ratified { artifact_digest: d } => {
            assert_eq!(hex32(&d).as_str(), POLICY_PASS_ARTIFACT);
            assert_eq!(hex32(&artifact_digest(&result)).as_str(), POLICY_PASS_ARTIFACT);
        }
        ChamberDecision::Reject { reason } => panic!("unexpected reject: {:?}", reason),
    }
    let mem = slot.disposed_mem(bilkrnl_core::enclave::EnclaveId(1)).unwrap();
    assert!(mem.iter().all(|&b| b == 0));
}

#[test]
fn policy_fail_ratifies_fail_spec() {
    let mut slot = EnclaveSlot::new();
    let (entry, code) = fixture_policy_fail_program();
    let img = BytecodeImage::new(
        entry,
        code,
        Cap::IoOutBounded,
        ResourceBudget::new(128, 8, 1),
    )
    .unwrap();
    let result = blast(&mut slot, img).unwrap();
    assert_eq!(result.out, b"FAIL\n");
    assert_eq!(result.cycles, 21);
    assert!(matches!(
        chamber_ratify(&result, &demo_policy_fail_spec()),
        ChamberDecision::Ratified { .. }
    ));
    // PASS spec must reject FAIL out.
    match chamber_ratify(&result, &demo_policy_pass_spec()) {
        ChamberDecision::Reject {
            reason: ChamberReject::OutPredicateFailed,
        } => {}
        other => panic!("{:?}", other),
    }
}

#[test]
fn rev4_pass_ratifies_and_pins_digests() {
    let mut slot = EnclaveSlot::new();
    let (entry, code) = fixture_rev4_pass_program();
    let img = BytecodeImage::new(
        entry,
        code,
        Cap::IoOutBounded,
        ResourceBudget::new(64, 8, 1),
    )
    .unwrap();
    let result = blast(&mut slot, img).unwrap();
    assert_eq!(result.out, b"!LIB");
    assert_eq!(result.caps_at_exit, Cap::Compute);
    let d = match chamber_ratify(&result, &demo_rev4_pass_spec()) {
        ChamberDecision::Ratified { artifact_digest: d } => d,
        ChamberDecision::Reject { reason } => panic!("unexpected reject: {:?}", reason),
    };
    // Pin after first green run (also recorded in softcpu/PARITY.md + golden file).
    let art = hex32(&artifact_digest(&result));
    assert_eq!(hex32(&d).as_str(), art.as_str());
    assert_eq!(
        art.as_str(),
        include_str!("golden/rev4_pass.artifact_digest").trim()
    );
}

#[test]
fn rev4_fail_ratifies_fail_spec_only() {
    let mut slot = EnclaveSlot::new();
    let (entry, code) = fixture_rev4_fail_program();
    let img = BytecodeImage::new(
        entry,
        code,
        Cap::IoOutBounded,
        ResourceBudget::new(64, 8, 1),
    )
    .unwrap();
    let result = blast(&mut slot, img).unwrap();
    assert_eq!(result.out, b"XXXX");
    assert!(matches!(
        chamber_ratify(&result, &demo_rev4_fail_spec()),
        ChamberDecision::Ratified { .. }
    ));
    match chamber_ratify(&result, &demo_rev4_pass_spec()) {
        ChamberDecision::Reject {
            reason: ChamberReject::OutPredicateFailed,
        } => {}
        other => panic!("{:?}", other),
    }
}

#[test]
fn rot4_pass_ratifies_and_pins_digests() {
    let mut slot = EnclaveSlot::new();
    let (entry, code) = fixture_rot4_pass_program();
    let img = BytecodeImage::new(
        entry,
        code,
        Cap::IoOutBounded,
        ResourceBudget::new(64, 8, 1),
    )
    .unwrap();
    let result = blast(&mut slot, img).unwrap();
    assert_eq!(result.out, b"IL1B");
    assert_eq!(result.caps_at_exit, Cap::Compute);
    let d = match chamber_ratify(&result, &demo_rot4_pass_spec()) {
        ChamberDecision::Ratified { artifact_digest: d } => d,
        ChamberDecision::Reject { reason } => panic!("unexpected reject: {:?}", reason),
    };
    let art = hex32(&artifact_digest(&result));
    assert_eq!(hex32(&d).as_str(), art.as_str());
    assert_eq!(
        art.as_str(),
        include_str!("golden/rot4_pass.artifact_digest").trim()
    );
}

#[test]
fn rot4_fail_ratifies_fail_spec_only() {
    let mut slot = EnclaveSlot::new();
    let (entry, code) = fixture_rot4_fail_program();
    let img = BytecodeImage::new(
        entry,
        code,
        Cap::IoOutBounded,
        ResourceBudget::new(64, 8, 1),
    )
    .unwrap();
    let result = blast(&mut slot, img).unwrap();
    assert_eq!(result.out, b"XXXX");
    assert!(matches!(
        chamber_ratify(&result, &demo_rot4_fail_spec()),
        ChamberDecision::Ratified { .. }
    ));
    match chamber_ratify(&result, &demo_rot4_pass_spec()) {
        ChamberDecision::Reject {
            reason: ChamberReject::OutPredicateFailed,
        } => {}
        other => panic!("{:?}", other),
    }
}

#[test]
fn sum4_pass_ratifies_and_pins_digests() {
    let mut slot = EnclaveSlot::new();
    let (entry, code) = fixture_sum4_pass_program();
    let img = BytecodeImage::new(
        entry,
        code,
        Cap::IoOutBounded,
        ResourceBudget::new(256, 8, 1),
    )
    .unwrap();
    let result = blast(&mut slot, img).unwrap();
    assert_eq!(result.out, b"\x10");
    assert_eq!(result.caps_at_exit, Cap::Compute);
    let d = match chamber_ratify(&result, &demo_sum4_pass_spec()) {
        ChamberDecision::Ratified { artifact_digest: d } => d,
        ChamberDecision::Reject { reason } => panic!("unexpected reject: {:?}", reason),
    };
    let art = hex32(&artifact_digest(&result));
    assert_eq!(hex32(&d).as_str(), art.as_str());
    assert_eq!(
        art.as_str(),
        include_str!("golden/sum4_pass.artifact_digest").trim()
    );
}

#[test]
fn sum4_fail_ratifies_fail_spec_only() {
    let mut slot = EnclaveSlot::new();
    let (entry, code) = fixture_sum4_fail_program();
    let img = BytecodeImage::new(
        entry,
        code,
        Cap::IoOutBounded,
        ResourceBudget::new(256, 8, 1),
    )
    .unwrap();
    let result = blast(&mut slot, img).unwrap();
    assert_eq!(result.out, b"\x00");
    assert!(matches!(
        chamber_ratify(&result, &demo_sum4_fail_spec()),
        ChamberDecision::Ratified { .. }
    ));
    match chamber_ratify(&result, &demo_sum4_pass_spec()) {
        ChamberDecision::Reject {
            reason: ChamberReject::OutPredicateFailed,
        } => {}
        other => panic!("{:?}", other),
    }
}

#[test]
fn cmp4_pass_ratifies_and_pins_digests() {
    let mut slot = EnclaveSlot::new();
    let (entry, code) = fixture_cmp4_pass_program();
    let img = BytecodeImage::new(
        entry,
        code,
        Cap::IoOutBounded,
        ResourceBudget::new(256, 8, 1),
    )
    .unwrap();
    let result = blast(&mut slot, img).unwrap();
    assert_eq!(result.out, b"\x01");
    assert_eq!(result.caps_at_exit, Cap::Compute);
    let d = match chamber_ratify(&result, &demo_cmp4_pass_spec()) {
        ChamberDecision::Ratified { artifact_digest: d } => d,
        ChamberDecision::Reject { reason } => panic!("unexpected reject: {:?}", reason),
    };
    let art = hex32(&artifact_digest(&result));
    assert_eq!(hex32(&d).as_str(), art.as_str());
    assert_eq!(
        art.as_str(),
        include_str!("golden/cmp4_pass.artifact_digest").trim()
    );
}

#[test]
fn cmp4_fail_ratifies_fail_spec_only() {
    let mut slot = EnclaveSlot::new();
    let (entry, code) = fixture_cmp4_fail_program();
    let img = BytecodeImage::new(
        entry,
        code,
        Cap::IoOutBounded,
        ResourceBudget::new(256, 8, 1),
    )
    .unwrap();
    let result = blast(&mut slot, img).unwrap();
    assert_eq!(result.out, b"\x00");
    assert!(matches!(
        chamber_ratify(&result, &demo_cmp4_fail_spec()),
        ChamberDecision::Ratified { .. }
    ));
    match chamber_ratify(&result, &demo_cmp4_pass_spec()) {
        ChamberDecision::Reject {
            reason: ChamberReject::OutPredicateFailed,
        } => {}
        other => panic!("{:?}", other),
    }
}

#[test]
fn cmp4_each_sealed_byte_mismatch_outs_zero() {
    let (entry, pass) = fixture_cmp4_pass_program();
    let (_, fail) = fixture_cmp4_fail_program();
    assert_eq!(pass.len(), fail.len());
    assert_eq!(pass.iter().zip(&fail).filter(|(a, b)| a != b).count(), 1);
    for i in 0..4usize {
        // Flip B[i] (@4+i) only; the pass stream must reject it.
        let mut code = pass.clone();
        code[4 + i] ^= 0x01;
        let mut slot = EnclaveSlot::new();
        let img = BytecodeImage::new(
            entry,
            code,
            Cap::IoOutBounded,
            ResourceBudget::new(256, 8, 1),
        )
        .unwrap();
        let result = blast(&mut slot, img).unwrap();
        assert_eq!(result.out, b"\x00", "B[{i}] mismatch must Out 0x00");
        assert!(matches!(
            chamber_ratify(&result, &demo_cmp4_fail_spec()),
            ChamberDecision::Ratified { .. }
        ));
    }
}

#[test]
fn cmp4_pass_cycle_count_well_under_budget() {
    let mut slot = EnclaveSlot::new();
    let (entry, code) = fixture_cmp4_pass_program();
    let img = BytecodeImage::new(
        entry,
        code,
        Cap::IoOutBounded,
        ResourceBudget::new(256, 8, 1),
    )
    .unwrap();
    let result = blast(&mut slot, img).unwrap();
    assert_eq!(result.cycles, 24);
}

fn run_softisa(entry: u32, code: Vec<u8>) -> bilkrnl_core::isa::EnclaveResult {
    let mut slot = EnclaveSlot::new();
    let img = BytecodeImage::new(
        entry,
        code,
        Cap::IoOutBounded,
        ResourceBudget::new(256, 8, 1),
    )
    .unwrap();
    blast(&mut slot, img).unwrap()
}

#[test]
fn lenn_pass_ratifies_and_pins_digests() {
    let (entry, code) = fixture_lenn_pass_program();
    assert_eq!(entry, 5);
    assert_eq!(&code[..5], &[0x03, 0x41, 0x42, 0x43, 0x00]);
    let result = run_softisa(entry, code);
    assert_eq!(result.out, b"ABC");
    assert_eq!(result.caps_at_exit, Cap::Compute);
    assert_eq!(
        hex32(&result.code_digest).as_str(),
        "b4924e3c0361738b0d381556c9c2a3cfa0ca22d0526ad63549bb5936a2130f1a"
    );
    assert_eq!(
        hex32(&result.out_digest).as_str(),
        "b5d4045c3f466fa91fe2cc6abe79232a1a57cdf104f7a26e716e0a1e2789df78"
    );
    let d = match chamber_ratify(&result, &demo_lenn_pass_spec()) {
        ChamberDecision::Ratified { artifact_digest: d } => d,
        ChamberDecision::Reject { reason } => panic!("unexpected reject: {:?}", reason),
    };
    let art = hex32(&artifact_digest(&result));
    assert_eq!(hex32(&d).as_str(), art.as_str());
    assert_eq!(
        art.as_str(),
        include_str!("golden/lenN_pass.artifact_digest").trim()
    );
}

#[test]
fn lenn_fail_ratifies_fail_spec_only() {
    let (entry, code) = fixture_lenn_fail_program();
    assert_eq!(code[0], 0x02);
    let result = run_softisa(entry, code);
    assert_eq!(result.out, b"AB");
    assert!(matches!(
        chamber_ratify(&result, &demo_lenn_fail_spec()),
        ChamberDecision::Ratified { .. }
    ));
    match chamber_ratify(&result, &demo_lenn_pass_spec()) {
        ChamberDecision::Reject {
            reason: ChamberReject::OutPredicateFailed,
        } => {}
        other => panic!("{:?}", other),
    }
}

#[test]
fn lenn_emits_exactly_n_bytes_for_each_n() {
    let (entry, pass) = fixture_lenn_pass_program();
    let payload = [0x41u8, 0x42, 0x43, 0x00];
    for n in 0..=4usize {
        let mut code = pass.clone();
        code[0] = n as u8;
        let result = run_softisa(entry, code);
        assert_eq!(result.out, &payload[..n], "N={n}");
        assert_eq!(result.caps_at_exit, Cap::Compute, "N={n}");
        assert!(result.cycles <= 256, "N={n}");
    }
}

#[test]
fn lenn_pass_cycle_count_well_under_budget() {
    let (entry, code) = fixture_lenn_pass_program();
    let result = run_softisa(entry, code);
    assert!(result.cycles < 256);
    assert_eq!(result.cycles, 22);
}

#[test]
fn pack2_pass_ratifies_and_pins_digests() {
    let (entry, code) = fixture_pack2_pass_program();
    assert_eq!(entry, 2);
    assert_eq!(&code[..2], &[0x0a, 0x0b]);
    let result = run_softisa(entry, code);
    assert_eq!(result.out, b"\xab");
    assert_eq!(result.caps_at_exit, Cap::Compute);
    assert_eq!(
        hex32(&result.code_digest).as_str(),
        "7d0c8c0fef239b8ab3fd3e47eabd01ae197ef803b3076581f56ab6798b3f5985"
    );
    assert_eq!(
        hex32(&result.out_digest).as_str(),
        "087d80f7f182dd44f184aa86ca34488853ebcc04f0c60d5294919a466b463831"
    );
    let d = match chamber_ratify(&result, &demo_pack2_pass_spec()) {
        ChamberDecision::Ratified { artifact_digest: d } => d,
        ChamberDecision::Reject { reason } => panic!("unexpected reject: {:?}", reason),
    };
    let art = hex32(&artifact_digest(&result));
    assert_eq!(hex32(&d).as_str(), art.as_str());
    assert_eq!(
        art.as_str(),
        include_str!("golden/pack2_pass.artifact_digest").trim()
    );
}

#[test]
fn pack2_fail_ratifies_fail_spec_only() {
    let (entry, code) = fixture_pack2_fail_program();
    assert_eq!(code[1], 0x00);
    let result = run_softisa(entry, code);
    assert_eq!(result.out, b"\xa0");
    assert!(matches!(
        chamber_ratify(&result, &demo_pack2_fail_spec()),
        ChamberDecision::Ratified { .. }
    ));
    match chamber_ratify(&result, &demo_pack2_pass_spec()) {
        ChamberDecision::Reject {
            reason: ChamberReject::OutPredicateFailed,
        } => {}
        other => panic!("{:?}", other),
    }
}

#[test]
fn pack2_all_nibble_pairs_pack_within_budget() {
    let (entry, pass) = fixture_pack2_pass_program();
    for hi in 0..=0x0fu8 {
        for lo in 0..=0x0fu8 {
            let mut code = pass.clone();
            code[0] = hi;
            code[1] = lo;
            let result = run_softisa(entry, code);
            assert_eq!(result.out, [(hi << 4) | lo], "hi={hi:x} lo={lo:x}");
            assert_eq!(result.caps_at_exit, Cap::Compute);
            assert!(result.cycles <= 256, "hi={hi:x} lo={lo:x}");
        }
    }
}

#[test]
fn pack2_pass_cycle_count_well_under_budget() {
    let (entry, code) = fixture_pack2_pass_program();
    let result = run_softisa(entry, code);
    assert_eq!(result.cycles, 178);
}
