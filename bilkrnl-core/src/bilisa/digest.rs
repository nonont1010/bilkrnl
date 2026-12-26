//! `BKART2` artifact framing for path `bilisa/2` only (`docs/isa/bilisa-rv32i.md` §8.1).
//!
//! SoftISA and V1 BilISA keep [`crate::enclave::artifact_digest`] (no prefix); nothing here
//! changes them. `bilisa/2` jobs hash path-local BKART2 bytes instead, binding `isa_id`,
//! `isa_version`, `tariff_id` and the fault kind into the attested digest.

use alloc::vec::Vec;

use super::BilTariff;
use crate::chamber::{chamber_ratify, ChamberDecision, RatifySpec};
use crate::digest::sha256;
use crate::isa::{EnclaveResult, ExitReason, FaultKind};

/// `"BKART2\0"`.
pub const BKART2_MAGIC: [u8; 7] = *b"BKART2\0";
/// BilISA (SoftISA would be `1`).
pub const ISA_ID_BILISA: u32 = 2;
/// `bilisa/2`.
pub const ISA_VERSION_V2: u16 = 2;
/// Flat 1 cycle / instruction (including XL ops). A different tariff needs a different id.
pub const TARIFF_ID_FLAT1: u16 = 1;
/// XL pulse profile (3A M3): flat base cycle + closed-form XL_SYS tile surcharge.
pub const TARIFF_ID_XL_PULSE: u16 = 2;
/// **DRAFT / UNSEALED** XL_SYS systolic draft profile (superset of `tariff_id = 2`; see
/// `docs/isa/xl-sys.md` "DRAFT"). `0xD...` ids are reserved for unsealed profiles: never sealed,
/// never golden-pinned by a `v2_*` fixture, free to change without a version bump.
pub const TARIFF_ID_XL_DRAFT: u16 = 0xD002;
/// Bytes before `out`: magic 7 + isa_id 4 + isa_version 2 + tariff_id 2 + fault_kind 2
/// + exit_tag 1 + cycles 8 + out_len 4.
pub const BKART2_HEADER_LEN: usize = 30;

/// Stable `fault_kind_u16` map (additive only). Payloads are not bound.
pub fn fault_kind_code(kind: FaultKind) -> u16 {
    match kind {
        FaultKind::IllegalOpcode(_) => 1,
        FaultKind::PcOob => 2,
        FaultKind::MemOob => 3,
        FaultKind::HostEscapeAttempt(_) => 4,
        FaultKind::MissingCap => 5,
        FaultKind::OutOverflow => 6,
        FaultKind::EnvCall => 7,
        FaultKind::IllegalInsn(_) => 8,
    }
}

/// `0` for Halt / BudgetExceeded; otherwise [`fault_kind_code`].
pub fn exit_fault_code(exit: ExitReason) -> u16 {
    match exit {
        ExitReason::Halt | ExitReason::BudgetExceeded => 0,
        ExitReason::Fault(k) => fault_kind_code(k),
    }
}

/// BKART2 bytes for a `bilisa/2` result:
///
/// ```text
/// "BKART2\0" ‖ isa_id_u32_le ‖ isa_version_u16_le ‖ tariff_id_u16_le ‖ fault_kind_u16_le
///   ‖ exit_tag_u8 ‖ cycles_u64_le ‖ out_len_u32_le ‖ out ‖ code_digest ‖ out_digest
/// ```
pub fn bilisa_artifact_bytes(result: &EnclaveResult) -> Vec<u8> {
    bilisa_artifact_bytes_tariff(result, BilTariff::Flat1)
}

