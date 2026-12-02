//! BilISA single-flight enclave lifecycle (3A M2): load → run → dispose, with a typed
//! `Disposed` phase and a [`BilResidue`] zero probe.
//!
//! Mirrors [`crate::enclave::EnclaveSlot`] (SoftISA, unchanged) for [`BilVm`]. Unlike the SoftISA
//! slot — which only zeroes a memory clone after `Ran` — dispose here calls the real
//! [`BilVm::zeroize`] on the live VM, then snapshots **every** zeroize-manifest field
//! (`docs/isa/bilisa-rv32i.md` §8.2) so tests can prove nothing survived.
//!
//! Digest framing is untouched: [`BilVm::run`] produces the same [`EnclaveResult`] as before;
//! the caller still ratifies (`bilisa_ratify` for `bilisa/2`, `chamber_ratify` for V1).

use alloc::vec::Vec;

use super::image::{BilIsaImage, BilIsaImageError};
use super::xl_sys::XlSysState;
use super::{BilPath, BilTariff, BilVm};
use crate::budget::{BudgetAccount, ResourceBudget};
use crate::cap::Cap;
use crate::enclave::{DisposeError, EnclaveId, RunError};
use crate::isa::{EnclaveResult, FaultKind};

/// Why [`BilIsaEnclaveSlot::load`] refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BilLoadError {
    /// A previous enclave is still `Loaded`/`Ran` (not disposed).
    Busy(EnclaveId),
    /// Sealed `BI32` image rejected (bad magic, non-zero reserved, truncated, etc.).
    Image(BilIsaImageError),
    /// [`BilVm`] construction faulted (bad entry / memory budget / oversized code).
    Init(FaultKind),
    /// A non-flat tariff (`tariff_id = 2`) was requested for V1 `bilisa`; it is `bilisa/2` only.
    TariffRequiresV2,
}

/// Failure of the one-shot [`bil_blast`] pipeline.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BilBlastError {
    Load(BilLoadError),
    Run(RunError),
    Dispose(DisposeError),
}

/// Post-dispose snapshot of every [`BilVm`] zeroize-manifest field (TC-14 probe).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BilResidue {
    pub mem: Vec<u8>,
    pub out: Vec<u8>,
    pub x: [u32; 32],
    pub pc: u32,
    pub caps: Cap,
    pub account: BudgetAccount,
    /// `XlSysState` (tile cfg, pulse counter, private accumulator/configured flag) equals its
    /// default.
    pub xl_sys_clear: bool,
}

impl BilResidue {
    fn capture(vm: &BilVm) -> Self {
        Self {
            mem: vm.mem.clone(),
            out: vm.out.clone(),
            x: vm.x,
            pc: vm.pc,
            caps: vm.caps,
            account: vm.account,
            xl_sys_clear: vm.xl_sys == XlSysState::default(),
        }
    }

    /// `true` iff every manifest field is in its post-dispose (all-zero) state.
    pub fn is_clear(&self) -> bool {
        self.mem.iter().all(|&b| b == 0)
            && self.out.is_empty()
            && self.x.iter().all(|&r| r == 0)
            && self.pc == 0
            && self.caps == Cap::None
            && self.account == BudgetAccount::default()
            && self.xl_sys_clear
    }
}

enum Phase {
    Loaded(BilVm),
    Ran(BilVm),
    Disposed(BilResidue),
}

/// Single-enclave BilISA slot (same V1 concurrency model as SoftISA's `EnclaveSlot`).
pub struct BilIsaEnclaveSlot {
    next_id: u64,
    active: Option<(EnclaveId, Phase)>,
}

impl Default for BilIsaEnclaveSlot {
    fn default() -> Self {
        Self::new()
    }
}

impl BilIsaEnclaveSlot {
    pub fn new() -> Self {
        Self {
            next_id: 1,
            active: None,
        }
    }

