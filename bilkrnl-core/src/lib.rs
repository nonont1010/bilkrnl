//! bilkrnl-core: capability ratchet, soft ISA, enclave lifecycle, blast chamber.
//!
//! `no_std` + `alloc` so the same contracts run in the UEFI kernel and host tests.

#![cfg_attr(not(feature = "std"), no_std)]

extern crate alloc;

pub mod attestation;
pub mod bilisa;
pub mod budget;
pub mod cap;
pub mod chamber;
pub mod digest;
pub mod enclave;
pub mod image;
pub mod isa;
pub mod job;
pub mod policy_store;
mod wipe;

pub use attestation::{
    hmac_sha256, AttestationDecision, AttestationLog, AttestationQuote, AttestationRecord,
    CAPACITY as ATTESTATION_LOG_CAPACITY, QUOTE_MAGIC,
};
pub use budget::ResourceBudget;
pub use cap::{Cap, CapError, CapPoset};
pub use chamber::{
    chamber_ratify, demo_cmp4_fail_spec, demo_cmp4_pass_spec, demo_lenn_fail_spec,
    demo_lenn_pass_spec, demo_ok_spec, demo_pack2_fail_spec, demo_pack2_pass_spec,
    demo_policy_fail_spec, demo_policy_pass_spec, demo_rev4_fail_spec, demo_rev4_pass_spec,
    demo_rot4_fail_spec, demo_rot4_pass_spec, demo_sum4_fail_spec, demo_sum4_pass_spec,
    ChamberDecision, ChamberReject, OutPred, RatifySpec,
};
pub use enclave::{
    enclave_dispose, enclave_load, enclave_run, blast, DisposeError, EnclaveId, EnclaveSlot,
    LoadError, RunError,
};
pub use image::{BytecodeImage, ImageError, IMAGE_MAGIC};
pub use bilisa::image::{
    raw_code_slice, BilIsaImage, BilIsaImageError, BILISA_HEADER_LEN, BILISA_IMAGE_MAGIC,
};
pub use bilisa::slot::{
    bil_blast, bil_blast_with_tariff, BilBlastError, BilIsaEnclaveSlot, BilLoadError, BilResidue,
};
pub use bilisa::bilisa64::{
    bilisa64_artifact_bytes, bilisa64_artifact_digest, fixture_rv64_smoke, BilVm64,
    PATH_TAG_V64 as BILISA_PATH_TAG_V64,
};
pub use bilisa::{
    fixture_addi42_ebreak, fixture_dotpack_ebreak, fixture_pack8_ebreak, BilTariff, BilVm,
    PATH_TAG as BILISA_PATH_TAG, PATH_TAG_V2 as BILISA_PATH_TAG_V2,
};
pub use isa::{EnclaveResult, ExitReason, FaultKind, Vm, PAGE_SIZE};
pub use job::{job_by_name, job_list, JobHandle};
pub use policy_store::{policy_digest, PolicyEntry, PolicyStore};
