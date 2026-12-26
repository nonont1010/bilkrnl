//! XL_SYS (custom-2). Two profiles, selected by the VM's [`BilTariff`]:
//!
//! * `Flat1` (V1 `bilisa` and `bilisa/2` `tariff_id = 1`): the frozen scalar stub below.
//! * `XlPulse` (`bilisa/2` `tariff_id = 2`): the int8 tile v2 in [`tile`]
//!   (`docs/isa/xl-sys.md` M3).
//! * `XlDraft` (`bilisa/2` `tariff_id = 0xD002`, **DRAFT / UNSEALED**): `XlPulse` plus the extra
//!   encodings in [`draft`] (`docs/isa/xl-sys.md` "DRAFT").

mod draft;
mod tile;

// Normative tile limits and closed-form tariff (docs/isa/xl-sys.md M3).
pub use tile::{
    epoch_cycles, ingest_surcharge, pulse_surcharge, store_surcharge, INGEST_BEAT_ELEMS, K_MAX,
    M_MAX, N_MAX, OPERAND_KIND_S8S8S32, PE_LANES, STORE_BEAT_WORDS,
};

use alloc::vec::Vec;

use super::{BilTariff, BilVm};
use crate::budget::BudgetError;
use crate::cap::Cap;
use crate::isa::{ExitReason, FaultKind};

const OP_CUSTOM2: u8 = 0x5b;
const CFG_TILE: u32 = 0b1000001;
const PULSE_MAC: u32 = 0b1000100;
const DRAIN_ACC: u32 = 0b1000101;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct XlSysState {
    pub m: u16,
    pub n: u16,
    pub k: u16,
    pub accum_w_bits: u16,
    pub a_base: u32,
    pub pulse_ctr: u64,
    configured: bool,
    acc: u32,
    // --- tile v2 (`tariff_id = 2`); all empty/zero under `Flat1` ---
    /// `M` rows × `K` int8, row-major.
    a_stage: Vec<i8>,
    /// `N` columns × `K` int8 (column `n` at `n*K`).
    b_stage: Vec<i8>,
    /// `M×N` i32 accumulators, row-major.
    tile_acc: Vec<i32>,
    rows: u16,
    cols: u16,
    k_ctr: u16,
    // --- DRAFT (`tariff_id = 0xD002`) only; always default under `Flat1` / `XlPulse` ---
    /// `sys.halt_tile` latch: every XL_SYS op except `cfg_tile` is illegal while set.
    halted: bool,
    /// `sys.sync_tile` barrier generation (single-tile, so a counted no-op).
    sync_gen: u32,
}

impl XlSysState {
    /// Dispose: overwrite every secret-bearing buffer with `0`, then reset to
    /// [`XlSysState::default`] (the zeroize manifest's row 7).
    pub(super) fn wipe(&mut self) {
        self.a_stage.fill(0);
        self.b_stage.fill(0);
        self.tile_acc.fill(0);
        self.acc = 0;
        *self = Self::default();
    }
}

/// `Ok(Some(exit))` only when an XL surcharge overran the cycle budget (`tariff_id = 2`).
pub(super) fn step(
    vm: &mut BilVm,
    funct3: u32,
    funct7: u32,
    rs1: usize,
) -> Result<Option<ExitReason>, FaultKind> {
    if funct3 != 0 {
        return Err(FaultKind::IllegalOpcode(OP_CUSTOM2));
    }
    match vm.tariff {
        BilTariff::Flat1 => scalar_step(vm, funct7, rs1).map(|()| None),
        BilTariff::XlPulse => tile::step(vm, funct7, rs1),
        BilTariff::XlDraft => draft::step(vm, funct7, rs1),
    }
}

/// `custom-2` for the DRAFT RV64 guest under `tariff_id = 2`: the int8 tile v2 only (no scalar
/// stub; the `0xD002` draft ops are [`draft_step`]). Bad `funct3` / `funct7` / preconditions ⇒ `IllegalOpcode(0x5b)`.
pub(super) fn tile_step<H: super::xl_host::XlHost>(
    vm: &mut H,
    funct3: u32,
    funct7: u32,
    rs1: usize,
) -> Result<Option<ExitReason>, FaultKind> {
    if funct3 != 0 {
        return Err(FaultKind::IllegalOpcode(OP_CUSTOM2));
    }
    tile::step(vm, funct7, rs1)
}

/// `custom-2` for the DRAFT RV64 guest under `tariff_id = 0xD002`: the `bilisa/2` draft profile
/// (int8 tile v2 plus the draft systolic ops in [`draft`]), through the same [`draft::step`].
pub(super) fn draft_step<H: super::xl_host::XlHost>(
    vm: &mut H,
    funct3: u32,
    funct7: u32,
    rs1: usize,
) -> Result<Option<ExitReason>, FaultKind> {
    if funct3 != 0 {
        return Err(FaultKind::IllegalOpcode(OP_CUSTOM2));
    }
    draft::step(vm, funct7, rs1)
}

