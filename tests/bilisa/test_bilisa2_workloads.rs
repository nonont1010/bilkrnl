//! PATH_TAG=bilisa/2; SoftISA and V1 `bilisa` goldens untouched.
//!
//! 3A M1 acceptance: the seven SoftISA workloads ratify on BilISA `bilisa/2` with the same
//! `ExactBytes` (+ fail twins), digests framed as `BKART2`. Plus budget / ECALL (host-escape
//! analog) / illegal-custom-funct / cap / out-overflow fixtures, all pinned.
//!
//! Regenerate goldens (after an intentional contract change):
//! `BILISA_BLESS=1 cargo test -p bilkrnl-tests --test test_bilisa2_workloads`.

use std::env;
use std::fs;
use std::path::PathBuf;

use bilkrnl_core::bilisa::digest::{bilisa_artifact_bytes, bilisa_artifact_digest, bilisa_ratify};
use bilkrnl_core::bilisa::workloads::{
    run_v2, run_v2_with, v2_budget, Asm, V2_MAX_CYCLES, V2_WORKLOADS,
};
use bilkrnl_core::budget::ResourceBudget;
use bilkrnl_core::cap::Cap;
use bilkrnl_core::chamber::{chamber_ratify, ChamberDecision, ChamberReject, OutPred, RatifySpec};
use bilkrnl_core::digest::hex32;
use bilkrnl_core::enclave::artifact_digest;
use bilkrnl_core::isa::{EnclaveResult, ExitReason, FaultKind};
use bilkrnl_core::{job_by_name, PolicyStore, BILISA_PATH_TAG, BILISA_PATH_TAG_V2};

fn golden_dir() -> PathBuf {
    PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"))
        .join("bilisa")
        .join("golden")
}

fn bless() -> bool {
    env::var("BILISA_BLESS").is_ok()
}

/// Compare (or, under `BILISA_BLESS`, write) a golden hex file.
fn golden(name: &str, got: &str) {
    let path = golden_dir().join(name);
    if bless() {
        fs::write(&path, format!("{got}\n")).unwrap_or_else(|e| panic!("write {}: {e}", path.display()));
        return;
    }
    let want = fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
        .trim()
        .to_string();
    assert_eq!(got, want, "golden {name}");
}

fn golden_result(prefix: &str, res: &EnclaveResult) {
    golden(&format!("{prefix}.code_digest"), hex32(&res.code_digest).as_str());
    golden(&format!("{prefix}.out_digest"), hex32(&res.out_digest).as_str());
    golden(
        &format!("{prefix}.artifact_digest"),
        hex32(&bilisa_artifact_digest(res)).as_str(),
    );
}

/// Pinned `cycles` per workload (pass twin, fail twin) — differ from SoftISA by design.
const CYCLES: [(&str, u64, u64); 7] = [
    ("policy", 9, 14),
    ("rev4", 11, 11),
    ("rot4", 8, 8),
    ("sum4", 23, 23),
    ("cmp4", 33, 10),
    ("lenN", 6, 6),
    ("pack2", 8, 8),
];

#[test]
fn path_tags_are_distinct() {
    assert_eq!(BILISA_PATH_TAG, "bilisa");
    assert_eq!(BILISA_PATH_TAG_V2, "bilisa/2");
}

