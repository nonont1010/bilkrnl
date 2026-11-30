#![no_main]
#![no_std]

extern crate alloc;

mod cli;
mod serial;
mod softcpu_mmio;

use bilkrnl_core::budget::ResourceBudget;
use bilkrnl_core::cap::Cap;
use bilkrnl_core::chamber::{
    chamber_ratify, demo_cmp4_pass_spec, demo_lenn_pass_spec, demo_pack2_pass_spec,
    demo_policy_pass_spec, demo_rev4_pass_spec, demo_rot4_pass_spec, demo_sum4_pass_spec,
    ChamberDecision,
};
use bilkrnl_core::digest::hex32;
use bilkrnl_core::enclave::{blast, EnclaveSlot};
use bilkrnl_core::image::BytecodeImage;
use bilkrnl_core::isa::{
    fixture_cmp4_pass_program, fixture_lenn_pass_program, fixture_pack2_pass_program,
    fixture_policy_pass_program, fixture_rev4_pass_program, fixture_rot4_pass_program,
    fixture_sum4_pass_program, EnclaveResult,
};
use uefi::prelude::*;
use uefi::runtime::{self, ResetType};

fn blast_auto(img: BytecodeImage) -> Result<(EnclaveResult, &'static str), ()> {
    if let Some(r) = softcpu_mmio::try_blast(&img) {
        return Ok((r, "softcpu"));
    }
    let mut slot = EnclaveSlot::new();
    blast(&mut slot, img).map(|r| (r, "interp")).map_err(|_| ())
}

fn ratify_line(label: &str, _result: &EnclaveResult, decision: ChamberDecision) {
    match decision {
        ChamberDecision::Ratified { artifact_digest } => {
            serial::write_str(label);
            serial::write_str(" RATIFIED ");
            serial::write_str(hex32(&artifact_digest).as_str());
            serial::write_str("\r\n");
        }
        ChamberDecision::Reject { .. } => {
            serial::write_str(label);
            serial::write_str(" REJECT\r\n");
        }
    }
}