fn scalar_step(vm: &mut BilVm, funct7: u32, rs1: usize) -> Result<(), FaultKind> {
    match funct7 {
        CFG_TILE => {
            let addr = vm.reg_read(rs1);
            let dims = vm.load_word(addr)?;
            let shape = vm.load_word(addr.wrapping_add(4))?;
            let a_base = vm.load_word(addr.wrapping_add(8))?;
            vm.load_word(addr.wrapping_add(12))?;

            let accum_w_bits = (shape >> 16) as u16;
            if accum_w_bits != 32 {
                return Err(FaultKind::IllegalOpcode(OP_CUSTOM2));
            }

            vm.xl_sys.m = dims as u16;
            vm.xl_sys.n = (dims >> 16) as u16;
            vm.xl_sys.k = shape as u16;
            vm.xl_sys.accum_w_bits = accum_w_bits;
            vm.xl_sys.a_base = a_base;
            // A new tile configuration starts a fresh scalar accumulation epoch.
            vm.xl_sys.pulse_ctr = 0;
            vm.xl_sys.acc = 0;
            vm.xl_sys.configured = true;
            Ok(())
        }
        PULSE_MAC => {
            if !vm.xl_sys.configured {
                return Err(FaultKind::IllegalOpcode(OP_CUSTOM2));
            }
            let operand = vm.load_word(vm.xl_sys.a_base)?;
            vm.xl_sys.acc = vm.xl_sys.acc.wrapping_add(operand);
            vm.xl_sys.pulse_ctr = vm.xl_sys.pulse_ctr.wrapping_add(1);
            Ok(())
        }
        DRAIN_ACC => {
            if vm.caps < Cap::IoOutBounded {
                return Err(FaultKind::MissingCap);
            }
            if !vm.xl_sys.configured {
                return Err(FaultKind::IllegalOpcode(OP_CUSTOM2));
            }
            match vm.account.charge_out(4, &vm.budget) {
                Err(BudgetError::OutBytesExceeded { .. }) => Err(FaultKind::OutOverflow),
                Err(_) => unreachable!(),
                Ok(()) => {
                    crate::wipe::extend_wiping(&mut vm.out, &vm.xl_sys.acc.to_le_bytes());
                    Ok(())
                }
            }
        }
        _ => Err(FaultKind::IllegalOpcode(OP_CUSTOM2)),
    }
}

#[cfg(test)]
mod tests {
    use super::super::BilVm;
    use super::XlSysState;
    use crate::budget::ResourceBudget;
    use crate::cap::Cap;
    use crate::isa::FaultKind;

    const OP_CUSTOM2: u32 = 0x5b;
    const CFG_TILE: u32 = 0b1000001;
    const PULSE_MAC: u32 = 0b1000100;
    const DRAIN_ACC: u32 = 0b1000101;

    fn sys_insn(funct7: u32, rs1: u32) -> [u8; 4] {
        ((funct7 << 25) | (rs1 << 15) | OP_CUSTOM2).to_le_bytes()
    }

    fn vm_with_caps(code: &[u8], max_out_bytes: u32, caps: Cap) -> BilVm {
        BilVm::new(code, 0, ResourceBudget::new(16, max_out_bytes, 1), caps).expect("new")
    }

    fn vm_with_code(code: &[u8], max_out_bytes: u32) -> BilVm {
        vm_with_caps(code, max_out_bytes, Cap::IoOutBounded)
    }

    fn put_cfg(vm: &mut BilVm, addr: usize, accum_w_bits: u16, a_base: u32) {
        vm.mem[addr..addr + 2].copy_from_slice(&2u16.to_le_bytes());
        vm.mem[addr + 2..addr + 4].copy_from_slice(&3u16.to_le_bytes());
        vm.mem[addr + 4..addr + 6].copy_from_slice(&4u16.to_le_bytes());
        vm.mem[addr + 6..addr + 8].copy_from_slice(&accum_w_bits.to_le_bytes());
        vm.mem[addr + 8..addr + 12].copy_from_slice(&a_base.to_le_bytes());
        vm.mem[addr + 12..addr + 16].copy_from_slice(&0u32.to_le_bytes());
    }

    #[test]
    fn cfg_pulse_drain_emits_scalar_accumulator() {
        let mut code = Vec::new();
        code.extend_from_slice(&sys_insn(CFG_TILE, 1));
        code.extend_from_slice(&sys_insn(PULSE_MAC, 0));
        code.extend_from_slice(&sys_insn(DRAIN_ACC, 0));
        let mut vm = vm_with_code(&code, 4);
        vm.x[1] = 64;
        put_cfg(&mut vm, 64, 32, 96);
        vm.mem[96..100].copy_from_slice(&7u32.to_le_bytes());

        vm.step().expect("cfg");
        vm.step().expect("pulse");
        vm.step().expect("drain");

        assert_eq!(vm.xl_sys.m, 2);
        assert_eq!(vm.xl_sys.n, 3);
        assert_eq!(vm.xl_sys.k, 4);
        assert_eq!(vm.xl_sys.pulse_ctr, 1);
        assert_eq!(vm.out, 7u32.to_le_bytes());
        assert_eq!(vm.account.out_bytes, 4);
    }

