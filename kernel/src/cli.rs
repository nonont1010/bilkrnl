//! Serial CLI surface — demo banner + opt-in interactive monitor.

use bilkrnl_core::bilisa::digest::{bilisa_artifact_digest_tariff, bilisa_ratify_tariff};
use bilkrnl_core::bilisa::slot::{bil_blast_with_tariff, BilIsaEnclaveSlot};
use bilkrnl_core::bilisa::tensor::{xl_tile_workload, Twin};
use bilkrnl_core::bilisa::workloads::{v2_budget, v2_workload};
use bilkrnl_core::bilisa::{BilPath, BilTariff};
use bilkrnl_core::budget::ResourceBudget;
use bilkrnl_core::cap::Cap;
use bilkrnl_core::chamber::{chamber_ratify, ChamberDecision};
use bilkrnl_core::digest::hex32;
use bilkrnl_core::enclave::{artifact_digest, artifact_digest_v2, blast, EnclaveSlot};
use bilkrnl_core::bilisa::digest::bilisa_artifact_digest_v3;
use bilkrnl_core::policy_store::policy_digest_v2;
use bilkrnl_core::image::BytecodeImage;
use bilkrnl_core::isa::{
    fixture_cmp4_pass_program, fixture_lenn_pass_program, fixture_pack2_pass_program,
    fixture_policy_pass_program, fixture_rev4_pass_program, fixture_rot4_pass_program,
    fixture_sum4_pass_program,
};
use bilkrnl_core::{
    fixture_addi42_ebreak, fixture_dotpack_ebreak, fixture_pack8_ebreak, PolicyEntry,
    PolicyStore,
};

use crate::serial;

/// V1: emit help + one-shot blast via the same core path (parity with harness).
pub fn run_demo_commands() {
    serial::write_str("cli: help enclave-load enclave-run enclave-dispose chamber-ratify blast\r\n");
    serial::write_str("cli: blast\r\n");
    do_blast("policy", None);
}

/// Fixture + budget for a registered job name (budgets match `main.rs` blast blocks).
fn job_image(name: &str) -> Option<(u32, alloc::vec::Vec<u8>, ResourceBudget)> {
    match name {
        "policy" => {
            let (entry, code) = fixture_policy_pass_program();
            Some((entry, code, ResourceBudget::new(128, 8, 1)))
        }
        "rev4" => {
            let (entry, code) = fixture_rev4_pass_program();
            Some((entry, code, ResourceBudget::new(64, 8, 1)))
        }
        "rot4" => {
            let (entry, code) = fixture_rot4_pass_program();
            Some((entry, code, ResourceBudget::new(64, 8, 1)))
        }
        "sum4" => {
            let (entry, code) = fixture_sum4_pass_program();
            Some((entry, code, ResourceBudget::new(256, 8, 1)))
        }
        "cmp4" => {
            let (entry, code) = fixture_cmp4_pass_program();
            Some((entry, code, ResourceBudget::new(256, 8, 1)))
        }
        "lenN" => {
            let (entry, code) = fixture_lenn_pass_program();
            Some((entry, code, ResourceBudget::new(256, 8, 1)))
        }
        "pack2" => {
            let (entry, code) = fixture_pack2_pass_program();
            Some((entry, code, ResourceBudget::new(256, 8, 1)))
        }
        _ => None,
    }
}

fn do_bilisa_addi42(policy: PolicyEntry, log: Option<&mut bilkrnl_core::AttestationLog>) {
    let (entry, code) = fixture_addi42_ebreak();
    do_bilisa(entry, code, policy, log, false, BilTariff::Flat1, None);
}

fn do_bilisa_pack8(policy: PolicyEntry, log: Option<&mut bilkrnl_core::AttestationLog>) {
    let (entry, code) = fixture_pack8_ebreak();
    do_bilisa(entry, code, policy, log, false, BilTariff::Flat1, None);
}

fn do_bilisa_dotpack(policy: PolicyEntry, log: Option<&mut bilkrnl_core::AttestationLog>) {
    let (entry, code) = fixture_dotpack_ebreak();
    do_bilisa(entry, code, policy, log, false, BilTariff::Flat1, None);
}

/// `v2 = false`: V1 `bilisa` (legacy digest). `v2 = true`: `bilisa/2` (`BKART2` digest,
/// `IoOutBounded` start, standard workload budget).
fn do_bilisa(
    entry: u32,
    code: alloc::vec::Vec<u8>,
    policy: PolicyEntry,
    mut log: Option<&mut bilkrnl_core::AttestationLog>,
    v2: bool,
    tariff: BilTariff,
    budget_override: Option<ResourceBudget>,
) {
    // Typed dispose lifecycle (load → run → dispose); ratify only after dispose.
    let (path, budget, caps) = if v2 {
        (
            BilPath::V2,
            budget_override.unwrap_or_else(v2_budget),
            Cap::IoOutBounded,
        )
    } else {
        (BilPath::V1, ResourceBudget::new(64, 8, 1), Cap::Compute)
    };
    let mut slot = BilIsaEnclaveSlot::new();
    let Ok(result) = bil_blast_with_tariff(&mut slot, path, tariff, &code, entry, budget, caps) else {
        serial::write_str("cli: ERROR\r\n");
        return;
    };

    let decision = if v2 {
        bilisa_ratify_tariff(&result, &policy.spec, tariff)
    } else {
        chamber_ratify(&result, &policy.spec)
    };
    if let Some(log) = log.as_mut() {
        let att_decision = match &decision {
            ChamberDecision::Ratified { .. } => bilkrnl_core::AttestationDecision::Ratified,
            ChamberDecision::Reject { .. } => bilkrnl_core::AttestationDecision::Reject,
        };
        let artifact = match &decision {
            ChamberDecision::Ratified { artifact_digest } => *artifact_digest,
            ChamberDecision::Reject { .. } if v2 => bilisa_artifact_digest_tariff(&result, tariff),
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
            if v2 {
                write_digest("cli: BKART3 ", &bilisa_artifact_digest_v3(&result, tariff));
            }
            write_digest("cli: BKPOL2 ", &policy_digest_v2(policy.name, &policy.spec));
        }
        ChamberDecision::Reject { .. } => serial::write_str("cli: REJECT\r\n"),
    }
}

