//! BilISA V1 host interpreter stub — RV32I subset for Crucible Phase 4.
//!
//! Chamber-defined traps for this stub: `ECALL` retires as [`ExitReason::Halt`]
//! (not a host syscall). Production BilISA may map environment traps differently.

mod xl_sys;

use alloc::vec::Vec;

use crate::budget::{BudgetAccount, BudgetError, ResourceBudget};
use crate::cap::Cap;
use crate::chamber::{OutPred, RatifySpec};
use crate::digest::sha256;
use crate::isa::{EnclaveResult, ExitReason, FaultKind, MAX_LINEAR_BYTES, PAGE_SIZE};

pub const PATH_TAG: &str = "bilisa";

const OP_LUI: u32 = 0x37;
const OP_AUIPC: u32 = 0x17;
const OP_JAL: u32 = 0x6f;
const OP_JALR: u32 = 0x67;
const OP_BRANCH: u32 = 0x63;
const OP_LOAD: u32 = 0x03;
const OP_STORE: u32 = 0x23;
const OP_OP_IMM: u32 = 0x13;
const OP_OP: u32 = 0x33;
const OP_MISC_MEM: u32 = 0x0f;
const OP_SYSTEM: u32 = 0x73;
const OP_CUSTOM2: u32 = 0x5b;

/// RV32I guest with Crucible budget/cap accounting (same mem model as SoftISA).
#[derive(Debug)]
pub struct BilVm {
    pub x: [u32; 32],
    pub pc: u32,
    pub mem: Vec<u8>,
    pub out: Vec<u8>,
    pub account: BudgetAccount,
    pub budget: ResourceBudget,
    pub caps: Cap,
    pub code_digest: [u8; 32],
    pub code_len: u32,
    pub xl_sys: xl_sys::XlSysState,
}

impl BilVm {
    pub fn new(
        code: &[u8],
        entry: u32,
        budget: ResourceBudget,
        caps: Cap,
    ) -> Result<Self, FaultKind> {
        let mem_bytes = (budget.max_mem_pages as usize).saturating_mul(PAGE_SIZE);
        if mem_bytes == 0 || mem_bytes > MAX_LINEAR_BYTES {
            return Err(FaultKind::MemOob);
        }
        if entry as usize >= code.len() && !code.is_empty() {
            return Err(FaultKind::PcOob);
        }
        if code.len() > mem_bytes {
            return Err(FaultKind::MemOob);
        }
        if entry & 3 != 0 {
            return Err(FaultKind::PcOob);
        }
        let mut mem = alloc::vec![0u8; mem_bytes];
        mem[..code.len()].copy_from_slice(code);
        let code_digest = sha256(code);
        Ok(Self {
            x: [0; 32],
            pc: entry,
            mem,
            out: Vec::new(),
            account: BudgetAccount::default(),
            budget,
            caps,
            code_digest,
            code_len: code.len() as u32,
            xl_sys: xl_sys::XlSysState::default(),
        })
    }

    #[inline]
    fn reg_read(&self, r: usize) -> u32 {
        if r == 0 {
            0
        } else {
            self.x[r]
        }
    }

    #[inline]
    fn reg_write(&mut self, r: usize, val: u32) {
        if r != 0 {
            self.x[r] = val;
        }
    }

    fn fetch_insn(&self) -> Result<u32, FaultKind> {
        let pc = self.pc;
        if pc & 3 != 0 {
            return Err(FaultKind::PcOob);
        }
        let off = pc as usize;
        if off.saturating_add(4) > self.mem.len() {
            return Err(FaultKind::PcOob);
        }
        let bytes = [
            self.mem[off],
            self.mem[off + 1],
            self.mem[off + 2],
            self.mem[off + 3],
        ];
        Ok(u32::from_le_bytes(bytes))
    }

    fn load_word(&mut self, addr: u32) -> Result<u32, FaultKind> {
        self.account
            .note_addr(addr, &self.budget)
            .map_err(|_| FaultKind::MemOob)?;
        let a = addr as usize;
        if a.saturating_add(4) > self.mem.len() {
            return Err(FaultKind::MemOob);
        }
        Ok(u32::from_le_bytes([
            self.mem[a],
            self.mem[a + 1],
            self.mem[a + 2],
            self.mem[a + 3],
        ]))
    }

    fn store_word(&mut self, addr: u32, val: u32) -> Result<(), FaultKind> {
        self.account
            .note_addr(addr, &self.budget)
            .map_err(|_| FaultKind::MemOob)?;
        let a = addr as usize;
        if a.saturating_add(4) > self.mem.len() {
            return Err(FaultKind::MemOob);
        }
        let bytes = val.to_le_bytes();
        self.mem[a..a + 4].copy_from_slice(&bytes);
        Ok(())
    }

