//! Compile-time named registry of [`RatifySpec`] fixtures (PRI-01).
//!
//! Names: SoftISA (`policy`, ...), BilISA V1 (`bilisa_*`), `bilisa/2` ports (`bilisa2_*`).
//!
//! # Policy digest
//!
//! `policy_digest(name)` is SHA-256 over a stable binary encoding of the named
//! policy identity plus key constraints (not the full predicate payload):
//!
//! ```text
//! "BKPOL1\0" || name || NUL || max_cycles LE64 || max_out_bytes LE32
//! || required_caps_ceiling as u8
//! ```
//!
//! Digests bind the registry identity used at ratify time; they do **not**
//! replace `chamber_ratify` — callers still dispose then ratify with the spec.

use crate::bilisa::tensor::xl_tile_workload;
use crate::bilisa::workloads::v2_workload;
use crate::bilisa::{demo_addi42_spec, demo_dotpack_out_spec, demo_dotpack_spec, demo_pack8_spec};
use crate::chamber::{
    demo_cmp4_pass_spec, demo_lenn_pass_spec, demo_pack2_pass_spec, demo_policy_pass_spec,
    demo_rev4_pass_spec, demo_rot4_pass_spec, demo_sum4_pass_spec, RatifySpec,
};
use crate::digest::sha256;

/// Named policy entry: stable string id + [`RatifySpec`] + policy digest.
#[derive(Clone, Debug)]
pub struct PolicyEntry {
    pub name: &'static str,
    pub spec: RatifySpec,
    pub digest: [u8; 32],
}

/// Compile-time registry of sealed-job pass policies (SoftISA then BilISA).
pub struct PolicyStore;

const NAMES: &[&str] = &[
    "policy",
    "rev4",
    "rot4",
    "sum4",
    "cmp4",
    "lenN",
    "pack2",
    "bilisa_addi42",
    "bilisa_pack8",
    "bilisa_dotpack",
    "bilisa2_policy",
    "bilisa2_rev4",
    "bilisa2_rot4",
    "bilisa2_sum4",
    "bilisa2_cmp4",
    "bilisa2_lenN",
    "bilisa2_pack2",
    "bilisa2_xl_tile_small",
    "bilisa2_xl_tile_large",
    "bilisa2_dotpack",
];

fn spec_for(name: &str) -> Option<RatifySpec> {
    match name {
        "policy" => Some(demo_policy_pass_spec()),
        "rev4" => Some(demo_rev4_pass_spec()),
        "rot4" => Some(demo_rot4_pass_spec()),
        "sum4" => Some(demo_sum4_pass_spec()),
        "cmp4" => Some(demo_cmp4_pass_spec()),
        "lenN" => Some(demo_lenn_pass_spec()),
        "pack2" => Some(demo_pack2_pass_spec()),
        "bilisa_addi42" => Some(demo_addi42_spec()),
        "bilisa_pack8" => Some(demo_pack8_spec()),
        "bilisa_dotpack" => Some(demo_dotpack_spec()),
        "bilisa2_dotpack" => Some(demo_dotpack_out_spec()),
        // `tariff_id = 2` XL tile jobs: `Sha256Eq` over the honest `bil.out_buf` tile.
        n if n.starts_with("bilisa2_xl_") => xl_tile_workload(n).map(|w| w.spec_pass()),
        // `bilisa/2` ports: SoftISA-identical ExactBytes, own cycle ceiling.
        n if n.starts_with("bilisa2_") => v2_workload(n).map(|w| w.spec_pass()),
        _ => None,
    }
}

/// Encode named policy identity + key constraints for digesting.
pub fn encode_policy_identity(name: &str, spec: &RatifySpec) -> alloc::vec::Vec<u8> {
    let mut v = alloc::vec::Vec::with_capacity(8 + name.len() + 1 + 8 + 4 + 1);
    v.extend_from_slice(b"BKPOL1\0");
    v.extend_from_slice(name.as_bytes());
    v.push(0);
    v.extend_from_slice(&spec.max_cycles.to_le_bytes());
    v.extend_from_slice(&spec.max_out_bytes.to_le_bytes());
    v.push(spec.required_caps_ceiling.as_u8());
    v
}

/// SHA-256 policy digest for a named registry entry (`BKPOL1`, legacy).
pub fn policy_digest(name: &str, spec: &RatifySpec) -> [u8; 32] {
    sha256(&encode_policy_identity(name, spec))
}

/// `"BKPOL2\0"` — versioned policy encoding that binds `allowed_exits` and
/// `out_predicate` in addition to all `BKPOL1` fields.
pub const BKPOL2_MAGIC: [u8; 7] = *b"BKPOL2\0";