#[entry]
fn main() -> Status {
    uefi::helpers::init().unwrap();
    serial::write_str("bilkrnl: ready\r\n");

    // Backend probe (softcpu MMIO vs interpreter).
    let backend = if softcpu_mmio::probe_mmio_base().is_some() {
        serial::write_str("softcpu: probed\r\n");
        "softcpu"
    } else {
        serial::write_str("softcpu: absent\r\n");
        "interp"
    };
    let _ = backend;

    // Workload 1: sealed policy gate (PASS) → dispose → ratify (TC-01 / TC-16).
    {
        let (entry, code) = fixture_policy_pass_program();
        let img = BytecodeImage::new(
            entry,
            code,
            Cap::IoOutBounded,
            ResourceBudget::new(128, 8, 1),
        )
        .expect("policy image");
        match blast_auto(img) {
            Ok((result, via)) => {
                serial::write_str("blast: policy via ");
                serial::write_str(via);
                serial::write_str("\r\n");
                ratify_line(
                    "chamber:",
                    &result,
                    chamber_ratify(&result, &demo_policy_pass_spec()),
                );
            }
            Err(()) => serial::write_str("blast: ERROR\r\n"),
        }
    }

    // Workload 2: sealed attested reverse (BIL! → !LIB).
    {
        let (entry, code) = fixture_rev4_pass_program();
        let img = BytecodeImage::new(
            entry,
            code,
            Cap::IoOutBounded,
            ResourceBudget::new(64, 8, 1),
        )
        .expect("rev4 image");
        match blast_auto(img) {
            Ok((result, via)) => {
                serial::write_str("blast: rev4 via ");
                serial::write_str(via);
                serial::write_str("\r\n");
                ratify_line(
                    "chamber:rev4:",
                    &result,
                    chamber_ratify(&result, &demo_rev4_pass_spec()),
                );
            }
            Err(()) => serial::write_str("blast:rev4: ERROR\r\n"),
        }
    }

    // Workload 3: sealed attested left-rotate (BIL1 → IL1B).
    {
        let (entry, code) = fixture_rot4_pass_program();
        let img = BytecodeImage::new(
            entry,
            code,
            Cap::IoOutBounded,
            ResourceBudget::new(64, 8, 1),
        )
        .expect("rot4 image");
        match blast_auto(img) {
            Ok((result, via)) => {
                serial::write_str("blast: rot4 via ");
                serial::write_str(via);
                serial::write_str("\r\n");
                ratify_line(
                    "chamber:rot4:",
                    &result,
                    chamber_ratify(&result, &demo_rot4_pass_spec()),
                );
            }
            Err(()) => serial::write_str("blast:rot4: ERROR\r\n"),
        }
    }

    // Workload 4: sealed wrapping checksum (03+05+07+01 → 0x10).
    {
        let (entry, code) = fixture_sum4_pass_program();
        let img = BytecodeImage::new(
            entry,
            code,
            Cap::IoOutBounded,
            ResourceBudget::new(256, 8, 1),
        )
        .expect("sum4 image");
        match blast_auto(img) {
            Ok((result, via)) => {
                serial::write_str("blast: sum4 via ");
                serial::write_str(via);
                serial::write_str("\r\n");
                ratify_line(
                    "chamber:sum4:",
                    &result,
                    chamber_ratify(&result, &demo_sum4_pass_spec()),
                );
            }
            Err(()) => serial::write_str("blast:sum4: ERROR\r\n"),
        }
    }

    // Workload 5: sealed 4-byte equality (AA BB CC DD == AA BB CC DD → 0x01).
    {
        let (entry, code) = fixture_cmp4_pass_program();
        let img = BytecodeImage::new(
            entry,
            code,
            Cap::IoOutBounded,
            ResourceBudget::new(256, 8, 1),
        )
        .expect("cmp4 image");
        match blast_auto(img) {
            Ok((result, via)) => {
                serial::write_str("blast: cmp4 via ");
                serial::write_str(via);
                serial::write_str("\r\n");
                ratify_line(
                    "chamber:cmp4:",
                    &result,
                    chamber_ratify(&result, &demo_cmp4_pass_spec()),
                );
            }
            Err(()) => serial::write_str("blast:cmp4: ERROR\r\n"),
        }
    }

    // Workload 6: lenN sealed length-prefixed emit (N=3 → ABC).
    {
        let (entry, code) = fixture_lenn_pass_program();
        let img = BytecodeImage::new(
            entry,
            code,
            Cap::IoOutBounded,
            ResourceBudget::new(256, 8, 1),
        )
        .expect("lenN image");
        match blast_auto(img) {
            Ok((result, via)) => {
                serial::write_str("blast: lenN via ");
                serial::write_str(via);
                serial::write_str("\r\n");
                ratify_line(
                    "chamber:lenN:",
                    &result,
                    chamber_ratify(&result, &demo_lenn_pass_spec()),
                );
            }
            Err(()) => serial::write_str("blast:lenN: ERROR\r\n"),
        }
    }

    // Workload 7: pack2 sealed nibble pack (0A,0B → 0xAB).
    {
        let (entry, code) = fixture_pack2_pass_program();
        let img = BytecodeImage::new(
            entry,
            code,
            Cap::IoOutBounded,
            ResourceBudget::new(256, 8, 1),
        )
        .expect("pack2 image");
        match blast_auto(img) {
            Ok((result, via)) => {
                serial::write_str("blast: pack2 via ");
                serial::write_str(via);
                serial::write_str("\r\n");
                ratify_line(
                    "chamber:pack2:",
                    &result,
                    chamber_ratify(&result, &demo_pack2_pass_spec()),
                );
            }
            Err(()) => serial::write_str("blast:pack2: ERROR\r\n"),
        }
    }

    // Serial CLI surface (help + blast parity commands) — interpreter path for parity.
    cli::run_demo_commands();

    // Opt-in interactive monitor (`cargo build --features monitor` / MONITOR=1).
    // Stock verify builds without the feature and still auto-halts here.
    #[cfg(feature = "monitor")]
    cli::run_monitor();

    serial::write_str("bilkrnl: halt\r\n");
    runtime::reset(ResetType::SHUTDOWN, Status::SUCCESS, None);
}