/// [`bilisa_artifact_bytes`] with an explicit `tariff_id` (`tariff_id = 2` jobs).
pub fn bilisa_artifact_bytes_tariff(result: &EnclaveResult, tariff: BilTariff) -> Vec<u8> {
    let tag: u8 = match result.exit {
        ExitReason::Halt => 0,
        ExitReason::BudgetExceeded => 1,
        ExitReason::Fault(_) => 2,
    };
    let mut v = Vec::with_capacity(BKART2_HEADER_LEN + result.out.len() + 64);
    v.extend_from_slice(&BKART2_MAGIC);
    v.extend_from_slice(&ISA_ID_BILISA.to_le_bytes());
    v.extend_from_slice(&ISA_VERSION_V2.to_le_bytes());
    v.extend_from_slice(&tariff.id().to_le_bytes());
    v.extend_from_slice(&exit_fault_code(result.exit).to_le_bytes());
    v.push(tag);
    v.extend_from_slice(&result.cycles.to_le_bytes());
    v.extend_from_slice(&(result.out.len() as u32).to_le_bytes());
    v.extend_from_slice(&result.out);
    v.extend_from_slice(&result.code_digest);
    v.extend_from_slice(&result.out_digest);
    v
}

pub fn bilisa_artifact_digest(result: &EnclaveResult) -> [u8; 32] {
    bilisa_artifact_digest_tariff(result, BilTariff::Flat1)
}

pub fn bilisa_artifact_digest_tariff(result: &EnclaveResult, tariff: BilTariff) -> [u8; 32] {
    sha256(&bilisa_artifact_bytes_tariff(result, tariff))
}

/// `chamber_ratify` policy checks, with the ratified artifact digest replaced by BKART2.
///
/// Reject paths are identical to [`chamber_ratify`]. V1 BilISA and SoftISA jobs keep calling
/// `chamber_ratify` directly.
pub fn bilisa_ratify(result: &EnclaveResult, spec: &RatifySpec) -> ChamberDecision {
    bilisa_ratify_tariff(result, spec, BilTariff::Flat1)
}

/// [`bilisa_ratify`] for a job sealed under `tariff` (BKART2 binds its `tariff_id`).
pub fn bilisa_ratify_tariff(
    result: &EnclaveResult,
    spec: &RatifySpec,
    tariff: BilTariff,
) -> ChamberDecision {
    match chamber_ratify(result, spec) {
        ChamberDecision::Ratified { .. } => ChamberDecision::Ratified {
            artifact_digest: bilisa_artifact_digest_tariff(result, tariff),
        },
        reject @ ChamberDecision::Reject { .. } => reject,
    }
}

/// `"BKART3\0"` — additive BilISA artifact envelope that also binds `fault_detail_u32`
/// (e.g. `IllegalInsn(word)`, `IllegalOpcode(op)`, `HostEscapeAttempt(op)`).
/// Existing `BKART2` framing and pinned goldens remain unchanged.
pub const BKART3_MAGIC: [u8; 7] = *b"BKART3\0";
pub const ISA_VERSION_V3: u16 = 3;
/// Bytes before `out`: magic 7 + isa_id 4 + isa_version 2 + tariff_id 2 + fault_kind 2
/// + fault_detail 4 + exit_tag 1 + cycles 8 + out_len 4.
pub const BKART3_HEADER_LEN: usize = 34;

/// BKART3 bytes for a BilISA result (binds fault payloads in addition to BKART2 fields).
pub fn bilisa_artifact_bytes_v3(result: &EnclaveResult, tariff: BilTariff) -> Vec<u8> {
    let tag: u8 = match result.exit {
        ExitReason::Halt => 0,
        ExitReason::BudgetExceeded => 1,
        ExitReason::Fault(_) => 2,
    };
    let (fk, fd) = crate::enclave::fault_encoding(result.exit);
    let mut v = Vec::with_capacity(BKART3_HEADER_LEN + result.out.len() + 64);
    v.extend_from_slice(&BKART3_MAGIC);
    v.extend_from_slice(&ISA_ID_BILISA.to_le_bytes());
    v.extend_from_slice(&ISA_VERSION_V3.to_le_bytes());
    v.extend_from_slice(&tariff.id().to_le_bytes());
    v.extend_from_slice(&fk.to_le_bytes());
    v.extend_from_slice(&fd.to_le_bytes());
    v.push(tag);
    v.extend_from_slice(&result.cycles.to_le_bytes());
    v.extend_from_slice(&(result.out.len() as u32).to_le_bytes());
    v.extend_from_slice(&result.out);
    v.extend_from_slice(&result.code_digest);
    v.extend_from_slice(&result.out_digest);
    v
}

