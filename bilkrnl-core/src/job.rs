//! Stable job handles: id/name ↔ image (code) digest for monitor listing (PRI-03).
//!
//! Handles name sealed fixtures; running a job still goes through
//! dispose→[`crate::chamber::chamber_ratify`] — never a trust bypass.

use crate::bilisa::tensor::{Twin, XL_TILE_WORKLOADS};
use crate::bilisa::workloads::V2_WORKLOADS;
use crate::bilisa::{fixture_addi42_ebreak, fixture_dotpack_ebreak, fixture_dotpack_out_ebreak, fixture_pack8_ebreak};
use crate::digest::sha256;
use crate::isa::{
    fixture_cmp4_pass_program, fixture_lenn_pass_program, fixture_pack2_pass_program,
    fixture_policy_pass_program, fixture_rev4_pass_program, fixture_rot4_pass_program,
    fixture_sum4_pass_program,
};

/// Named handle for a registered sealed job image.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct JobHandle {
    pub id: u32,
    pub name: &'static str,
    /// SHA-256 of the fixture bytecode (same as enclave `code_digest`).
    pub image_digest: [u8; 32],
}

fn digest_of_code(code: &[u8]) -> [u8; 32] {
    sha256(code)
}

/// Registered L1 jobs in stable id order (SoftISA, BilISA V1, `bilisa/2` ports, then the
/// `tariff_id = 2` XL tile jobs).
pub fn job_list() -> [JobHandle; 20] {
    let (_, policy) = fixture_policy_pass_program();
    let (_, rev4) = fixture_rev4_pass_program();
    let (_, rot4) = fixture_rot4_pass_program();
    let (_, sum4) = fixture_sum4_pass_program();
    let (_, cmp4) = fixture_cmp4_pass_program();
    let (_, lenn) = fixture_lenn_pass_program();
    let (_, pack2) = fixture_pack2_pass_program();
    let (_, bilisa_addi42) = fixture_addi42_ebreak();
    let (_, bilisa_pack8) = fixture_pack8_ebreak();
    let (_, bilisa_dotpack) = fixture_dotpack_ebreak();
    let base: [JobHandle; 10] = [
        JobHandle {
            id: 0,
            name: "policy",
            image_digest: digest_of_code(&policy),
        },
        JobHandle {
            id: 1,
            name: "rev4",
            image_digest: digest_of_code(&rev4),
        },
        JobHandle {
            id: 2,
            name: "rot4",
            image_digest: digest_of_code(&rot4),
        },
        JobHandle {
            id: 3,
            name: "sum4",
            image_digest: digest_of_code(&sum4),
        },
        JobHandle {
            id: 4,
            name: "cmp4",
            image_digest: digest_of_code(&cmp4),
        },
        JobHandle {
            id: 5,
            name: "lenN",
            image_digest: digest_of_code(&lenn),
        },
        JobHandle {
            id: 6,
            name: "pack2",
            image_digest: digest_of_code(&pack2),
        },
        JobHandle {
            id: 7,
            name: "bilisa_addi42",
            image_digest: digest_of_code(&bilisa_addi42),
        },
        JobHandle {
            id: 8,
            name: "bilisa_pack8",
            image_digest: digest_of_code(&bilisa_pack8),
        },
        JobHandle {
            id: 9,
            name: "bilisa_dotpack",
            image_digest: digest_of_code(&bilisa_dotpack),
        },
    ];
    let mut jobs = [base[0]; 20];
    jobs[..10].copy_from_slice(&base);
    // ids 10..17: `bilisa/2` workload ports, same order as `V2_WORKLOADS`.
    for (i, w) in V2_WORKLOADS.iter().enumerate() {
        let (_, code) = (w.pass)();
        jobs[10 + i] = JobHandle {
            id: (10 + i) as u32,
            name: w.job,
            image_digest: digest_of_code(&code),
        };
    }
    // ids 17..19: `bilisa/2` `tariff_id = 2` XL tile jobs (pass twins), `XL_TILE_WORKLOADS` order.
    for (i, w) in XL_TILE_WORKLOADS.iter().enumerate() {
        let (_, code) = w.image(Twin::Pass);
        jobs[17 + i] = JobHandle {
            id: (17 + i) as u32,
            name: w.job,
            image_digest: digest_of_code(&code),
        };
    }
    // id 19: `bilisa_dotpack` with its results emitted.
    let (_, code) = fixture_dotpack_out_ebreak();
    jobs[19] = JobHandle {
        id: 19,
        name: "bilisa2_dotpack",
        image_digest: digest_of_code(&code),
    };
    jobs
}

/// Lookup a job by name.
pub fn job_by_name(name: &str) -> Option<JobHandle> {
    job_list().into_iter().find(|j| j.name == name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::policy_store::PolicyStore;

    #[test]
    fn list_has_twenty_named_jobs() {
        let jobs = job_list();
        assert_eq!(jobs.len(), 20);
        assert_eq!(jobs[19].name, "bilisa2_dotpack");
        assert_eq!(jobs[0].name, "policy");
        assert_eq!(jobs[1].name, "rev4");
        assert_eq!(jobs[2].name, "rot4");
        assert_eq!(jobs[3].name, "sum4");
        assert_eq!(jobs[4].name, "cmp4");
        assert_eq!(jobs[5].name, "lenN");
        assert_eq!(jobs[6].name, "pack2");
        assert_eq!(jobs[7].name, "bilisa_addi42");
        assert_eq!(jobs[8].name, "bilisa_pack8");
        assert_eq!(jobs[9].name, "bilisa_dotpack");
        let v2 = [
            "bilisa2_policy",
            "bilisa2_rev4",
            "bilisa2_rot4",
            "bilisa2_sum4",
            "bilisa2_cmp4",
            "bilisa2_lenN",
            "bilisa2_pack2",
        ];
        for (i, n) in v2.iter().enumerate() {
            assert_eq!(jobs[10 + i].name, *n);
        }
        assert_eq!(jobs[17].name, "bilisa2_xl_tile_small");
        assert_eq!(jobs[18].name, "bilisa2_xl_tile_large");
        for (i, j) in jobs.iter().enumerate() {
            assert_eq!(j.id, i as u32);
            assert_ne!(j.image_digest, [0u8; 32]);
        }
    }

    #[test]
    fn names_align_with_policy_store() {
        for j in job_list() {
            assert!(
                PolicyStore::lookup(j.name).is_some(),
                "job {} missing policy",
                j.name
            );
        }
        assert!(job_by_name("policy").is_some());
        assert!(job_by_name("missing").is_none());
    }

    #[test]
    fn digests_distinct() {
        let jobs = job_list();
        for i in 0..jobs.len() {
            for k in (i + 1)..jobs.len() {
                assert_ne!(jobs[i].image_digest, jobs[k].image_digest);
            }
        }
    }
}