fn write_digest(label: &str, digest: &[u8; 32]) {
    serial::write_str(label);
    serial::write_str(hex32(digest).as_str());
    serial::write_str("\r\n");
}

fn do_blast(job: &str, mut log: Option<&mut bilkrnl_core::AttestationLog>) {
    let Some(policy) = PolicyStore::lookup(job) else {
        serial::write_str("cli: unknown job ");
        serial::write_str(job);
        serial::write_str(
            " (try: policy|rev4|rot4|sum4|cmp4|lenN|pack2|bilisa_addi42|bilisa_pack8|bilisa_dotpack|bilisa2_policy|bilisa2_rev4|bilisa2_rot4|bilisa2_sum4|bilisa2_cmp4|bilisa2_lenN|bilisa2_pack2|bilisa2_xl_tile_small|bilisa2_xl_tile_large|bilisa2_dotpack)\r\n",
        );
        return;
    };
    if job == "bilisa_addi42" {
        do_bilisa_addi42(policy, log);
        return;
    }
    if job == "bilisa_pack8" {
        do_bilisa_pack8(policy, log);
        return;
    }
    if job == "bilisa_dotpack" {
        do_bilisa_dotpack(policy, log);
        return;
    }
    if job == "bilisa2_dotpack" {
        let (entry, code) = bilkrnl_core::bilisa::fixture_dotpack_out_ebreak();
        do_bilisa(entry, code, policy, log, true, BilTariff::Flat1, None);
        return;
    }
    if let Some(w) = v2_workload(job) {
        let (entry, code) = (w.pass)();
        do_bilisa(entry, code, policy, log, true, BilTariff::Flat1, None);
        return;
    }
    if let Some(w) = xl_tile_workload(job) {
        // `bilisa/2` `tariff_id = 2` (XL pulse): int8 tile, ratified by `Sha256Eq`.
        let (entry, code) = w.image(Twin::Pass);
        do_bilisa(
            entry,
            code,
            policy,
            log,
            true,
            BilTariff::XlPulse,
            Some(w.budget()),
        );
        return;
    }
    let Some((entry, code, budget)) = job_image(job) else {
        serial::write_str("cli: unknown job ");
        serial::write_str(job);
        serial::write_str("\r\n");
        return;
    };

    let mut slot = EnclaveSlot::new();
    let img = BytecodeImage::new(entry, code, Cap::IoOutBounded, budget).expect("cli image");

    match blast(&mut slot, img) {
        Ok(result) => {
            // Trust gate unchanged: dispose already done inside blast; ratify here.
            let decision = chamber_ratify(&result, &policy.spec);
            if let Some(log) = log.as_mut() {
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
                    write_digest("cli: BKART1V2 ", &artifact_digest_v2(&result));
                    write_digest("cli: BKPOL2 ", &policy_digest_v2(policy.name, &policy.spec));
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
/// Commands: `help`, `blast [job]`, `jobs`, `log`, `quit`.
#[cfg(feature = "monitor")]
pub fn run_monitor() {
    use bilkrnl_core::{job_list, AttestationLog};

    serial::write_str("monitor: ready (help|blast [job]|jobs|log|quit)\r\n");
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
        let (verb, rest) = match cmd.split_once(char::is_whitespace) {
            Some((v, r)) => (v, Some(r.trim())),
            None => (cmd, None),
        };
        match verb {
            "help" => {
                serial::write_str("monitor: help blast [job] jobs log quit\r\n");
                serial::write_str(
                    "  blast [job] — named fixture → chamber_ratify (default: policy)\r\n",
                );
                serial::write_str(
                    "    jobs: policy|rev4|rot4|sum4|cmp4|lenN|pack2|bilisa_addi42|bilisa_pack8|bilisa_dotpack|bilisa2_policy|bilisa2_rev4|bilisa2_rot4|bilisa2_sum4|bilisa2_cmp4|bilisa2_lenN|bilisa2_pack2|bilisa2_xl_tile_small|bilisa2_xl_tile_large\r\n",
                );
                serial::write_str("  jobs  — list registered JobHandle names\r\n");
                serial::write_str("  log   — print attestation log entries\r\n");
                serial::write_str("  quit  — exit monitor and halt\r\n");
            }
            "blast" => {
                let job = rest.filter(|s| !s.is_empty()).unwrap_or("policy");
                serial::write_str("cli: blast ");
                serial::write_str(job);
                serial::write_str("\r\n");
                do_blast(job, Some(&mut attest));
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
