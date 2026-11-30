//! Blast chamber: ratify results with no trust that execution was safe.

use crate::cap::Cap;
use crate::digest::sha256;
use crate::enclave::artifact_digest;
use crate::isa::{EnclaveResult, ExitReason};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OutPred {
    ExactBytes(&'static [u8]),
    Sha256Eq([u8; 32]),
    LenLe(u32),
    Any,
}

#[derive(Clone, Debug)]
pub struct RatifySpec {
    pub allowed_exits: &'static [ExitReason],
    pub max_cycles: u64,
    pub max_out_bytes: u32,
    pub required_caps_ceiling: Cap,
    pub out_predicate: OutPred,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChamberReject {
    ExitNotAllowed,
    CyclesOverBudget { cycles: u64, max: u64 },
    OutTooLarge { len: u32, max: u32 },
    CapCeilingViolated { at_exit: Cap, ceiling: Cap },
    OutPredicateFailed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChamberDecision {
    Ratified { artifact_digest: [u8; 32] },
    Reject { reason: ChamberReject },
}

fn exit_allowed(spec: &RatifySpec, exit: ExitReason) -> bool {
    spec.allowed_exits.iter().any(|e| match (e, exit) {
        (ExitReason::Halt, ExitReason::Halt) => true,
        (ExitReason::BudgetExceeded, ExitReason::BudgetExceeded) => true,
        (ExitReason::Fault(a), ExitReason::Fault(b)) => *a == b,
        // Allow matching Fault(_) loosely if same discriminant only when equal
        _ => false,
    })
}

fn out_ok(pred: &OutPred, out: &[u8]) -> bool {
    match pred {
        OutPred::Any => true,
        OutPred::LenLe(n) => out.len() as u32 <= *n,
        OutPred::ExactBytes(exp) => out == *exp,
        OutPred::Sha256Eq(exp) => &sha256(out) == exp,
    }
}

/// Ratify an enclave result. Caller must have already disposed enclave state.
pub fn chamber_ratify(res: &EnclaveResult, expect: &RatifySpec) -> ChamberDecision {
    if !exit_allowed(expect, res.exit) {
        return ChamberDecision::Reject {
            reason: ChamberReject::ExitNotAllowed,
        };
    }
    if res.cycles > expect.max_cycles {
        return ChamberDecision::Reject {
            reason: ChamberReject::CyclesOverBudget {
                cycles: res.cycles,
                max: expect.max_cycles,
            },
        };
    }
    let out_len = res.out.len() as u32;
    if out_len > expect.max_out_bytes {
        return ChamberDecision::Reject {
            reason: ChamberReject::OutTooLarge {
                len: out_len,
                max: expect.max_out_bytes,
            },
        };
    }
    // Caps at exit must not exceed ceiling (stronger than ceiling = violation).
    if res.caps_at_exit > expect.required_caps_ceiling {
        return ChamberDecision::Reject {
            reason: ChamberReject::CapCeilingViolated {
                at_exit: res.caps_at_exit,
                ceiling: expect.required_caps_ceiling,
            },
        };
    }
    if !out_ok(&expect.out_predicate, &res.out) {
        return ChamberDecision::Reject {
            reason: ChamberReject::OutPredicateFailed,
        };
    }
    ChamberDecision::Ratified {
        artifact_digest: artifact_digest(res),
    }
}

/// Spec for the demo OK\\n program.
pub fn demo_ok_spec() -> RatifySpec {
    RatifySpec {
        allowed_exits: &[ExitReason::Halt],
        max_cycles: 64,
        max_out_bytes: 8,
        required_caps_ceiling: Cap::IoOutBounded,
        out_predicate: OutPred::ExactBytes(b"OK\n"),
    }
}

/// Spec for the sealed policy-gate PASS job (killer enclave workload).
///
/// Ceiling is `Compute` (not `None`): SoftISA refuses to step — including `Halt` —
/// without `Compute`, so a successful gate ends at `Compute` after dropping IO.
pub fn demo_policy_pass_spec() -> RatifySpec {
    RatifySpec {
        allowed_exits: &[ExitReason::Halt],
        max_cycles: 128,
        max_out_bytes: 8,
        required_caps_ceiling: Cap::Compute,
        out_predicate: OutPred::ExactBytes(b"PASS\n"),
    }
}

/// Negative twin: ratify only `FAIL\n` with the same ceilings.
pub fn demo_policy_fail_spec() -> RatifySpec {
    RatifySpec {
        allowed_exits: &[ExitReason::Halt],
        max_cycles: 128,
        max_out_bytes: 8,
        required_caps_ceiling: Cap::Compute,
        out_predicate: OutPred::ExactBytes(b"FAIL\n"),
    }
}

/// Spec for the sealed attested-reverse job (`BIL!` → Out `!LIB`).
pub fn demo_rev4_pass_spec() -> RatifySpec {
    RatifySpec {
        allowed_exits: &[ExitReason::Halt],
        max_cycles: 64,
        max_out_bytes: 8,
        required_caps_ceiling: Cap::Compute,
        out_predicate: OutPred::ExactBytes(b"!LIB"),
    }
}

/// Negative twin: ratify ExactBytes(`XXXX`) for the all-X sealed blob.
pub fn demo_rev4_fail_spec() -> RatifySpec {
    RatifySpec {
        allowed_exits: &[ExitReason::Halt],
        max_cycles: 64,
        max_out_bytes: 8,
        required_caps_ceiling: Cap::Compute,
        out_predicate: OutPred::ExactBytes(b"XXXX"),
    }
}

/// Spec for the sealed attested left-rotate job (`BIL1` → Out `IL1B`).
pub fn demo_rot4_pass_spec() -> RatifySpec {
    RatifySpec {
        allowed_exits: &[ExitReason::Halt],
        max_cycles: 64,
        max_out_bytes: 8,
        required_caps_ceiling: Cap::Compute,
        out_predicate: OutPred::ExactBytes(b"IL1B"),
    }
}

/// Negative twin: ratify ExactBytes(`XXXX`) for the all-X sealed blob.
pub fn demo_rot4_fail_spec() -> RatifySpec {
    RatifySpec {
        allowed_exits: &[ExitReason::Halt],
        max_cycles: 64,
        max_out_bytes: 8,
        required_caps_ceiling: Cap::Compute,
        out_predicate: OutPred::ExactBytes(b"XXXX"),
    }
}

/// Spec for the sealed wrapping-checksum job (`03 05 07 01` → Out `\x10`).
pub fn demo_sum4_pass_spec() -> RatifySpec {
    RatifySpec {
        allowed_exits: &[ExitReason::Halt],
        max_cycles: 256,
        max_out_bytes: 8,
        required_caps_ceiling: Cap::Compute,
        out_predicate: OutPred::ExactBytes(b"\x10"),
    }
}

/// Negative twin: ratify ExactBytes(`\x00`) for the all-zero sealed blob.
pub fn demo_sum4_fail_spec() -> RatifySpec {
    RatifySpec {
        allowed_exits: &[ExitReason::Halt],
        max_cycles: 256,
        max_out_bytes: 8,
        required_caps_ceiling: Cap::Compute,
        out_predicate: OutPred::ExactBytes(b"\x00"),
    }
}

/// Spec for the sealed 4-byte equality job (`AA BB CC DD` == `AA BB CC DD` → Out `\x01`).
pub fn demo_cmp4_pass_spec() -> RatifySpec {
    RatifySpec {
        allowed_exits: &[ExitReason::Halt],
        max_cycles: 256,
        max_out_bytes: 8,
        required_caps_ceiling: Cap::Compute,
        out_predicate: OutPred::ExactBytes(b"\x01"),
    }
}

/// Negative twin: ratify ExactBytes(`\x00`) for the mismatching sealed blob.
pub fn demo_cmp4_fail_spec() -> RatifySpec {
    RatifySpec {
        allowed_exits: &[ExitReason::Halt],
        max_cycles: 256,
        max_out_bytes: 8,
        required_caps_ceiling: Cap::Compute,
        out_predicate: OutPred::ExactBytes(b"\x00"),
    }
}

/// Spec for the sealed length-prefixed emit job (`N=3`, payload `41 42 43 00` → Out `ABC`).
pub fn demo_lenn_pass_spec() -> RatifySpec {
    RatifySpec {
        allowed_exits: &[ExitReason::Halt],
        max_cycles: 256,
        max_out_bytes: 8,
        required_caps_ceiling: Cap::Compute,
        out_predicate: OutPred::ExactBytes(b"ABC"),
    }
}

/// Negative twin: ratify ExactBytes(`AB`) for the `N=2` sealed blob.
pub fn demo_lenn_fail_spec() -> RatifySpec {
    RatifySpec {
        allowed_exits: &[ExitReason::Halt],
        max_cycles: 256,
        max_out_bytes: 8,
        required_caps_ceiling: Cap::Compute,
        out_predicate: OutPred::ExactBytes(b"\x41\x42"),
    }
}

/// Spec for the sealed nibble-pack job (hi `0A`, lo `0B` → Out `\xab`).
pub fn demo_pack2_pass_spec() -> RatifySpec {
    RatifySpec {
        allowed_exits: &[ExitReason::Halt],
        max_cycles: 256,
        max_out_bytes: 8,
        required_caps_ceiling: Cap::Compute,
        out_predicate: OutPred::ExactBytes(b"\xab"),
    }
}

/// Negative twin: ratify ExactBytes(`\xa0`) for the `lo = 0` sealed blob.
pub fn demo_pack2_fail_spec() -> RatifySpec {
    RatifySpec {
        allowed_exits: &[ExitReason::Halt],
        max_cycles: 256,
        max_out_bytes: 8,
        required_caps_ceiling: Cap::Compute,
        out_predicate: OutPred::ExactBytes(b"\xa0"),
    }
}