    /// Load a sealed [`BilIsaImage`] (`BI32` header). Path tag comes from the header.
    pub fn load_sealed(&mut self, bytes: &[u8]) -> Result<EnclaveId, BilLoadError> {
        let img = BilIsaImage::decode(bytes).map_err(BilLoadError::Image)?;
        self.load(
            img.path,
            &img.code,
            img.entry,
            img.budget,
            img.initial_caps,
        )
    }

    /// Load a raw RV32I image under `path` ([`BilPath::V1`] = `bilisa`, [`BilPath::V2`] =
    /// `bilisa/2`). Refused while a prior enclave is not yet disposed.
    pub fn load(
        &mut self,
        path: BilPath,
        code: &[u8],
        entry: u32,
        budget: ResourceBudget,
        caps: Cap,
    ) -> Result<EnclaveId, BilLoadError> {
        self.load_with_tariff(path, BilTariff::Flat1, code, entry, budget, caps)
    }

    /// [`Self::load`] under an explicit cycle tariff (`tariff_id`). [`BilTariff::XlPulse`]
    /// requires [`BilPath::V2`] (else [`BilLoadError::TariffRequiresV2`], slot untouched).
    pub fn load_with_tariff(
        &mut self,
        path: BilPath,
        tariff: BilTariff,
        code: &[u8],
        entry: u32,
        budget: ResourceBudget,
        caps: Cap,
    ) -> Result<EnclaveId, BilLoadError> {
        if let Some((id, phase)) = &self.active {
            if !matches!(phase, Phase::Disposed(_)) {
                return Err(BilLoadError::Busy(*id));
            }
        }
        if tariff != BilTariff::Flat1 && path != BilPath::V2 {
            return Err(BilLoadError::TariffRequiresV2);
        }
        let vm = BilVm::new_with_path_tariff(code, entry, budget, caps, path, tariff)
            .map_err(BilLoadError::Init)?;
        let id = EnclaveId(self.next_id);
        self.next_id += 1;
        self.active = Some((id, Phase::Loaded(vm)));
        Ok(id)
    }

    /// Run once. A second run, or a run after dispose, is refused.
    pub fn run(&mut self, id: EnclaveId) -> Result<EnclaveResult, RunError> {
        {
            let (slot_id, phase) = self.active.as_ref().ok_or(RunError::NotFound(id))?;
            if *slot_id != id {
                return Err(RunError::NotFound(id));
            }
            match phase {
                Phase::Disposed(_) => return Err(RunError::Disposed(id)),
                Phase::Ran(_) => return Err(RunError::AlreadyRan(id)),
                Phase::Loaded(_) => {}
            }
        }
        let (_, phase) = self.active.take().unwrap();
        let Phase::Loaded(mut vm) = phase else {
            unreachable!()
        };
        let result = vm.run();
        // Keep the live VM: dispose must zeroize the real state, not a copy.
        self.active = Some((id, Phase::Ran(vm)));
        Ok(result)
    }

    /// Zeroize the VM (loaded or ran), snapshot the residue probe, drop the VM. Idempotent.
    pub fn dispose(&mut self, id: EnclaveId) -> Result<(), DisposeError> {
        let (slot_id, phase) = self.active.as_mut().ok_or(DisposeError::NotFound(id))?;
        if *slot_id != id {
            return Err(DisposeError::NotFound(id));
        }
        match phase {
            Phase::Disposed(_) => {}
            Phase::Loaded(vm) | Phase::Ran(vm) => {
                vm.zeroize();
                let residue = BilResidue::capture(vm);
                *phase = Phase::Disposed(residue);
            }
        }
        Ok(())
    }

    /// Post-dispose probe (TC-14); `None` unless `id` is the disposed enclave.
    pub fn disposed_residue(&self, id: EnclaveId) -> Option<&BilResidue> {
        match &self.active {
            Some((sid, Phase::Disposed(r))) if *sid == id => Some(r),
            _ => None,
        }
    }