/// Encode canonical policy identity + full acceptance rule (`allowed_exits`, `out_predicate`).
pub fn encode_policy_identity_v2(name: &str, spec: &RatifySpec) -> alloc::vec::Vec<u8> {
    use crate::chamber::OutPred;
    use crate::isa::ExitReason;
    let mut v = alloc::vec::Vec::new();
    v.extend_from_slice(&BKPOL2_MAGIC);
    v.extend_from_slice(name.as_bytes());
    v.push(0);
    v.extend_from_slice(&spec.max_cycles.to_le_bytes());
    v.extend_from_slice(&spec.max_out_bytes.to_le_bytes());
    v.push(spec.required_caps_ceiling.as_u8());
    v.extend_from_slice(&(spec.allowed_exits.len() as u32).to_le_bytes());
    for e in spec.allowed_exits {
        match *e {
            ExitReason::Halt => {
                v.push(0);
                v.extend_from_slice(&0u16.to_le_bytes());
                v.extend_from_slice(&0u32.to_le_bytes());
            }
            ExitReason::BudgetExceeded => {
                v.push(1);
                v.extend_from_slice(&0u16.to_le_bytes());
                v.extend_from_slice(&0u32.to_le_bytes());
            }
            ExitReason::Fault(_) => {
                let (fk, fd) = crate::enclave::fault_encoding(*e);
                v.push(2);
                v.extend_from_slice(&fk.to_le_bytes());
                v.extend_from_slice(&fd.to_le_bytes());
            }
        }
    }
    match &spec.out_predicate {
        OutPred::Any => v.push(0),
        OutPred::LenLe(n) => {
            v.push(1);
            v.extend_from_slice(&n.to_le_bytes());
        }
        OutPred::ExactBytes(bytes) => {
            v.push(2);
            v.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
            v.extend_from_slice(bytes);
        }
        OutPred::Sha256Eq(hash) => {
            v.push(3);
            v.extend_from_slice(hash);
        }
    }
    v
}

/// SHA-256 versioned policy digest binding `allowed_exits` and `out_predicate`.
pub fn policy_digest_v2(name: &str, spec: &RatifySpec) -> [u8; 32] {
    sha256(&encode_policy_identity_v2(name, spec))
}

#[cfg(test)]
mod v2_tests {
    use super::*;
    use crate::chamber::OutPred;
    use crate::isa::ExitReason;

    #[test]
    fn bkpol2_binds_exits_and_out_predicate() {
        let base = demo_policy_pass_spec();
        let mut diff_pred = base.clone();
        diff_pred.out_predicate = OutPred::Any;
        let mut diff_exit = base.clone();
        diff_exit.allowed_exits = &[ExitReason::BudgetExceeded];

        assert_eq!(policy_digest("policy", &base), policy_digest("policy", &diff_pred));
        assert_eq!(policy_digest("policy", &base), policy_digest("policy", &diff_exit));
        assert_ne!(
            policy_digest_v2("policy", &base),
            policy_digest_v2("policy", &diff_pred)
        );
        assert_ne!(
            policy_digest_v2("policy", &base),
            policy_digest_v2("policy", &diff_exit)
        );
    }
}

impl PolicyStore {
    /// All registered policy names (stable order).
    pub fn names() -> &'static [&'static str] {
        NAMES
    }

    /// Lookup by name; returns spec + digest, or `None` if unknown.
    pub fn lookup(name: &str) -> Option<PolicyEntry> {
        let name_static = *NAMES.iter().find(|n| **n == name)?;
        let spec = spec_for(name_static)?;
        let digest = policy_digest(name_static, &spec);
        Some(PolicyEntry {
            name: name_static,
            spec,
            digest,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chamber::demo_policy_pass_spec;

    #[test]
    fn lookup_known_policies() {
        for name in [
            "policy",
            "rev4",
            "rot4",
            "sum4",
            "cmp4",
            "lenN",
            "pack2",
            "bilisa_addi42",
            "bilisa_pack8",
            "bilisa_dotpack",
            "bilisa2_policy",
            "bilisa2_rev4",
            "bilisa2_rot4",
            "bilisa2_sum4",
            "bilisa2_cmp4",
            "bilisa2_lenN",
            "bilisa2_pack2",
            "bilisa2_xl_tile_small",
            "bilisa2_xl_tile_large",
        ] {
            let e = PolicyStore::lookup(name).expect(name);
            assert_eq!(e.name, name);
            assert_eq!(e.digest, policy_digest(name, &e.spec));
        }
        assert!(PolicyStore::lookup("nope").is_none());
    }

    #[test]
    fn policy_digest_stable_for_policy() {
        let spec = demo_policy_pass_spec();
        let a = policy_digest("policy", &spec);
        let b = PolicyStore::lookup("policy").unwrap().digest;
        assert_eq!(a, b);
        // Distinct names with identical ceilings still differ by identity.
        let rev = PolicyStore::lookup("rev4").unwrap();
        assert_ne!(a, rev.digest);
    }

    #[test]
    fn names_cover_registry() {
        assert_eq!(
            PolicyStore::names(),
            &[
                "policy",
                "rev4",
                "rot4",
                "sum4",
                "cmp4",
                "lenN",
                "pack2",
                "bilisa_addi42",
                "bilisa_pack8",
                "bilisa_dotpack",
                "bilisa2_policy",
                "bilisa2_rev4",
                "bilisa2_rot4",
                "bilisa2_sum4",
                "bilisa2_cmp4",
                "bilisa2_lenN",
                "bilisa2_pack2",
                "bilisa2_xl_tile_small",
                "bilisa2_xl_tile_large",
                "bilisa2_dotpack",
            ]
        );
    }
}