pub fn bilisa_artifact_digest_v3(result: &EnclaveResult, tariff: BilTariff) -> [u8; 32] {
    sha256(&bilisa_artifact_bytes_v3(result, tariff))
}

/// `chamber_ratify` policy checks, returning a `BKART3` artifact digest.
pub fn bilisa_ratify_v3(
    result: &EnclaveResult,
    spec: &RatifySpec,
    tariff: BilTariff,
) -> ChamberDecision {
    match chamber_ratify(result, spec) {
        ChamberDecision::Ratified { .. } => ChamberDecision::Ratified {
            artifact_digest: bilisa_artifact_digest_v3(result, tariff),
        },
        reject @ ChamberDecision::Reject { .. } => reject,
    }
}

#[cfg(test)]
mod v3_tests {
    use super::*;

    #[test]
    fn bkart3_binds_fault_payload() {
        let mk = |w: u32| EnclaveResult {
            exit: ExitReason::Fault(FaultKind::IllegalInsn(w)),
            out: alloc::vec![],
            cycles: 1,
            mem_high_water: 0,
            caps_at_exit: crate::cap::Cap::Compute,
            code_digest: [0x11; 32],
            out_digest: [0x22; 32],
        };
        let r1 = mk(0x0000_000b);
        let r2 = mk(0xdead_beef);
        assert_eq!(bilisa_artifact_digest(&r1), bilisa_artifact_digest(&r2));
        assert_ne!(
            bilisa_artifact_digest_v3(&r1, BilTariff::Flat1),
            bilisa_artifact_digest_v3(&r2, BilTariff::Flat1)
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cap::Cap;
    use crate::chamber::{ChamberReject, OutPred};
    use crate::enclave::{artifact_bytes, artifact_digest};

    fn sample(exit: ExitReason, out: &[u8]) -> EnclaveResult {
        EnclaveResult {
            exit,
            out: out.to_vec(),
            cycles: 0x0102_0304_0506_0708,
            mem_high_water: 1,
            code_digest: [0xc0; 32],
            out_digest: sha256(out),
            caps_at_exit: Cap::Compute,
        }
    }

    fn spec(pred: OutPred) -> RatifySpec {
        RatifySpec {
            allowed_exits: &[ExitReason::Halt],
            max_cycles: u64::MAX,
            max_out_bytes: 8,
            required_caps_ceiling: Cap::Compute,
            out_predicate: pred,
        }
    }

    #[test]
    fn stable_prefix_and_field_widths() {
        let r = sample(ExitReason::Halt, b"hi");
        let b = bilisa_artifact_bytes(&r);
        assert_eq!(b.len(), 94 + 2);
        assert_eq!(&b[0..7], b"BKART2\0");
        assert_eq!(&b[0..7], &[0x42, 0x4b, 0x41, 0x52, 0x54, 0x32, 0x00]);
        assert_eq!(&b[7..11], &2u32.to_le_bytes()); // isa_id
        assert_eq!(&b[11..13], &2u16.to_le_bytes()); // isa_version
        assert_eq!(&b[13..15], &1u16.to_le_bytes()); // tariff_id
        assert_eq!(&b[15..17], &0u16.to_le_bytes()); // fault_kind (Halt)
        assert_eq!(b[17], 0); // exit_tag
        assert_eq!(&b[18..26], &0x0102_0304_0506_0708u64.to_le_bytes()); // cycles
        assert_eq!(&b[26..30], &2u32.to_le_bytes()); // out_len
        assert_eq!(&b[30..32], b"hi");
        assert_eq!(&b[32..64], &[0xc0; 32]); // code_digest
        assert_eq!(&b[64..96], &sha256(b"hi")); // out_digest
        assert_eq!(BKART2_HEADER_LEN, 30);
    }

    #[test]
    fn tariff2_binds_tariff_id_and_nothing_else_changes() {
        let r = sample(ExitReason::Halt, b"hi");
        let b1 = bilisa_artifact_bytes(&r);
        let b2 = bilisa_artifact_bytes_tariff(&r, BilTariff::XlPulse);
        assert_eq!(b1, bilisa_artifact_bytes_tariff(&r, BilTariff::Flat1));
        assert_eq!(&b2[13..15], &[2, 0]); // tariff_id = 2 (LE)
        // Every other byte is identical.
        for i in 0..b1.len() {
            if !(13..15).contains(&i) {
                assert_eq!(b1[i], b2[i], "byte {i}");
            }
        }
        assert_ne!(bilisa_artifact_digest(&r), bilisa_artifact_digest_tariff(&r, BilTariff::XlPulse));
        let ok = spec(OutPred::ExactBytes(b"hi"));
        assert_eq!(
            bilisa_ratify_tariff(&r, &ok, BilTariff::XlPulse),
            ChamberDecision::Ratified {
                artifact_digest: bilisa_artifact_digest_tariff(&r, BilTariff::XlPulse)
            }
        );
        assert_eq!(
            bilisa_ratify(&r, &ok),
            bilisa_ratify_tariff(&r, &ok, BilTariff::Flat1)
        );
        let no = spec(OutPred::ExactBytes(b"no"));
        assert!(matches!(
            bilisa_ratify_tariff(&r, &no, BilTariff::XlPulse),
            ChamberDecision::Reject { .. }
        ));
    }

    #[test]
    fn exit_tag_and_fault_kind_map() {
        let cases: [(ExitReason, u8, u16); 10] = [
            (ExitReason::Halt, 0, 0),
            (ExitReason::BudgetExceeded, 1, 0),
            (ExitReason::Fault(FaultKind::IllegalOpcode(9)), 2, 1),
            (ExitReason::Fault(FaultKind::PcOob), 2, 2),
            (ExitReason::Fault(FaultKind::MemOob), 2, 3),
            (ExitReason::Fault(FaultKind::HostEscapeAttempt(0xe0)), 2, 4),
            (ExitReason::Fault(FaultKind::MissingCap), 2, 5),
            (ExitReason::Fault(FaultKind::OutOverflow), 2, 6),
            (ExitReason::Fault(FaultKind::EnvCall), 2, 7),
            (ExitReason::Fault(FaultKind::IllegalInsn(0xdead_beef)), 2, 8),
        ];
        for (exit, tag, code) in cases {
            let b = bilisa_artifact_bytes(&sample(exit, b""));
            assert_eq!(b[17], tag, "{exit:?}");
            assert_eq!(&b[15..17], &code.to_le_bytes(), "{exit:?}");
        }
    }

    #[test]
    fn distinct_faults_give_distinct_digests() {
        let a = bilisa_artifact_digest(&sample(ExitReason::Fault(FaultKind::EnvCall), b""));
        let b = bilisa_artifact_digest(&sample(ExitReason::Fault(FaultKind::MissingCap), b""));
        assert_ne!(a, b);
    }

    #[test]
    fn differs_from_legacy_framing_and_legacy_is_untouched() {
        let r = sample(ExitReason::Halt, b"hi");
        assert_ne!(bilisa_artifact_digest(&r), artifact_digest(&r));
        // Legacy layout (no prefix): exit_tag ‖ cycles ‖ out_len ‖ out ‖ code ‖ out_digest.
        let legacy = artifact_bytes(&r);
        assert_eq!(legacy.len(), 1 + 8 + 4 + 2 + 64);
        assert_eq!(legacy[0], 0);
        assert!(!legacy.starts_with(b"BKART2"));
    }

    #[test]
    fn bilisa_ratify_swaps_digest_only_on_ratify() {
        let r = sample(ExitReason::Halt, b"hi");
        let ok = spec(OutPred::ExactBytes(b"hi"));
        assert_eq!(
            bilisa_ratify(&r, &ok),
            ChamberDecision::Ratified {
                artifact_digest: bilisa_artifact_digest(&r)
            }
        );
        // The V1/SoftISA helper is unchanged and returns the legacy digest.
        assert_eq!(
            chamber_ratify(&r, &ok),
            ChamberDecision::Ratified {
                artifact_digest: artifact_digest(&r)
            }
        );
        let no = spec(OutPred::ExactBytes(b"no"));
        assert_eq!(
            bilisa_ratify(&r, &no),
            ChamberDecision::Reject {
                reason: ChamberReject::OutPredicateFailed
            }
        );
    }
}
