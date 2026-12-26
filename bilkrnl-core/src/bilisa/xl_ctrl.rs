//! custom-3 (`0x7B`) Crucible control ops — `bilisa/2` only.
//!
//! `bil.weaken`, `bil.out`, `bil.out_buf` (see `docs/isa/bilisa-rv32i.md` §7.1).
//! V1 (`PATH_TAG=bilisa`) never reaches this module: custom-3 stays illegal there.

use super::BilVm;
use crate::budget::BudgetError;
use crate::cap::{Cap, CapPoset};
use crate::isa::{ExitReason, FaultKind};

pub(super) const OP_CUSTOM3: u32 = 0x7b;

const FUNCT7_WEAKEN: u32 = 0b0000001;
const FUNCT7_OUT: u32 = 0b0000010;
const FUNCT7_OUT_BUF: u32 = 0b0000011;

pub(super) fn execute(
    vm: &mut BilVm,
    insn: u32,
    next_pc: u32,
) -> Result<Option<ExitReason>, FaultKind> {
    let rd = (insn >> 7) & 0x1f;
    let funct3 = (insn >> 12) & 0x7;
    let rs1 = ((insn >> 15) & 0x1f) as usize;
    let rs2 = ((insn >> 20) & 0x1f) as usize;
    let funct7 = (insn >> 25) & 0x7f;

    // Strict decode: every Crucible control op is funct3=000, rd=x0. (`bilisa/2` re-tags
    // this as `IllegalInsn(word)`.)
    let illegal = Err(FaultKind::IllegalOpcode(OP_CUSTOM3 as u8));
    if funct3 != 0 || rd != 0 {
        return illegal;
    }

    match funct7 {
        FUNCT7_WEAKEN => {
            // I-type shape: imm[11:5] = funct7, imm[4:0] (the rs2 slot) = Cap byte; rs1 = x0.
            if rs1 != 0 {
                return illegal;
            }
            let to = Cap::from_u8(rs2 as u8).ok_or(FaultKind::MissingCap)?;
            vm.caps = CapPoset::weaken(vm.caps, to).map_err(|_| FaultKind::MissingCap)?;
        }
        FUNCT7_OUT => {
            if rs2 != 0 {
                return illegal;
            }
            if vm.caps < Cap::IoOutBounded {
                return Err(FaultKind::MissingCap);
            }
            charge_out(vm, 1)?;
            let byte = vm.reg_read(rs1) as u8;
            crate::wipe::extend_wiping(&mut vm.out, &[byte]);
        }
        FUNCT7_OUT_BUF => {
            if vm.caps < Cap::IoOutBounded {
                return Err(FaultKind::MissingCap);
            }
            let ptr = vm.reg_read(rs1);
            let len = vm.reg_read(rs2);
            // len = 0: no-op (no charge beyond the tariff, no bounds check).
            if len != 0 {
                // Charge first (overflow wins over OOB), then bounds-check, then copy:
                // all-or-nothing — `out` only grows when both succeed.
                charge_out(vm, len)?;
                let a = vm.mem_range(ptr, len as usize)?;
                let end = a + len as usize;
                crate::wipe::extend_wiping(&mut vm.out, &vm.mem[a..end]);
            }
        }
        _ => return illegal,
    }
    vm.pc = next_pc;
    Ok(None)
}

fn charge_out(vm: &mut BilVm, n: u32) -> Result<(), FaultKind> {
    match vm.account.charge_out(n, &vm.budget) {
        Ok(()) => Ok(()),
        Err(BudgetError::OutBytesExceeded { .. }) => Err(FaultKind::OutOverflow),
        Err(_) => unreachable!(),
    }
}
