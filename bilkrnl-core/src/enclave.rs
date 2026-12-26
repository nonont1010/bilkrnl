//! Enclave load / run / dispose — single-flight V1.

use alloc::vec::Vec;

use crate::digest::sha256;
use crate::image::{BytecodeImage, ImageError};
use crate::isa::{EnclaveResult, Vm};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct EnclaveId(pub u64);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LoadError {
    Image(ImageError),
    Busy(EnclaveId),
    VmInit,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RunError {
    NotFound(EnclaveId),
    Disposed(EnclaveId),
    AlreadyRan(EnclaveId),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DisposeError {
    NotFound(EnclaveId),
}

enum Phase {
    Loaded(Vm),
    Ran(Vm),
    Disposed { zero_probe: Vec<u8> },
}

/// Single-enclave slot (V1 concurrency model).
pub struct EnclaveSlot {
    next_id: u64,
    active: Option<(EnclaveId, Phase)>,
}

impl Default for EnclaveSlot {
    fn default() -> Self {
        Self::new()
    }
}

impl EnclaveSlot {
    pub fn new() -> Self {
        Self {
            next_id: 1,
            active: None,
        }
    }

    pub fn load(&mut self, img: BytecodeImage) -> Result<EnclaveId, LoadError> {
        if let Some((id, phase)) = &self.active {
            if !matches!(phase, Phase::Disposed { .. }) {
                return Err(LoadError::Busy(*id));
            }
        }
        let vm = Vm::new(&img.code, img.entry, img.budget, img.initial_caps)
            .map_err(|_| LoadError::VmInit)?;
        let id = EnclaveId(self.next_id);
        self.next_id += 1;
        self.active = Some((id, Phase::Loaded(vm)));
        Ok(id)
    }

    pub fn load_bytes(&mut self, bytes: &[u8]) -> Result<EnclaveId, LoadError> {
        let img = BytecodeImage::decode(bytes).map_err(LoadError::Image)?;
        self.load(img)
    }

    pub fn run(&mut self, id: EnclaveId) -> Result<EnclaveResult, RunError> {
        {
            let (slot_id, phase) = self.active.as_ref().ok_or(RunError::NotFound(id))?;
            if *slot_id != id {
                return Err(RunError::NotFound(id));
            }
            match phase {
                Phase::Disposed { .. } => return Err(RunError::Disposed(id)),
                Phase::Ran(_) => return Err(RunError::AlreadyRan(id)),
                Phase::Loaded(_) => {}
            }
        }
        let (_, phase) = self.active.take().unwrap();
        let mut vm = match phase {
            Phase::Loaded(vm) => vm,
            _ => unreachable!(),
        };
        let result = vm.run();
        // Keep the live VM: dispose must zeroize the real state, not a copy.
        self.active = Some((id, Phase::Ran(vm)));
        Ok(result)
    }

    pub fn dispose(&mut self, id: EnclaveId) -> Result<(), DisposeError> {
        let (slot_id, phase) = self.active.as_mut().ok_or(DisposeError::NotFound(id))?;
        if *slot_id != id {
            return Err(DisposeError::NotFound(id));
        }
        match phase {
            Phase::Disposed { .. } => Ok(()), // idempotent
            Phase::Loaded(vm) | Phase::Ran(vm) => {
                vm.zeroize();
                let zero_probe = vm.mem.clone();
                *phase = Phase::Disposed { zero_probe };
                Ok(())
            }
        }
    }

    /// Probe disposed memory (integration/zeroization tests).
    pub fn disposed_mem(&self, id: EnclaveId) -> Option<&[u8]> {
        match &self.active {
            Some((sid, Phase::Disposed { zero_probe })) if *sid == id => {
                Some(zero_probe.as_slice())
            }
            _ => None,
        }
    }

    pub fn clear_disposed(&mut self) {
        if matches!(self.active, Some((_, Phase::Disposed { .. }))) {
            self.active = None;
        }
    }
}

pub fn enclave_load(slot: &mut EnclaveSlot, img: BytecodeImage) -> Result<EnclaveId, LoadError> {
    slot.load(img)
}

pub fn enclave_run(slot: &mut EnclaveSlot, id: EnclaveId) -> Result<EnclaveResult, RunError> {
    slot.run(id)
}

pub fn enclave_dispose(slot: &mut EnclaveSlot, id: EnclaveId) -> Result<(), DisposeError> {
    slot.dispose(id)
}

/// One-shot blast pipeline: load → run → dispose → return result (caller ratifies).
pub fn blast(slot: &mut EnclaveSlot, img: BytecodeImage) -> Result<EnclaveResult, BlastError> {
    let id = slot.load(img).map_err(BlastError::Load)?;
    let result = slot.run(id).map_err(BlastError::Run)?;
    slot.dispose(id).map_err(BlastError::Dispose)?;
    Ok(result)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BlastError {
    Load(LoadError),
    Run(RunError),
    Dispose(DisposeError),
}

/// Artifact digest over exit tag + out bytes + digests (stable ratification input).
pub fn artifact_bytes(result: &EnclaveResult) -> Vec<u8> {
    let mut v = Vec::new();
    let tag: u8 = match result.exit {
        crate::isa::ExitReason::Halt => 0,
        crate::isa::ExitReason::BudgetExceeded => 1,
        crate::isa::ExitReason::Fault(_) => 2,
    };
    v.push(tag);
    v.extend_from_slice(&result.cycles.to_le_bytes());
    v.extend_from_slice(&(result.out.len() as u32).to_le_bytes());
    v.extend_from_slice(&result.out);
    v.extend_from_slice(&result.code_digest);
    v.extend_from_slice(&result.out_digest);
    v
}

pub fn artifact_digest(result: &EnclaveResult) -> [u8; 32] {
    sha256(&artifact_bytes(result))
}

/// `"BKART1V2\0"` — versioned SoftISA/V1 envelope binding `isa_id`, `isa_version`,
/// `fault_kind`, and `fault_detail` payload (legacy `artifact_digest` stays unchanged).
pub const BKART1V2_MAGIC: [u8; 9] = *b"BKART1V2\0";
pub const ISA_ID_SOFTISA: u32 = 1;
pub const ISA_VERSION_SOFTISA_V2: u16 = 2;

/// Stable `(fault_kind_u16, fault_detail_u32)` encoding; payloads are bound (no collapse).
pub fn fault_encoding(exit: crate::isa::ExitReason) -> (u16, u32) {
    use crate::isa::{ExitReason, FaultKind};
    match exit {
        ExitReason::Halt | ExitReason::BudgetExceeded => (0, 0),
        ExitReason::Fault(k) => match k {
            FaultKind::IllegalOpcode(op) => (1, op as u32),
            FaultKind::PcOob => (2, 0),
            FaultKind::MemOob => (3, 0),
            FaultKind::HostEscapeAttempt(op) => (4, op as u32),
            FaultKind::MissingCap => (5, 0),
            FaultKind::OutOverflow => (6, 0),
            FaultKind::EnvCall => (7, 0),
            FaultKind::IllegalInsn(word) => (8, word),
        },
    }
}

/// Versioned SoftISA/V1 artifact bytes:
/// `"BKART1V2\0" || isa_id(4 LE) || isa_version(2 LE) || fault_kind(2 LE) || fault_detail(4 LE)
///   || exit_tag(1) || cycles(8 LE) || out_len(4 LE) || out || code_digest(32) || out_digest(32)`
pub fn artifact_bytes_v2(result: &EnclaveResult) -> Vec<u8> {
    let mut v = Vec::with_capacity(9 + 4 + 2 + 2 + 4 + 1 + 8 + 4 + result.out.len() + 64);
    let tag: u8 = match result.exit {
        crate::isa::ExitReason::Halt => 0,
        crate::isa::ExitReason::BudgetExceeded => 1,
        crate::isa::ExitReason::Fault(_) => 2,
    };
    let (fk, fd) = fault_encoding(result.exit);
    v.extend_from_slice(&BKART1V2_MAGIC);
    v.extend_from_slice(&ISA_ID_SOFTISA.to_le_bytes());
    v.extend_from_slice(&ISA_VERSION_SOFTISA_V2.to_le_bytes());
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

pub fn artifact_digest_v2(result: &EnclaveResult) -> [u8; 32] {
    sha256(&artifact_bytes_v2(result))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::isa::{ExitReason, FaultKind};

    fn sample(exit: ExitReason) -> EnclaveResult {
        EnclaveResult {
            exit,
            out: alloc::vec![],
            cycles: 7,
            mem_high_water: 1,
            caps_at_exit: crate::cap::Cap::Compute,
            code_digest: [0xaa; 32],
            out_digest: [0xbb; 32],
        }
    }

    #[test]
    fn v2_distinguishes_fault_kinds_and_payloads() {
        let a = sample(ExitReason::Fault(FaultKind::PcOob));
        let b = sample(ExitReason::Fault(FaultKind::MemOob));
        let c = sample(ExitReason::Fault(FaultKind::IllegalOpcode(0x01)));
        let d = sample(ExitReason::Fault(FaultKind::IllegalOpcode(0x02)));
        // Legacy V1 collapses all faults with identical cycles/out.
        assert_eq!(artifact_digest(&a), artifact_digest(&b));
        assert_eq!(artifact_digest(&c), artifact_digest(&d));
        // Versioned V2 binds fault_kind and payload.
        assert_ne!(artifact_digest_v2(&a), artifact_digest_v2(&b));
        assert_ne!(artifact_digest_v2(&c), artifact_digest_v2(&d));
        assert_ne!(artifact_digest_v2(&a), artifact_digest(&a));
    }
}
