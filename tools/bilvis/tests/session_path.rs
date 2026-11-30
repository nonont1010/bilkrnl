//! sum4 run→dispose→ratify matches pinned golden prefix (host tool contract).

use bilkrnl_core::budget::ResourceBudget;
use bilkrnl_core::cap::Cap;
use bilkrnl_core::chamber::{
    chamber_ratify, demo_cmp4_pass_spec, demo_lenn_pass_spec, demo_pack2_pass_spec,
    demo_sum4_pass_spec, ChamberDecision,
};
use bilkrnl_core::digest::hex32;
use bilkrnl_core::isa::{
    fixture_cmp4_pass_program, fixture_lenn_pass_program, fixture_pack2_pass_program,
    fixture_sum4_pass_program, Vm,
};

#[test]
fn sum4_step_dispose_ratify_matches_golden_prefix() {
    let (entry, code) = fixture_sum4_pass_program();
    let mut vm = Vm::new(&code, entry, ResourceBudget::new(256, 8, 1), Cap::IoOutBounded)
        .expect("vm");
    let result = vm.run();
    assert_eq!(result.out, vec![0x10]);
    assert_eq!(result.cycles, 150);
    vm.zeroize();
    match chamber_ratify(&result, &demo_sum4_pass_spec()) {
        ChamberDecision::Ratified { artifact_digest } => {
            let h = hex32(&artifact_digest);
            assert!(h.as_str().starts_with("8d76a73c18e48626"));
        }
        other => panic!("expected ratify, got {other:?}"),
    }
}

#[test]
fn cmp4_step_dispose_ratify_matches_golden_prefix() {
    let (entry, code) = fixture_cmp4_pass_program();
    let mut vm = Vm::new(&code, entry, ResourceBudget::new(256, 8, 1), Cap::IoOutBounded)
        .expect("vm");
    let result = vm.run();
    assert_eq!(result.out, vec![0x01]);
    assert_eq!(result.cycles, 24);
    vm.zeroize();
    match chamber_ratify(&result, &demo_cmp4_pass_spec()) {
        ChamberDecision::Ratified { artifact_digest } => {
            let h = hex32(&artifact_digest);
            assert!(h.as_str().starts_with("ad81704cadf0732d"));
        }
        other => panic!("expected ratify, got {other:?}"),
    }
}

#[test]
fn lenn_step_dispose_ratify_matches_golden_prefix() {
    let (entry, code) = fixture_lenn_pass_program();
    let mut vm = Vm::new(&code, entry, ResourceBudget::new(256, 8, 1), Cap::IoOutBounded)
        .expect("vm");
    let result = vm.run();
    assert_eq!(result.out, b"ABC".to_vec());
    assert_eq!(result.cycles, 22);
    vm.zeroize();
    match chamber_ratify(&result, &demo_lenn_pass_spec()) {
        ChamberDecision::Ratified { artifact_digest } => {
            let h = hex32(&artifact_digest);
            assert!(h.as_str().starts_with("48aafe76f28f57f5"));
        }
        other => panic!("expected ratify, got {other:?}"),
    }
}

#[test]
fn pack2_step_dispose_ratify_matches_golden_prefix() {
    let (entry, code) = fixture_pack2_pass_program();
    let mut vm = Vm::new(&code, entry, ResourceBudget::new(256, 8, 1), Cap::IoOutBounded)
        .expect("vm");
    let result = vm.run();
    assert_eq!(result.out, vec![0xab]);
    assert_eq!(result.cycles, 178);
    vm.zeroize();
    match chamber_ratify(&result, &demo_pack2_pass_spec()) {
        ChamberDecision::Ratified { artifact_digest } => {
            let h = hex32(&artifact_digest);
            assert!(h.as_str().starts_with("9d349c2c71f1abaf"));
        }
        other => panic!("expected ratify, got {other:?}"),
    }
}
