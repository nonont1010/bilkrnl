//! Serial CLI surface — demo banner + opt-in interactive monitor.

use bilkrnl_core::budget::ResourceBudget;
use bilkrnl_core::cap::Cap;
use bilkrnl_core::chamber::{chamber_ratify, demo_policy_pass_spec, ChamberDecision};
use bilkrnl_core::digest::hex32;
use bilkrnl_core::enclave::{blast, EnclaveSlot};
use bilkrnl_core::image::BytecodeImage;
use bilkrnl_core::isa::fixture_policy_pass_program;

use crate::serial;

/// V1: emit help + one-shot blast via the same core path (parity with harness).
pub fn run_demo_commands() {
    serial::write_str("cli: help enclave-load enclave-run enclave-dispose chamber-ratify blast\r\n");
    serial::write_str("cli: blast\r\n");
    do_blast();
}

fn do_blast() {
    let mut slot = EnclaveSlot::new();
    let (entry, code) = fixture_policy_pass_program();
    let img = BytecodeImage::new(
        entry,
        code,
        Cap::IoOutBounded,
        ResourceBudget::new(128, 8, 1),
    )
    .expect("cli image");

    match blast(&mut slot, img) {
        Ok(result) => match chamber_ratify(&result, &demo_policy_pass_spec()) {
            ChamberDecision::Ratified { artifact_digest } => {
                serial::write_str("cli: RATIFIED ");
                serial::write_str(hex32(&artifact_digest).as_str());
                serial::write_str("\r\n");
            }
            ChamberDecision::Reject { .. } => serial::write_str("cli: REJECT\r\n"),
        },
        Err(_) => serial::write_str("cli: ERROR\r\n"),
    }
}

/// Interactive chamber monitor. Built only with `--features monitor` (MONITOR=1).
///
/// Commands: `help`, `blast` (policy fixture → ratify), `quit`.
#[cfg(feature = "monitor")]
pub fn run_monitor() {
    serial::write_str("monitor: ready (help|blast|quit)\r\n");
    let mut line = [0u8; 64];
    loop {
        serial::write_str("bilkrnl> ");
        let n = serial::read_line(&mut line);
        let cmd = core::str::from_utf8(&line[..n])
            .unwrap_or("")
            .trim();
        if cmd.is_empty() {
            continue;
        }
        match cmd {
            "help" => {
                serial::write_str("monitor: help blast quit\r\n");
                serial::write_str("  blast — policy fixture → chamber_ratify (interp)\r\n");
                serial::write_str("  quit  — exit monitor and halt\r\n");
            }
            "blast" => {
                serial::write_str("cli: blast\r\n");
                do_blast();
            }
            "quit" | "exit" | "halt" => {
                serial::write_str("monitor: bye\r\n");
                break;
            }
            _ => {
                serial::write_str("monitor: unknown (try help)\r\n");
            }
        }
    }
}
