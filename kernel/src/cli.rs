//! Serial CLI surface — demo banner + opt-in interactive monitor.

use bilkrnl_core::budget::ResourceBudget;
use bilkrnl_core::cap::Cap;
use bilkrnl_core::chamber::{chamber_ratify, demo_policy_pass_spec, ChamberDecision};
use bilkrnl_core::digest::hex32;
use bilkrnl_core::enclave::{artifact_digest, blast, EnclaveSlot};
use bilkrnl_core::image::BytecodeImage;
use bilkrnl_core::isa::fixture_policy_pass_program;

use crate::serial;

/// V1: emit help + one-shot blast via the same core path (parity with harness).
pub fn run_demo_commands() {
    serial::write_str("cli: help enclave-load enclave-run enclave-dispose chamber-ratify blast\r\n");
    serial::write_str("cli: blast\r\n");
    do_blast(None);
}

fn do_blast(mut log: Option<&mut bilkrnl_core::AttestationLog>) {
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
        Ok(result) => {
            // Trust gate unchanged: dispose already done inside blast; ratify here.
            let decision = chamber_ratify(&result, &demo_policy_pass_spec());
            if let Some(log) = log.as_mut() {
                let policy = bilkrnl_core::PolicyStore::lookup("policy")
                    .expect("policy registry entry");
                let att_decision = match &decision {
                    ChamberDecision::Ratified { .. } => {
                        bilkrnl_core::AttestationDecision::Ratified
                    }
                    ChamberDecision::Reject { .. } => bilkrnl_core::AttestationDecision::Reject,
                };
                let artifact = match &decision {
                    ChamberDecision::Ratified { artifact_digest } => *artifact_digest,
                    ChamberDecision::Reject { .. } => artifact_digest(&result),
                };
                let _ = log.append(bilkrnl_core::AttestationRecord {
                    image_digest: result.code_digest,
                    policy_digest: policy.digest,
                    artifact_digest: artifact,
                    decision: att_decision,
                });
            }
            match decision {
                ChamberDecision::Ratified { artifact_digest } => {
                    serial::write_str("cli: RATIFIED ");
                    serial::write_str(hex32(&artifact_digest).as_str());
                    serial::write_str("\r\n");
                }
                ChamberDecision::Reject { .. } => serial::write_str("cli: REJECT\r\n"),
            }
        }
        Err(_) => serial::write_str("cli: ERROR\r\n"),
    }
}

/// Decimal write for monitor listings (no_std, no alloc).
#[cfg(feature = "monitor")]
fn write_u32(mut n: u32) {
    let mut buf = [0u8; 10];
    let mut i = buf.len();
    if n == 0 {
        serial::write_str("0");
        return;
    }
    while n > 0 {
        i -= 1;
        buf[i] = b'0' + (n % 10) as u8;
        n /= 10;
    }
    if let Ok(s) = core::str::from_utf8(&buf[i..]) {
        serial::write_str(s);
    }
}

/// Interactive chamber monitor. Built only with `--features monitor` (MONITOR=1).
///
/// Commands: `help`, `blast`, `jobs`, `log`, `quit`.
#[cfg(feature = "monitor")]
pub fn run_monitor() {
    use bilkrnl_core::{job_list, AttestationLog};

    serial::write_str("monitor: ready (help|blast|jobs|log|quit)\r\n");
    let mut attest = AttestationLog::new();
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
                serial::write_str("monitor: help blast jobs log quit\r\n");
                serial::write_str("  blast — policy fixture → chamber_ratify (interp)\r\n");
                serial::write_str("  jobs  — list registered JobHandle names\r\n");
                serial::write_str("  log   — print attestation log entries\r\n");
                serial::write_str("  quit  — exit monitor and halt\r\n");
            }
            "blast" => {
                serial::write_str("cli: blast\r\n");
                do_blast(Some(&mut attest));
            }
            "jobs" => {
                serial::write_str("monitor: jobs\r\n");
                for j in job_list() {
                    serial::write_str("  ");
                    write_u32(j.id);
                    serial::write_str(" ");
                    serial::write_str(j.name);
                    serial::write_str(" ");
                    serial::write_str(hex32(&j.image_digest).as_str());
                    serial::write_str("\r\n");
                }
            }
            "log" => {
                if attest.is_empty() {
                    serial::write_str("monitor: log (empty)\r\n");
                } else {
                    serial::write_str("monitor: log\r\n");
                    for (i, r) in attest.iter().enumerate() {
                        serial::write_str("  ");
                        write_u32(i as u32);
                        serial::write_str(" ");
                        serial::write_str(r.decision.as_str());
                        serial::write_str(" img=");
                        serial::write_str(hex32(&r.image_digest).as_str());
                        serial::write_str(" pol=");
                        serial::write_str(hex32(&r.policy_digest).as_str());
                        serial::write_str(" art=");
                        serial::write_str(hex32(&r.artifact_digest).as_str());
                        serial::write_str("\r\n");
                    }
                }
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