    /// One RV32I instruction. `Ok(None)` = continue, `Ok(Some)` = exit, `Err` = fault.
    pub fn step(&mut self) -> Result<Option<ExitReason>, FaultKind> {
        match self.account.charge_cycle(&self.budget) {
            Err(BudgetError::CyclesExceeded { .. }) => return Ok(Some(ExitReason::BudgetExceeded)),
            Err(_) => unreachable!(),
            Ok(()) => {}
        }

        if self.caps < Cap::Compute {
            return Err(FaultKind::MissingCap);
        }

        let pc = self.pc;
        let insn = self.fetch_insn()?;
        let opcode = insn & 0x7f;
        let rd = ((insn >> 7) & 0x1f) as usize;
        let funct3 = (insn >> 12) & 0x7;
        let rs1 = ((insn >> 15) & 0x1f) as usize;
        let rs2 = ((insn >> 20) & 0x1f) as usize;
        let funct7 = (insn >> 25) & 0x7f;
        let next_pc = pc.wrapping_add(4);

        let illegal = || Err(FaultKind::IllegalOpcode(opcode as u8));

        macro_rules! set_pc {
            ($new:expr) => {{
                self.pc = $new;
                return Ok(None);
            }};
        }

        match opcode {
            OP_LUI => {
                let imm = insn & 0xffff_f000;
                self.reg_write(rd, imm);
                self.pc = next_pc;
                Ok(None)
            }
            OP_AUIPC => {
                let imm = insn & 0xffff_f000;
                self.reg_write(rd, pc.wrapping_add(imm));
                self.pc = next_pc;
                Ok(None)
            }
            OP_JAL => {
                let imm = imm_j(insn);
                self.reg_write(rd, next_pc);
                set_pc!(pc.wrapping_add(imm));
            }
            OP_JALR if funct3 == 0 => {
                let imm = imm_i(insn);
                let target = self.reg_read(rs1).wrapping_add(imm) & !1;
                self.reg_write(rd, next_pc);
                set_pc!(target);
            }
            OP_BRANCH => match funct3 {
                0 => {
                    // BEQ
                    if self.reg_read(rs1) == self.reg_read(rs2) {
                        set_pc!(pc.wrapping_add(imm_b(insn)));
                    }
                    self.pc = next_pc;
                    Ok(None)
                }
                1 => {
                    // BNE
                    if self.reg_read(rs1) != self.reg_read(rs2) {
                        set_pc!(pc.wrapping_add(imm_b(insn)));
                    }
                    self.pc = next_pc;
                    Ok(None)
                }
                _ => illegal(),
            },
            OP_LOAD if funct3 == 2 => {
                let imm = imm_i(insn);
                let addr = self.reg_read(rs1).wrapping_add(imm);
                let val = self.load_word(addr)?;
                self.reg_write(rd, val);
                self.pc = next_pc;
                Ok(None)
            }
            OP_LOAD => illegal(),
            OP_STORE if funct3 == 2 => {
                let imm = imm_s(insn);
                let addr = self.reg_read(rs1).wrapping_add(imm);
                let val = self.reg_read(rs2);
                self.store_word(addr, val)?;
                self.pc = next_pc;
                Ok(None)
            }
            OP_STORE => illegal(),
            OP_OP_IMM if funct3 == 0 => {
                let imm = imm_i(insn);
                self.reg_write(rd, self.reg_read(rs1).wrapping_add(imm));
                self.pc = next_pc;
                Ok(None)
            }
            OP_OP_IMM => illegal(),
            OP_OP => match funct3 {
                0 if funct7 == 0x00 => {
                    self.reg_write(
                        rd,
                        self.reg_read(rs1).wrapping_add(self.reg_read(rs2)),
                    );
                    self.pc = next_pc;
                    Ok(None)
                }
                0 if funct7 == 0x20 => {
                    self.reg_write(
                        rd,
                        self.reg_read(rs1).wrapping_sub(self.reg_read(rs2)),
                    );
                    self.pc = next_pc;
                    Ok(None)
                }
                4 => {
                    self.reg_write(rd, self.reg_read(rs1) ^ self.reg_read(rs2));
                    self.pc = next_pc;
                    Ok(None)
                }
                6 => {
                    self.reg_write(rd, self.reg_read(rs1) | self.reg_read(rs2));
                    self.pc = next_pc;
                    Ok(None)
                }
                7 => {
                    self.reg_write(rd, self.reg_read(rs1) & self.reg_read(rs2));
                    self.pc = next_pc;
                    Ok(None)
                }
                _ => illegal(),
            },
            OP_MISC_MEM => {
                // FENCE → NOP (V1 stub)
                self.pc = next_pc;
                Ok(None)
            }
            OP_SYSTEM if funct3 == 0 => {
                let imm = (insn >> 20) & 0xfff;
                match imm {
                    0 => Ok(Some(ExitReason::Halt)), // ECALL → Halt (stub)
                    1 => Ok(Some(ExitReason::Halt)), // EBREAK
                    _ => illegal(),
                }
            }
            OP_SYSTEM => illegal(),
            OP_CUSTOM2 => {
                xl_sys::step(self, funct3, funct7, rs1)?;
                self.pc = next_pc;
                Ok(None)
            }
            _ => illegal(),
        }
    }

