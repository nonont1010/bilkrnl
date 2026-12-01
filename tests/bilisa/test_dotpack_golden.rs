//! PATH_TAG=bilisa; SoftISA goldens untouched.
//!
//! Sealed BilISA crucible golden for `fixture_dotpack_ebreak` (`dot4 + pack_rgba8`).

use std::env;
use std::fs;
use std::path::PathBuf;

use bilkrnl_core::bilisa::demo_dotpack_spec;
use bilkrnl_core::budget::ResourceBudget;
use bilkrnl_core::cap::Cap;
use bilkrnl_core::chamber::{chamber_ratify, ChamberDecision};
use bilkrnl_core::digest::hex32;
use bilkrnl_core::enclave::artifact_digest;
use bilkrnl_core::fixture_dotpack_ebreak;
use bilkrnl_core::isa::ExitReason;
use bilkrnl_core::BilVm;

fn golden_dir() -> PathBuf {
    PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"))
        .join("bilisa")
        .join("golden")
}

fn load_golden_hex(name: &str) -> String {
    let path = golden_dir().join(name);
    fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
        .trim()
        .to_string()
}

#[test]
fn dotpack_pass_golden() {
    let want_code = load_golden_hex("dotpack_pass.code_digest");
    let want_out = load_golden_hex("dotpack_pass.out_digest");
    let want_artifact = load_golden_hex("dotpack_pass.artifact_digest");

    let (entry, code) = fixture_dotpack_ebreak();
    let mut vm = BilVm::new(&code, entry, ResourceBudget::new(64, 8, 1), Cap::Compute)
        .expect("BilVm::new");
    let res = vm.run();

    assert_eq!(res.exit, ExitReason::Halt);
    assert_eq!(res.cycles, 15);
    assert!(res.out.is_empty());
    assert_eq!(vm.x[6], 0.5f32.to_bits());
    assert_eq!(vm.x[5], 0x8080_8080);
    assert_eq!(hex32(&res.code_digest).as_str(), want_code);
    assert_eq!(hex32(&res.out_digest).as_str(), want_out);

    let art = hex32(&artifact_digest(&res));
    assert_eq!(art.as_str(), want_artifact);

    match chamber_ratify(&res, &demo_dotpack_spec()) {
        ChamberDecision::Ratified { artifact_digest: d } => {
            assert_eq!(hex32(&d).as_str(), want_artifact);
            assert_eq!(d, artifact_digest(&res));
        }
        other => panic!("expected Ratified, got {other:?}"),
    }
}