#[test]
fn seven_workloads_ratify_with_softisa_exact_bytes_and_pinned_bkart2() {
    for (w, (name, pass_cycles, fail_cycles)) in V2_WORKLOADS.iter().zip(CYCLES) {
        assert_eq!(w.name, name);
        let (entry, code) = (w.pass)();
        let pass = run_v2(entry, &code).expect(w.job);
        assert_eq!(pass.exit, ExitReason::Halt, "{}", w.job);
        assert_eq!(pass.out, w.pass_out, "{}", w.job);
        assert_eq!(pass.caps_at_exit, Cap::Compute, "{}", w.job);
        if !bless() {
            assert_eq!(pass.cycles, pass_cycles, "{} pass cycles", w.job);
        } else {
            println!("CYCLES {} pass={}", name, pass.cycles);
        }
        assert!(pass.cycles <= V2_MAX_CYCLES);
        golden_result(&format!("v2_{}_pass", w.name), &pass);

        match bilisa_ratify(&pass, &w.spec_pass()) {
            ChamberDecision::Ratified { artifact_digest: d } => {
                assert_eq!(d, bilisa_artifact_digest(&pass), "{}", w.job);
                // BKART2 framing, not the SoftISA/V1 legacy digest.
                assert_ne!(d, artifact_digest(&pass), "{}", w.job);
                assert!(bilisa_artifact_bytes(&pass).starts_with(b"BKART2\0"));
            }
            other => panic!("{}: expected Ratified, got {other:?}", w.job),
        }
        // V1/SoftISA helper still yields the legacy digest for the same result.
        assert!(matches!(
            chamber_ratify(&pass, &w.spec_pass()),
            ChamberDecision::Ratified { artifact_digest: d } if d == artifact_digest(&pass)
        ));

        // Fail twin: sealed payload mutated only.
        let (entry, fcode) = (w.fail)();
        let fail = run_v2(entry, &fcode).expect(w.job);
        assert_eq!(fail.exit, ExitReason::Halt, "{}", w.job);
        assert_eq!(fail.out, w.fail_out, "{}", w.job);
        if !bless() {
            assert_eq!(fail.cycles, fail_cycles, "{} fail cycles", w.job);
        } else {
            println!("CYCLES {} fail={}", name, fail.cycles);
        }
        assert_eq!(
            bilisa_ratify(&fail, &w.spec_pass()),
            ChamberDecision::Reject {
                reason: ChamberReject::OutPredicateFailed
            },
            "{} fail twin must be rejected by the pass spec",
            w.job
        );
        assert!(matches!(
            bilisa_ratify(&fail, &w.spec_fail()),
            ChamberDecision::Ratified { .. }
        ));
        golden_result(&format!("v2_{}_fail", w.name), &fail);
        assert_ne!(pass.code_digest, fail.code_digest);
    }
}

#[test]
fn registry_and_job_list_carry_bilisa2_names() {
    for w in V2_WORKLOADS {
        let e = PolicyStore::lookup(w.job).unwrap_or_else(|| panic!("policy {}", w.job));
        assert_eq!(e.spec.out_predicate, OutPred::ExactBytes(w.pass_out));
        assert_eq!(e.spec.max_cycles, V2_MAX_CYCLES);
        let j = job_by_name(w.job).unwrap_or_else(|| panic!("job {}", w.job));
        let (_, code) = (w.pass)();
        assert_eq!(j.image_digest, bilkrnl_core::digest::sha256(&code));
    }
}

// --- budget / host-escape analog / illegal-funct / cap / out fixtures ---

fn spec_halt_any() -> RatifySpec {
    RatifySpec {
        allowed_exits: &[ExitReason::Halt],
        max_cycles: V2_MAX_CYCLES,
        max_out_bytes: 8,
        required_caps_ceiling: Cap::Compute,
        out_predicate: OutPred::Any,
    }
}

fn run_asm(build: impl FnOnce(&mut Asm), budget: ResourceBudget, caps: Cap) -> EnclaveResult {
    let mut a = Asm::new();
    build(&mut a);
    run_v2_with(0, &a.finish(), budget, caps).expect("new_v2")
}

/// Pin a Halt fixture (multipage coverage): golden digests only.
fn pin_fixture_halt(name: &str, res: &EnclaveResult) {
    assert_eq!(res.exit, ExitReason::Halt, "{name}");
    golden_result(&format!("v2_fixture_{name}"), res);
}

/// Pin an exit-path fixture: exit/fault, BKART2 exit tag + fault code, golden digests, and
/// a Reject from the Halt-only spec (so a faulted run can never be ratified as a pass).
fn check_fixture(
    name: &str,
    res: EnclaveResult,
    exit: ExitReason,
    tag: u8,
    fault_code: u16,
) {
    assert_eq!(res.exit, exit, "{name}");
    let b = bilisa_artifact_bytes(&res);
    assert_eq!(b[17], tag, "{name} exit_tag");
    assert_eq!(&b[15..17], &fault_code.to_le_bytes(), "{name} fault_kind");
    golden_result(&format!("v2_fixture_{name}"), &res);
    assert_eq!(
        bilisa_ratify(&res, &spec_halt_any()),
        ChamberDecision::Reject {
            reason: ChamberReject::ExitNotAllowed
        },
        "{name}"
    );
}