    pub fn run(&mut self) -> EnclaveResult {
        let exit = loop {
            match self.step() {
                Ok(Some(reason)) => break reason,
                Ok(None) => continue,
                Err(kind) => break ExitReason::Fault(kind),
            }
        };
        let out_digest = sha256(&self.out);
        EnclaveResult {
            exit,
            out: self.out.clone(),
            cycles: self.account.cycles,
            mem_high_water: self.account.mem_high_water_pages,
            code_digest: self.code_digest,
            out_digest,
            caps_at_exit: self.caps,
        }
    }

    pub fn zeroize(&mut self) {
        for b in self.mem.iter_mut() {
            *b = 0;
        }
        for b in self.out.iter_mut() {
            *b = 0;
        }
        self.out.clear();
        self.x = [0; 32];
        self.pc = 0;
        self.caps = Cap::None;
        self.account = BudgetAccount::default();
    }
}

fn imm_i(insn: u32) -> u32 {
    let raw = (insn >> 20) & 0xfff;
    if raw & 0x800 != 0 {
        raw | 0xffff_f000
    } else {
        raw
    }
}

fn imm_s(insn: u32) -> u32 {
    let raw = ((insn >> 25) & 0x7f) << 5 | (insn >> 7) & 0x1f;
    if raw & 0x800 != 0 {
        raw | 0xffff_f000
    } else {
        raw
    }
}

fn imm_b(insn: u32) -> u32 {
    let raw = ((insn >> 31) & 1) << 12
        | ((insn >> 25) & 0x3f) << 5
        | ((insn >> 8) & 0xf) << 1
        | ((insn >> 7) & 1) << 11;
    if raw & 0x1000 != 0 {
        raw | 0xffff_e000
    } else {
        raw
    }
}

fn imm_j(insn: u32) -> u32 {
    let raw = ((insn >> 31) & 1) << 20
        | ((insn >> 21) & 0x3ff) << 1
        | ((insn >> 20) & 1) << 11
        | ((insn >> 12) & 0xff) << 12;
    if raw & 0x100000 != 0 {
        raw | 0xfff0_0000_u32
    } else {
        raw
    }
}

/// `addi x1, x0, 42` ; `ebreak` → Halt, x1 == 42, empty out.
pub fn fixture_addi42_ebreak() -> (u32, Vec<u8>) {
    (
        0,
        alloc::vec![
            0x93, 0x00, 0xa0, 0x02, // addi x1, x0, 42  (0x02A00093)
            0x73, 0x00, 0x10, 0x00, // ebreak            (0x00100073)
        ],
    )
}

pub fn demo_addi42_spec() -> RatifySpec {
    RatifySpec {
        allowed_exits: &[ExitReason::Halt],
        max_cycles: 64,
        max_out_bytes: 8,
        required_caps_ceiling: Cap::Compute,
        out_predicate: OutPred::ExactBytes(b""),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chamber::chamber_ratify;

    fn demo_budget() -> ResourceBudget {
        ResourceBudget::new(64, 8, 1)
    }

    #[test]
    fn fixture_addi42_runs_halt_x1_42() {
        let (entry, code) = fixture_addi42_ebreak();
        let mut vm = BilVm::new(&code, entry, demo_budget(), Cap::Compute).expect("new");
        let res = vm.run();
        assert_eq!(res.exit, ExitReason::Halt);
        assert!(res.cycles >= 2);
        assert_eq!(vm.x[1], 42);
        assert!(vm.out.is_empty());
        assert!(res.out.is_empty());
        let decision = chamber_ratify(&res, &demo_addi42_spec());
        assert!(matches!(decision, crate::chamber::ChamberDecision::Ratified { .. }));
    }

    #[test]
    fn illegal_opcode_faults() {
        let code = alloc::vec![0x00; 4]; // opcode 0x00
        let mut vm = BilVm::new(&code, 0, demo_budget(), Cap::Compute).expect("new");
        let res = vm.run();
        assert!(matches!(
            res.exit,
            ExitReason::Fault(FaultKind::IllegalOpcode(0))
        ));
    }
}