    /// Drop the disposed probe (frees the slot's probe memory).
    pub fn clear_disposed(&mut self) {
        if matches!(self.active, Some((_, Phase::Disposed(_)))) {
            self.active = None;
        }
    }
}

/// One-shot pipeline: load → run → dispose → return the result (caller ratifies).
pub fn bil_blast(
    slot: &mut BilIsaEnclaveSlot,
    path: BilPath,
    code: &[u8],
    entry: u32,
    budget: ResourceBudget,
    caps: Cap,
) -> Result<EnclaveResult, BilBlastError> {
    bil_blast_with_tariff(slot, path, BilTariff::Flat1, code, entry, budget, caps)
}

/// [`bil_blast`] under an explicit cycle tariff; the caller ratifies with
/// `digest::bilisa_ratify_tariff(.., tariff)`.
pub fn bil_blast_with_tariff(
    slot: &mut BilIsaEnclaveSlot,
    path: BilPath,
    tariff: BilTariff,
    code: &[u8],
    entry: u32,
    budget: ResourceBudget,
    caps: Cap,
) -> Result<EnclaveResult, BilBlastError> {
    let id = slot
        .load_with_tariff(path, tariff, code, entry, budget, caps)
        .map_err(BilBlastError::Load)?;
    let result = slot.run(id).map_err(BilBlastError::Run)?;
    slot.dispose(id).map_err(BilBlastError::Dispose)?;
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bilisa::workloads::{fixture_rev4_pass, v2_budget, V2_WORKLOADS};
    use crate::isa::ExitReason;

    fn load_rev4(slot: &mut BilIsaEnclaveSlot) -> EnclaveId {
        let (entry, code) = fixture_rev4_pass();
        slot.load(BilPath::V2, &code, entry, v2_budget(), Cap::IoOutBounded)
            .expect("load")
    }

    #[test]
    fn load_run_dispose_matches_bare_vm_result() {
        for w in V2_WORKLOADS {
            let (entry, code) = (w.pass)();
            let mut bare = BilVm::new_v2(&code, entry, v2_budget(), Cap::IoOutBounded).unwrap();
            let want = bare.run();
            let mut slot = BilIsaEnclaveSlot::new();
            let got = bil_blast(
                &mut slot,
                BilPath::V2,
                &code,
                entry,
                v2_budget(),
                Cap::IoOutBounded,
            )
            .expect(w.job);
            assert_eq!(got, want, "{}", w.job);
            assert_eq!(got.exit, ExitReason::Halt);
        }
    }

    #[test]
    fn single_flight_busy_until_disposed() {
        let mut slot = BilIsaEnclaveSlot::new();
        let a = load_rev4(&mut slot);
        let (entry, code) = fixture_rev4_pass();
        let busy = |slot: &mut BilIsaEnclaveSlot| {
            slot.load(BilPath::V2, &code, entry, v2_budget(), Cap::IoOutBounded)
        };
        assert_eq!(busy(&mut slot), Err(BilLoadError::Busy(a))); // Loaded
        slot.run(a).unwrap();
        assert_eq!(busy(&mut slot), Err(BilLoadError::Busy(a))); // Ran
        slot.dispose(a).unwrap();
        let b = busy(&mut slot).expect("reload after dispose");
        assert_ne!(a, b);
    }

    #[test]
    fn cannot_run_twice_or_after_dispose_or_wrong_id() {
        let mut slot = BilIsaEnclaveSlot::new();
        let a = load_rev4(&mut slot);
        let other = EnclaveId(a.0 + 99);
        assert_eq!(slot.run(other), Err(RunError::NotFound(other)));
        assert_eq!(slot.dispose(other), Err(DisposeError::NotFound(other)));
        slot.run(a).unwrap();
        assert_eq!(slot.run(a), Err(RunError::AlreadyRan(a)));
        slot.dispose(a).unwrap();
        assert_eq!(slot.run(a), Err(RunError::Disposed(a)));
        // Idempotent dispose keeps the probe.
        slot.dispose(a).unwrap();
        assert!(slot.disposed_residue(a).unwrap().is_clear());
    }

    #[test]
    fn dispose_before_run_clears_loaded_code() {
        let mut slot = BilIsaEnclaveSlot::new();
        let a = load_rev4(&mut slot);
        slot.dispose(a).unwrap();
        let r = slot.disposed_residue(a).expect("probe");
        assert!(r.is_clear());
        assert!(r.mem.iter().all(|&b| b == 0));
        assert_eq!(slot.run(a), Err(RunError::Disposed(a)));
    }

    #[test]
    fn probe_gone_after_clear_and_unknown_id() {
        let mut slot = BilIsaEnclaveSlot::new();
        let a = load_rev4(&mut slot);
        assert!(slot.disposed_residue(a).is_none()); // not disposed yet
        slot.run(a).unwrap();
        slot.dispose(a).unwrap();
        assert!(slot.disposed_residue(EnclaveId(a.0 + 1)).is_none());
        slot.clear_disposed();
        assert!(slot.disposed_residue(a).is_none());
        assert_eq!(slot.run(a), Err(RunError::NotFound(a)));
    }

    #[test]
    fn init_fault_is_reported_and_slot_stays_free() {
        let mut slot = BilIsaEnclaveSlot::new();
        // entry beyond code
        let err = slot
            .load(BilPath::V2, &[0x73, 0, 0x10, 0], 8, v2_budget(), Cap::Compute)
            .unwrap_err();
        assert_eq!(err, BilLoadError::Init(FaultKind::PcOob));
        load_rev4(&mut slot); // not Busy
    }

    #[test]
    fn tariff2_requires_v2_and_runs_through_the_slot() {
        let (entry, code) = fixture_rev4_pass();
        let mut slot = BilIsaEnclaveSlot::new();
        assert_eq!(
            slot.load_with_tariff(
                BilPath::V1,
                BilTariff::XlPulse,
                &code,
                entry,
                v2_budget(),
                Cap::IoOutBounded
            ),
            Err(BilLoadError::TariffRequiresV2)
        );
        // Refused load leaves the slot free; V1 + Flat1 is still fine.
        slot.load_with_tariff(BilPath::V1, BilTariff::Flat1, &code, entry, v2_budget(), Cap::Compute)
            .expect("v1 flat");
        let mut slot = BilIsaEnclaveSlot::new();
        // Plain RV32I/custom-3 programs behave identically under tariff 2 (flat 1 / insn).
        let flat = bil_blast(&mut slot, BilPath::V2, &code, entry, v2_budget(), Cap::IoOutBounded)
            .unwrap();
        let t2 = bil_blast_with_tariff(
            &mut slot,
            BilPath::V2,
            BilTariff::XlPulse,
            &code,
            entry,
            v2_budget(),
            Cap::IoOutBounded,
        )
        .unwrap();
        assert_eq!(flat, t2);
    }

    #[test]
    fn residue_probe_is_not_vacuous() {
        // A live (non-zeroized) VM must NOT read as clear, field by field.
        let (entry, code) = fixture_rev4_pass();
        let mut vm = BilVm::new_v2(&code, entry, v2_budget(), Cap::IoOutBounded).unwrap();
        vm.run();
        let dirty = BilResidue::capture(&vm);
        assert!(!dirty.is_clear());
        vm.zeroize();
        let clean = BilResidue::capture(&vm);
        assert!(clean.is_clear());
        // Each field alone flips is_clear().
        let flips: [fn(&mut BilResidue); 7] = [
            |r| r.mem[0x100] = 1,
            |r| r.out.push(1),
            |r| r.x[5] = 1,
            |r| r.pc = 4,
            |r| r.caps = Cap::Compute,
            |r| r.account.cycles = 1,
            |r| r.xl_sys_clear = false,
        ];
        for (i, f) in flips.iter().enumerate() {
            let mut r = clean.clone();
            f(&mut r);
            assert!(!r.is_clear(), "field flip {i}");
        }
    }
}