#[test]
fn fixture_budget_exceeded() {
    // `jal x0, 0` spins forever; 16-cycle budget trips before any fault.
    let res = run_asm(
        |a| {
            let l = a.label();
            a.bind(l);
            a.j(l);
        },
        ResourceBudget::new(16, 8, 1),
        Cap::IoOutBounded,
    );
    assert_eq!(res.cycles, 17);
    check_fixture("budget_exceeded", res, ExitReason::BudgetExceeded, 1, 0);
}

#[test]
fn fixture_ecall_is_env_call() {
    // Host-escape analog on BilISA: ECALL never reaches a host; it is a typed fault.
    let res = run_asm(
        |a| {
            a.addi(1, 0, 7);
            a.ecall();
        },
        v2_budget(),
        Cap::Compute,
    );
    check_fixture("ecall", res, ExitReason::Fault(FaultKind::EnvCall), 2, 7);
}

#[test]
fn fixture_illegal_custom3_funct7() {
    let word = (4u32 << 25) | 0x7b; // custom-3, undefined funct7
    let res = run_asm(
        |a| {
            a.raw(word);
            a.ebreak();
        },
        v2_budget(),
        Cap::Compute,
    );
    check_fixture(
        "illegal_custom3",
        res,
        ExitReason::Fault(FaultKind::IllegalInsn(word)),
        2,
        8,
    );
}

#[test]
fn fixture_out_after_weaken_is_missing_cap() {
    let res = run_asm(
        |a| {
            a.weaken(Cap::Compute);
            a.addi(5, 0, 0x41);
            a.out(5);
            a.ebreak();
        },
        v2_budget(),
        Cap::IoOutBounded,
    );
    assert!(res.out.is_empty());
    check_fixture("missing_cap", res, ExitReason::Fault(FaultKind::MissingCap), 2, 5);
}

#[test]
fn fixture_out_overflow() {
    let res = run_asm(
        |a| {
            for _ in 0..3 {
                a.out(0);
            }
            a.ebreak();
        },
        ResourceBudget::new(64, 2, 1),
        Cap::IoOutBounded,
    );
    assert_eq!(res.out, [0, 0]);
    check_fixture("out_overflow", res, ExitReason::Fault(FaultKind::OutOverflow), 2, 6);
}

#[test]
fn fixture_multipage_store_ok() {
    let res = run_asm(
        |a| {
            a.lui(6, 1); // 0x1000
            a.addi(7, 0, 0x42);
            a.sb(7, 6, 0);
            a.ebreak();
        },
        ResourceBudget::new(64, 8, 2),
        Cap::Compute,
    );
    pin_fixture_halt("multipage_ok", &res);
}

#[test]
fn fixture_multipage_store_oob() {
    let res = run_asm(
        |a| {
            a.lui(6, 1); // 0x1000 — page 1 with a 1-page budget
            a.addi(7, 0, 0x42);
            a.sb(7, 6, 0);
            a.ebreak();
        },
        v2_budget(),
        Cap::Compute,
    );
    check_fixture(
        "multipage_oob",
        res,
        ExitReason::Fault(FaultKind::MemOob),
        2,
        3,
    );
}

#[test]
fn fixture_out_buf_oob_is_mem_oob() {
    let res = run_asm(
        |a| {
            a.addi(1, 0, 2047);
            a.addi(1, 1, 2047); // 4094
            a.addi(2, 0, 4);
            a.out_buf(1, 2); // [4094, 4098) straddles the 1-page arena
            a.ebreak();
        },
        v2_budget(),
        Cap::IoOutBounded,
    );
    assert!(res.out.is_empty());
    check_fixture("out_buf_oob", res, ExitReason::Fault(FaultKind::MemOob), 2, 3);
}