    #[test]
    fn cfg_clears_accumulator_and_pulse_counter() {
        let mut code = Vec::new();
        code.extend_from_slice(&sys_insn(CFG_TILE, 1));
        code.extend_from_slice(&sys_insn(PULSE_MAC, 0));
        code.extend_from_slice(&sys_insn(CFG_TILE, 1));
        code.extend_from_slice(&sys_insn(DRAIN_ACC, 0));
        let mut vm = vm_with_code(&code, 4);
        vm.x[1] = 64;
        put_cfg(&mut vm, 64, 32, 96);
        vm.mem[96..100].copy_from_slice(&7u32.to_le_bytes());

        vm.step().expect("first cfg");
        vm.step().expect("pulse");
        vm.step().expect("second cfg");
        vm.step().expect("drain");

        assert_eq!(vm.xl_sys.pulse_ctr, 0);
        assert_eq!(vm.out, 0u32.to_le_bytes());
    }

    #[test]
    fn pulse_before_cfg_faults() {
        let mut vm = vm_with_code(&sys_insn(PULSE_MAC, 0), 4);
        assert_eq!(vm.step(), Err(FaultKind::IllegalOpcode(OP_CUSTOM2 as u8)));
    }

    #[test]
    fn cfg_rejects_non_32_bit_accumulator() {
        let mut vm = vm_with_code(&sys_insn(CFG_TILE, 1), 4);
        vm.x[1] = 64;
        put_cfg(&mut vm, 64, 16, 96);
        assert_eq!(vm.step(), Err(FaultKind::IllegalOpcode(OP_CUSTOM2 as u8)));
    }

    #[test]
    fn drain_charges_output_budget_before_writing() {
        let mut code = Vec::new();
        code.extend_from_slice(&sys_insn(CFG_TILE, 1));
        code.extend_from_slice(&sys_insn(DRAIN_ACC, 0));
        let mut vm = vm_with_code(&code, 3);
        vm.x[1] = 64;
        put_cfg(&mut vm, 64, 32, 96);

        vm.step().expect("cfg");
        assert_eq!(vm.step(), Err(FaultKind::OutOverflow));
        assert!(vm.out.is_empty());
        assert_eq!(vm.account.out_bytes, 0);
    }

    #[test]
    fn unknown_sys_funct_is_illegal() {
        let mut vm = vm_with_code(&sys_insn(0b1111111, 0), 4);
        assert_eq!(vm.step(), Err(FaultKind::IllegalOpcode(OP_CUSTOM2 as u8)));
    }

    #[test]
    fn drain_requires_io_out_bounded_cap() {
        let mut code = Vec::new();
        code.extend_from_slice(&sys_insn(CFG_TILE, 1));
        code.extend_from_slice(&sys_insn(DRAIN_ACC, 0));
        let mut vm = vm_with_caps(&code, 4, Cap::Compute);
        vm.x[1] = 64;
        put_cfg(&mut vm, 64, 32, 96);

        vm.step().expect("cfg is allowed with Compute");
        assert_eq!(vm.step(), Err(FaultKind::MissingCap));
        assert!(vm.out.is_empty());
        assert_eq!(vm.account.out_bytes, 0);
    }

    #[test]
    fn zeroize_clears_xl_sys_state() {
        let mut code = Vec::new();
        code.extend_from_slice(&sys_insn(CFG_TILE, 1));
        code.extend_from_slice(&sys_insn(PULSE_MAC, 0));
        let mut vm = vm_with_code(&code, 4);
        vm.x[1] = 64;
        put_cfg(&mut vm, 64, 32, 96);
        vm.mem[96..100].copy_from_slice(&7u32.to_le_bytes());
        vm.step().expect("cfg");
        vm.step().expect("pulse");
        assert_eq!(vm.xl_sys.pulse_ctr, 1);

        vm.zeroize();

        assert_eq!(
            format!("{:?}", vm.xl_sys),
            format!("{:?}", XlSysState::default())
        );
        assert_eq!(vm.xl_sys.pulse_ctr, 0);
        assert_eq!(vm.xl_sys.a_base, 0);
        // Private `configured`/`acc` cleared: drain after zeroize needs caps and cfg.
        vm.caps = Cap::IoOutBounded;
        vm.pc = 0;
        vm.mem[0..4].copy_from_slice(&sys_insn(DRAIN_ACC, 0));
        assert_eq!(vm.step(), Err(FaultKind::IllegalOpcode(OP_CUSTOM2 as u8)));
    }
}
