//! BilISA host interpreter — RV32I subset for Crucible.
//!
//! Two path-tagged behaviors share one interpreter (`docs/isa/bilisa-rv32i.md`):
//!
//! * **V1** (`PATH_TAG = "bilisa"`, [`BilVm::new`]): frozen stub. `ECALL` and `EBREAK` both retire
//!   as [`ExitReason::Halt`] (not a host syscall); custom-3 is illegal; illegal encodings report
//!   `IllegalOpcode(opcode)`.
//! * **`bilisa/2`** (`PATH_TAG_V2 = "bilisa/2"`, [`BilVm::new_v2`]): `EBREAK` halts, `ECALL` faults
//!   `EnvCall`, custom-3 decodes `bil.weaken` / `bil.out` / `bil.out_buf`, illegal encodings report
//!   `IllegalInsn(word)`; digests use `BKART2` framing (`digest::bilisa_artifact_digest`).
//!
//! **DRAFT** `bilisa64/draft` ([`bilisa64::PATH_TAG_V64`], [`bilisa64::BilVm64`]) is an unsealed RV64I
//! soft-emu sibling with its own `BKART64D` framing; it never aliases the sealed paths above.
//!
//! V1 RV32I base is complete per `docs/isa/bilisa-rv32i.md` §4. Misaligned loads/stores are
//! allowed (little-endian); only out-of-range accesses fault (`MemOob`).

pub mod bilisa64;
pub mod digest;
pub mod image;
pub mod slot;
pub mod tensor;
mod xl_ctrl;
mod xl_gfx;
mod xl_host;
pub mod xl_sys;
pub mod workloads;

use alloc::vec::Vec;

use crate::budget::{BudgetAccount, BudgetError, ResourceBudget};
use crate::cap::Cap;
use crate::chamber::{OutPred, RatifySpec};
use crate::digest::sha256;
use crate::isa::{EnclaveResult, ExitReason, FaultKind, MAX_LINEAR_BYTES, PAGE_SIZE};

pub const PATH_TAG: &str = "bilisa";

/// Path tag for the `bilisa/2` Crucible contract (custom-3 control ops, `ECALL` fault, `BKART2`).
pub const PATH_TAG_V2: &str = "bilisa/2";

/// Which path-tagged behavior a [`BilVm`] runs under.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BilPath {
    /// `PATH_TAG = "bilisa"` — frozen V1 stub.
    V1,
    /// `PATH_TAG = "bilisa/2"` — Crucible contract.
    V2,
}

/// Which cycle tariff (and XL_SYS profile) a `bilisa/2` [`BilVm`] runs under. Bound into the
/// BKART2 `tariff_id` field, so artifacts of different tariffs can never alias.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BilTariff {
    /// `tariff_id = 1`: flat 1 cycle per instruction, V1 scalar XL_SYS stub. The default;
    /// every frozen golden runs under it.
    Flat1,
    /// `tariff_id = 2`: flat base cycle **plus** the closed-form XL pulse surcharge, int8 tile v2
    /// XL_SYS profile (`docs/isa/xl-sys.md` M3, `docs/isa/bilisa-rv32i.md` §8.3). `bilisa/2` only.
    XlPulse,
    /// `tariff_id = 0xD002` — **DRAFT / UNSEALED**. Exactly `XlPulse` plus extra draft systolic
    /// encodings (`sys.sync_tile`, `sys.zero_tile`, `sys.halt_tile`, `sys.atomic_add_c`,
    /// `sys.pulse_run`; `docs/isa/xl-sys.md` "DRAFT"). Opt-in via [`BilVm::new_v2_xl_draft`];
    /// `bilisa/2` only. Never the default; sealed tariffs 1 and 2 are untouched.
    XlDraft,
}

impl BilTariff {
    /// BKART2 `tariff_id_u16`.
    pub const fn id(self) -> u16 {
        match self {
            BilTariff::Flat1 => digest::TARIFF_ID_FLAT1,
            BilTariff::XlPulse => digest::TARIFF_ID_XL_PULSE,
            BilTariff::XlDraft => digest::TARIFF_ID_XL_DRAFT,
        }
    }
}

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
const OP_CUSTOM0: u32 = 0x0b;
const OP_CUSTOM1: u32 = 0x2b;
const OP_CUSTOM2: u32 = 0x5b;
const OP_CUSTOM3: u32 = xl_ctrl::OP_CUSTOM3;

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
    pub path: BilPath,
    /// Cycle tariff / XL_SYS profile; configuration (survives dispose), not residue.
    pub tariff: BilTariff,
}

impl BilVm {
    /// V1 (`PATH_TAG = "bilisa"`) interpreter.
    pub fn new(
        code: &[u8],
        entry: u32,
        budget: ResourceBudget,
        caps: Cap,
    ) -> Result<Self, FaultKind> {
        Self::new_with_path(code, entry, budget, caps, BilPath::V1)
    }

    /// `bilisa/2` (`PATH_TAG_V2`) interpreter: same raw RV32I image bytes, Crucible contract.
    pub fn new_v2(
        code: &[u8],
        entry: u32,
        budget: ResourceBudget,
        caps: Cap,
    ) -> Result<Self, FaultKind> {
        Self::new_with_path(code, entry, budget, caps, BilPath::V2)
    }

    /// `bilisa/2` under `tariff_id = 2` ([`BilTariff::XlPulse`]): XL pulse tariff + int8 tile v2.
    pub fn new_v2_tariff2(
        code: &[u8],
        entry: u32,
        budget: ResourceBudget,
        caps: Cap,
    ) -> Result<Self, FaultKind> {
        Self::new_with_path_tariff(code, entry, budget, caps, BilPath::V2, BilTariff::XlPulse)
    }

    /// **DRAFT / UNSEALED** `bilisa/2` under [`BilTariff::XlDraft`] (`tariff_id = 0xD002`).
    pub fn new_v2_xl_draft(
        code: &[u8],
        entry: u32,
        budget: ResourceBudget,
        caps: Cap,
    ) -> Result<Self, FaultKind> {
        Self::new_with_path_tariff(code, entry, budget, caps, BilPath::V2, BilTariff::XlDraft)
    }

    pub fn new_with_path(
        code: &[u8],
        entry: u32,
        budget: ResourceBudget,
        caps: Cap,
        path: BilPath,
    ) -> Result<Self, FaultKind> {
        Self::new_with_path_tariff(code, entry, budget, caps, path, BilTariff::Flat1)
    }

    /// Callers must not combine [`BilTariff::XlPulse`] with [`BilPath::V1`] (the slot refuses it).
    pub(crate) fn new_with_path_tariff(
        code: &[u8],
        entry: u32,
        budget: ResourceBudget,
        caps: Cap,
        path: BilPath,
        tariff: BilTariff,
    ) -> Result<Self, FaultKind> {
        debug_assert!(tariff == BilTariff::Flat1 || path == BilPath::V2);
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
            path,
            tariff,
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

    /// Bounds + budget check for an `n`-byte access (misaligned allowed, LE).
    fn mem_range(&mut self, addr: u32, n: usize) -> Result<usize, FaultKind> {
        let last = addr.checked_add(n as u32 - 1).ok_or(FaultKind::MemOob)?;
        self.account
            .note_addr(addr, &self.budget)
            .map_err(|_| FaultKind::MemOob)?;
        self.account
            .note_addr(last, &self.budget)
            .map_err(|_| FaultKind::MemOob)?;
        let a = addr as usize;
        if a.saturating_add(n) > self.mem.len() {
            return Err(FaultKind::MemOob);
        }
        Ok(a)
    }

    fn load_u8(&mut self, addr: u32) -> Result<u32, FaultKind> {
        let a = self.mem_range(addr, 1)?;
        Ok(self.mem[a] as u32)
    }

    fn load_u16(&mut self, addr: u32) -> Result<u32, FaultKind> {
        let a = self.mem_range(addr, 2)?;
        Ok(u16::from_le_bytes([self.mem[a], self.mem[a + 1]]) as u32)
    }

    fn load_word(&mut self, addr: u32) -> Result<u32, FaultKind> {
        let a = self.mem_range(addr, 4)?;
        Ok(u32::from_le_bytes([
            self.mem[a],
            self.mem[a + 1],
            self.mem[a + 2],
            self.mem[a + 3],
        ]))
    }

    fn store_bytes(&mut self, addr: u32, bytes: &[u8]) -> Result<(), FaultKind> {
        let a = self.mem_range(addr, bytes.len())?;
        self.mem[a..a + bytes.len()].copy_from_slice(bytes);
        Ok(())
    }

    /// One RV32I instruction. `Ok(None)` = continue, `Ok(Some)` = exit, `Err` = fault.
    ///
    /// Under `bilisa/2`, an undefined encoding reports `IllegalInsn(word)` (full 32-bit word)
    /// instead of V1's truncated `IllegalOpcode(opcode)`. `pc` is unchanged on any fault, so the
    /// faulting word is re-fetched from `pc`.
    pub fn step(&mut self) -> Result<Option<ExitReason>, FaultKind> {
        let r = self.step_inner();
        if self.path == BilPath::V2 {
            if let Err(FaultKind::IllegalOpcode(_)) = r {
                if let Ok(word) = self.fetch_insn() {
                    return Err(FaultKind::IllegalInsn(word));
                }
            }
        }
        r
    }

    fn step_inner(&mut self) -> Result<Option<ExitReason>, FaultKind> {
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
            OP_BRANCH => {
                let a = self.reg_read(rs1);
                let b = self.reg_read(rs2);
                let taken = match funct3 {
                    0 => a == b,                   // BEQ
                    1 => a != b,                   // BNE
                    4 => (a as i32) < (b as i32),  // BLT
                    5 => (a as i32) >= (b as i32), // BGE
                    6 => a < b,                    // BLTU
                    7 => a >= b,                   // BGEU
                    _ => return illegal(),
                };
                if taken {
                    set_pc!(pc.wrapping_add(imm_b(insn)));
                }
                self.pc = next_pc;
                Ok(None)
            }
            OP_LOAD => {
                let addr = self.reg_read(rs1).wrapping_add(imm_i(insn));
                let val = match funct3 {
                    0 => self.load_u8(addr)? as u8 as i8 as i32 as u32, // LB
                    1 => self.load_u16(addr)? as u16 as i16 as i32 as u32, // LH
                    2 => self.load_word(addr)?,                         // LW
                    4 => self.load_u8(addr)?,                           // LBU
                    5 => self.load_u16(addr)?,                          // LHU
                    _ => return illegal(),
                };
                self.reg_write(rd, val);
                self.pc = next_pc;
                Ok(None)
            }
            OP_STORE => {
                let addr = self.reg_read(rs1).wrapping_add(imm_s(insn));
                let val = self.reg_read(rs2);
                match funct3 {
                    0 => self.store_bytes(addr, &[val as u8])?, // SB
                    1 => self.store_bytes(addr, &(val as u16).to_le_bytes())?, // SH
                    2 => self.store_bytes(addr, &val.to_le_bytes())?, // SW
                    _ => return illegal(),
                }
                self.pc = next_pc;
                Ok(None)
            }
            OP_OP_IMM => {
                let a = self.reg_read(rs1);
                let imm = imm_i(insn);
                let val = match funct3 {
                    0 => a.wrapping_add(imm),                // ADDI
                    2 => ((a as i32) < (imm as i32)) as u32, // SLTI
                    3 => (a < imm) as u32,                   // SLTIU
                    4 => a ^ imm,                            // XORI
                    6 => a | imm,                            // ORI
                    7 => a & imm,                            // ANDI
                    // Shift-immediates: imm[11:5] is funct7; shamt = imm[4:0] (shamt>31 ⇒ funct7 bit0 set ⇒ illegal).
                    1 if funct7 == 0x00 => a << rs2, // SLLI
                    5 if funct7 == 0x00 => a >> rs2, // SRLI
                    5 if funct7 == 0x20 => ((a as i32) >> rs2) as u32, // SRAI
                    _ => return illegal(),
                };
                self.reg_write(rd, val);
                self.pc = next_pc;
                Ok(None)
            }
            OP_OP => {
                let a = self.reg_read(rs1);
                let b = self.reg_read(rs2);
                let sh = b & 0x1f;
                let val = match (funct7, funct3) {
                    (0x00, 0) => a.wrapping_add(b),                // ADD
                    (0x20, 0) => a.wrapping_sub(b),                // SUB
                    (0x00, 1) => a << sh,                          // SLL
                    (0x00, 2) => ((a as i32) < (b as i32)) as u32, // SLT
                    (0x00, 3) => (a < b) as u32,                   // SLTU
                    (0x00, 4) => a ^ b,                            // XOR
                    (0x00, 5) => a >> sh,                          // SRL
                    (0x20, 5) => ((a as i32) >> sh) as u32,        // SRA
                    (0x00, 6) => a | b,                            // OR
                    (0x00, 7) => a & b,                            // AND
                    _ => return illegal(),
                };
                self.reg_write(rd, val);
                self.pc = next_pc;
                Ok(None)
            }
            OP_MISC_MEM => {
                // FENCE → NOP (V1 stub). fence.i (funct3=1), fence.tso (fm=1000), pause are illegal.
                if funct3 != 0 || (insn >> 28) != 0 || insn == 0x0100_000f {
                    return illegal();
                }
                self.pc = next_pc;
                Ok(None)
            }
            OP_SYSTEM if funct3 == 0 => {
                // Only exact ECALL (0x00000073) / EBREAK (0x00100073): rd==x0, rs1==x0.
                match insn {
                    // ECALL: V1 stub → Halt; `bilisa/2` → typed fault (only EBREAK halts).
                    0x0000_0073 => match self.path {
                        BilPath::V1 => Ok(Some(ExitReason::Halt)),
                        BilPath::V2 => Err(FaultKind::EnvCall),
                    },
                    0x0010_0073 => Ok(Some(ExitReason::Halt)), // EBREAK
                    _ => illegal(),
                }
            }
            OP_SYSTEM => illegal(),
            OP_CUSTOM0 => {
                xl_gfx::execute(self, insn)?;
                self.pc = next_pc;
                Ok(None)
            }
            OP_CUSTOM1 => illegal(),
            OP_CUSTOM2 => {
                // `Some(exit)`: an XL surcharge overran `max_cycles` (tariff_id = 2 only).
                if let Some(exit) = xl_sys::step(self, funct3, funct7, rs1)? {
                    return Ok(Some(exit));
                }
                self.pc = next_pc;
                Ok(None)
            }
            // custom-3 Crucible control: `bilisa/2` only (V1 falls through to illegal).
            OP_CUSTOM3 if self.path == BilPath::V2 => xl_ctrl::execute(self, insn, next_pc),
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
        crate::wipe::wipe(&mut self.mem);
        crate::wipe::wipe(&mut self.out);
        self.out.clear();
        self.x = [0; 32];
        self.pc = 0;
        self.caps = Cap::None;
        self.account = BudgetAccount::default();
        self.xl_sys.wipe();
    }
}

/// A VM dropped without [`BilVm::zeroize`] still must not free guest data.
impl Drop for BilVm {
    fn drop(&mut self) {
        self.zeroize();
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

/// Packed RGBA8 expected from [`fixture_pack8_ebreak`] lanes `0.0, 0.5, 1.0, 0.25`.
pub const FIXTURE_PACK8_PACKED: u32 = 0x40ff_8000;

/// Self-contained `gfx.pack_rgba8` image (little-endian, 96 bytes, entry `0`).
///
/// Layout: code `0x00..0x10`, zero pad to `0x40`, descriptor `0x40..0x50`
/// (`base=0x50`, `len_elems=4`, `stride_bytes=0`, `width_bytes=4`), lanes `0x50..0x60`
/// (`f32` `0.0, 0.5, 1.0, 0.25`).
///
/// ```text
/// 0x00 lui  x1, 0              0x000000b7
/// 0x04 addi x1, x1, 64         0x04008093   ; x1 = descriptor addr
/// 0x08 pack_rgba8 x5, x1       0x0a00828b   ; custom-0 funct7=0000101
/// 0x0c ebreak                  0x00100073
/// ```
///
/// → Halt, `x5 == 0x40ff8000` (R=0x00, G=0x80, B=0xff, A=0x40), empty out.
pub fn fixture_pack8_ebreak() -> (u32, Vec<u8>) {
    const DESC: usize = 0x40;
    const LANES: usize = 0x50;
    let mut img = alloc::vec![0u8; LANES + 16];
    let insns: [u32; 4] = [0x0000_00b7, 0x0400_8093, 0x0a00_828b, 0x0010_0073];
    for (i, w) in insns.iter().enumerate() {
        img[i * 4..i * 4 + 4].copy_from_slice(&w.to_le_bytes());
    }
    let desc = [LANES as u32, 4, 0, 4];
    for (i, w) in desc.iter().enumerate() {
        img[DESC + i * 4..DESC + i * 4 + 4].copy_from_slice(&w.to_le_bytes());
    }
    for (i, lane) in [0.0f32, 0.5, 1.0, 0.25].iter().enumerate() {
        img[LANES + i * 4..LANES + i * 4 + 4].copy_from_slice(&lane.to_bits().to_le_bytes());
    }
    (0, img)
}

pub fn demo_pack8_spec() -> RatifySpec {
    RatifySpec {
        allowed_exits: &[ExitReason::Halt],
        max_cycles: 64,
        max_out_bytes: 8,
        required_caps_ceiling: Cap::Compute,
        out_predicate: OutPred::ExactBytes(b""),
    }
}

/// Packed RGBA8 expected from [`fixture_dotpack_ebreak`]: four lanes of `0.5` → `0x80` each.
pub const FIXTURE_DOTPACK_PACKED: u32 = 0x8080_8080;

/// Self-contained `dot4` → `sw` ×4 → `pack_rgba8` image (little-endian, 160 bytes, entry `0`).
///
/// Layout: code `0x00..0x3C` (15 insns, zero pad to `0x40`); descriptors A/B/P at
/// `0x40/0x50/0x60` (`len_elems=4`, `stride_bytes=0`, `width_bytes=4`) with bases
/// `0x70/0x80/0x90`; lanes A `1,0,0,0`, B `0.5,0,0,0`, P zero (filled by SW at runtime).
///
/// ```text
/// 0x00 lui  x1, 0              0x000000b7
/// 0x04 addi x1, x1, 0x40       0x04008093   ; x1 = desc A
/// 0x08 lui  x2, 0              0x00000137
/// 0x0c addi x2, x2, 0x50       0x05010113   ; x2 = desc B
/// 0x10 dot4 x6, x1, x2         0x0220830b   ; custom-0 funct7=0000001
/// 0x14 lui  x3, 0              0x000001b7
/// 0x18 addi x3, x3, 0x90       0x09018193   ; x3 = pack lane base
/// 0x1c sw   x6, 0(x3)          0x0061a023
/// 0x20 sw   x6, 4(x3)          0x0061a223
/// 0x24 sw   x6, 8(x3)          0x0061a423
/// 0x28 sw   x6, 12(x3)         0x0061a623
/// 0x2c lui  x1, 0              0x000000b7
/// 0x30 addi x1, x1, 0x60       0x06008093   ; x1 = desc P
/// 0x34 pack_rgba8 x5, x1       0x0a00828b   ; custom-0 funct7=0000101
/// 0x38 ebreak                  0x00100073
/// ```
///
/// → Halt, `x6 == 0.5f32.to_bits()`, `x5 == 0x80808080`, empty out, 15 cycles.
pub fn fixture_dotpack_ebreak() -> (u32, Vec<u8>) {
    const DESC_A: usize = 0x40;
    const LANES_A: usize = 0x70;
    const LANES_B: usize = 0x80;
    const LANES_P: usize = 0x90;
    let mut img = alloc::vec![0u8; 0xA0];
    let insns: [u32; 15] = [
        0x0000_00b7,
        0x0400_8093,
        0x0000_0137,
        0x0501_0113,
        0x0220_830b,
        0x0000_01b7,
        0x0901_8193,
        0x0061_a023,
        0x0061_a223,
        0x0061_a423,
        0x0061_a623,
        0x0000_00b7,
        0x0600_8093,
        0x0a00_828b,
        0x0010_0073,
    ];
    for (i, w) in insns.iter().enumerate() {
        img[i * 4..i * 4 + 4].copy_from_slice(&w.to_le_bytes());
    }
    for (n, base) in [LANES_A, LANES_B, LANES_P].iter().enumerate() {
        let desc = [*base as u32, 4, 0, 4];
        for (i, w) in desc.iter().enumerate() {
            let o = DESC_A + n * 0x10 + i * 4;
            img[o..o + 4].copy_from_slice(&w.to_le_bytes());
        }
    }
    for (i, lane) in [1.0f32, 0.0, 0.0, 0.0].iter().enumerate() {
        img[LANES_A + i * 4..LANES_A + i * 4 + 4].copy_from_slice(&lane.to_bits().to_le_bytes());
    }
    for (i, lane) in [0.5f32, 0.0, 0.0, 0.0].iter().enumerate() {
        img[LANES_B + i * 4..LANES_B + i * 4 + 4].copy_from_slice(&lane.to_bits().to_le_bytes());
    }
    (0, img)
}

pub fn demo_dotpack_spec() -> RatifySpec {
    RatifySpec {
        allowed_exits: &[ExitReason::Halt],
        max_cycles: 64,
        max_out_bytes: 8,
        required_caps_ceiling: Cap::Compute,
        out_predicate: OutPred::ExactBytes(b""),
    }
}

/// [`fixture_dotpack_ebreak`] for `bilisa/2`, emitting both results: the `ebreak` becomes a jump
/// to a tail that writes `x6` (dot product) and `x5` (packed pixel) with `bil.out_buf`, so the
/// computed values are part of the ratified output.
pub fn fixture_dotpack_out_ebreak() -> (u32, Vec<u8>) {
    let (entry, mut img) = fixture_dotpack_ebreak();
    // jal x0, +0x68: from the old `ebreak` at 0x38 to the tail at 0xA0.
    img[0x38..0x3C].copy_from_slice(&0x0680_006f_u32.to_le_bytes());
    let tail: [u32; 6] = [
        0x0900_0393, // addi x7, x0, 0x90
        0x0063_a023, // sw x6, 0(x7)
        0x0053_a223, // sw x5, 4(x7)
        0x0080_0413, // addi x8, x0, 8
        0x0683_807b, // bil.out_buf x7, x8
        0x0010_0073, // ebreak
    ];
    for w in tail {
        img.extend_from_slice(&w.to_le_bytes());
    }
    (entry, img)
}

/// Pass policy for [`fixture_dotpack_out_ebreak`]: `0.5f32` then `0x8080_8080`.
pub fn demo_dotpack_out_spec() -> RatifySpec {
    RatifySpec {
        allowed_exits: &[ExitReason::Halt],
        max_cycles: 128,
        max_out_bytes: 8,
        required_caps_ceiling: Cap::IoOutBounded,
        out_predicate: OutPred::ExactBytes(&[0x00, 0x00, 0x00, 0x3f, 0x80, 0x80, 0x80, 0x80]),
    }
}

impl xl_host::XlHost for BilVm {
    fn xl_reg(&self, r: usize) -> u64 {
        self.reg_read(r) as u64
    }

    fn xl_set_reg32(&mut self, rd: usize, v: u32) {
        if rd != 0 {
            self.x[rd] = v;
        }
    }

    fn xl_load_u32(&mut self, addr: u64) -> Result<u32, FaultKind> {
        self.load_word(xl_host::addr32(addr)?)
    }

    fn xl_load_u8(&mut self, addr: u64) -> Result<u8, FaultKind> {
        Ok(self.load_u8(xl_host::addr32(addr)?)? as u8)
    }

    fn xl_store(&mut self, addr: u64, bytes: &[u8]) -> Result<(), FaultKind> {
        self.store_bytes(xl_host::addr32(addr)?, bytes)
    }

    fn xl_sys(&mut self) -> &mut xl_sys::XlSysState {
        &mut self.xl_sys
    }

    fn xl_charge_cycles(&mut self, extra: u64) -> Option<ExitReason> {
        if extra == 0 {
            return None;
        }
        match self.account.charge_cycles(extra, &self.budget) {
            Ok(()) => None,
            Err(BudgetError::CyclesExceeded { .. }) => Some(ExitReason::BudgetExceeded),
            Err(_) => unreachable!(),
        }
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
    fn fixture_pack8_runs_halt_x5_packed() {
        let (entry, code) = fixture_pack8_ebreak();
        assert_eq!(entry, 0);
        assert_eq!(code.len(), 96);
        let mut vm = BilVm::new(&code, entry, demo_budget(), Cap::Compute).expect("new");
        let res = vm.run();
        assert_eq!(res.exit, ExitReason::Halt);
        assert_eq!(res.cycles, 4);
        assert_eq!(vm.x[1], 0x40);
        assert_eq!(vm.x[5], FIXTURE_PACK8_PACKED);
        assert!(res.out.is_empty());
        assert!(matches!(
            chamber_ratify(&res, &demo_pack8_spec()),
            crate::chamber::ChamberDecision::Ratified { .. }
        ));
    }

    #[test]
    fn fixture_dotpack_runs_halt_x5_packed_x6_dot() {
        let (entry, code) = fixture_dotpack_ebreak();
        assert_eq!(entry, 0);
        assert_eq!(code.len(), 0xA0);
        let mut vm = BilVm::new(&code, entry, demo_budget(), Cap::Compute).expect("new");
        let res = vm.run();
        assert_eq!(res.exit, ExitReason::Halt);
        assert_eq!(res.cycles, 15);
        assert_eq!(vm.x[6], 0.5f32.to_bits());
        assert_eq!(vm.x[5], FIXTURE_DOTPACK_PACKED);
        assert!(res.out.is_empty());
        assert!(matches!(
            chamber_ratify(&res, &demo_dotpack_spec()),
            crate::chamber::ChamberDecision::Ratified { .. }
        ));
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
        assert!(matches!(
            decision,
            crate::chamber::ChamberDecision::Ratified { .. }
        ));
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

    // --- tiny encoders (host-test only) ---
    const EBREAK: u32 = 0x0010_0073;

    fn enc_i(op: u32, f3: u32, rd: u32, rs1: u32, imm: i32) -> u32 {
        ((imm as u32 & 0xfff) << 20) | (rs1 << 15) | (f3 << 12) | (rd << 7) | op
    }
    fn enc_s(f3: u32, rs1: u32, rs2: u32, imm: i32) -> u32 {
        let i = imm as u32 & 0xfff;
        ((i >> 5) << 25) | (rs2 << 20) | (rs1 << 15) | (f3 << 12) | ((i & 0x1f) << 7) | OP_STORE
    }
    fn enc_b(f3: u32, rs1: u32, rs2: u32, imm: i32) -> u32 {
        let i = imm as u32;
        (((i >> 12) & 1) << 31)
            | (((i >> 5) & 0x3f) << 25)
            | (rs2 << 20)
            | (rs1 << 15)
            | (f3 << 12)
            | (((i >> 1) & 0xf) << 8)
            | (((i >> 11) & 1) << 7)
            | OP_BRANCH
    }
    fn enc_r(f7: u32, f3: u32, rd: u32, rs1: u32, rs2: u32) -> u32 {
        (f7 << 25) | (rs2 << 20) | (rs1 << 15) | (f3 << 12) | (rd << 7) | OP_OP
    }
    fn addi(rd: u32, rs1: u32, imm: i32) -> u32 {
        enc_i(OP_OP_IMM, 0, rd, rs1, imm)
    }
    fn lui(rd: u32, imm20: u32) -> u32 {
        (imm20 << 12) | (rd << 7) | OP_LUI
    }
    fn words(w: &[u32]) -> Vec<u8> {
        let mut v = Vec::new();
        for x in w {
            v.extend_from_slice(&x.to_le_bytes());
        }
        v
    }
    fn vm_for(prog: &[u32]) -> BilVm {
        let code = words(prog);
        BilVm::new(&code, 0, ResourceBudget::new(256, 8, 1), Cap::Compute).expect("new")
    }
    fn run_ok(prog: &[u32]) -> BilVm {
        let mut vm = vm_for(prog);
        let res = vm.run();
        assert_eq!(res.exit, ExitReason::Halt, "prog {:x?}", prog);
        vm
    }
    fn run_fault(prog: &[u32]) -> ExitReason {
        vm_for(prog).run().exit
    }

    // --- branches ---
    #[test]
    fn blt_taken_signed_skips_next() {
        // x1=-1, x2=1; blt x1,x2,+8 (skip addi x3,42); ebreak
        let vm = run_ok(&[
            addi(1, 0, -1),
            addi(2, 0, 1),
            enc_b(4, 1, 2, 8),
            addi(3, 0, 42),
            EBREAK,
        ]);
        assert_eq!(vm.x[3], 0);
    }

    #[test]
    fn bltu_not_taken_when_signed_negative_is_large_unsigned() {
        let vm = run_ok(&[
            addi(1, 0, -1),
            addi(2, 0, 1),
            enc_b(6, 1, 2, 8), // bltu: 0xffffffff < 1 false
            addi(3, 0, 42),
            EBREAK,
        ]);
        assert_eq!(vm.x[3], 42);
    }

    #[test]
    fn bge_and_bgeu_taken() {
        let vm = run_ok(&[
            addi(1, 0, -1),
            addi(2, 0, -1),
            enc_b(5, 1, 2, 8), // bge equal → taken
            addi(3, 0, 1),
            enc_b(7, 1, 0, 8), // bgeu 0xffffffff >= 0 → taken
            addi(4, 0, 1),
            EBREAK,
        ]);
        assert_eq!((vm.x[3], vm.x[4]), (0, 0));
    }

    #[test]
    fn branch_funct3_2_illegal() {
        assert!(matches!(
            run_fault(&[enc_b(2, 0, 0, 8), EBREAK]),
            ExitReason::Fault(FaultKind::IllegalOpcode(0x63))
        ));
    }

    // --- loads / stores ---
    #[test]
    fn sh_then_lh_lhu_sign_and_zero_extend() {
        let vm = run_ok(&[
            lui(1, 0xffff8),            // x1 = 0xffff8000
            addi(2, 0, 0x100),          // base
            enc_s(1, 2, 1, 0),          // sh x1, 0(x2) → 0x8000
            enc_i(OP_LOAD, 1, 3, 2, 0), // lh
            enc_i(OP_LOAD, 5, 4, 2, 0), // lhu
            EBREAK,
        ]);
        assert_eq!(vm.x[3], 0xffff_8000);
        assert_eq!(vm.x[4], 0x0000_8000);
        assert_eq!(&vm.mem[0x100..0x104], &[0x00, 0x80, 0, 0]);
    }

    #[test]
    fn sb_then_lb_lbu_sign_and_zero_extend() {
        let vm = run_ok(&[
            addi(1, 0, -2), // 0xfffffffe
            addi(2, 0, 0x100),
            enc_s(0, 2, 1, 3),          // sb x1, 3(x2) → 0xfe
            enc_i(OP_LOAD, 0, 3, 2, 3), // lb
            enc_i(OP_LOAD, 4, 4, 2, 3), // lbu
            EBREAK,
        ]);
        assert_eq!(vm.x[3], 0xffff_fffe);
        assert_eq!(vm.x[4], 0xfe);
        assert_eq!(vm.mem[0x103], 0xfe);
        assert_eq!(vm.mem[0x102], 0);
    }

    #[test]
    fn misaligned_halfword_and_word_are_allowed_le() {
        // Policy (bilisa-rv32i.md §3): misaligned access allowed, little-endian.
        let vm = run_ok(&[
            addi(1, 0, 0x7ab),
            addi(2, 0, 0x101),
            enc_s(1, 2, 1, 0),          // sh at odd addr
            enc_i(OP_LOAD, 1, 3, 2, 0), // lh at odd addr
            enc_s(2, 2, 1, 4),          // sw at 0x105
            enc_i(OP_LOAD, 2, 4, 2, 4), // lw at 0x105
            EBREAK,
        ]);
        assert_eq!(vm.x[3], 0x7ab);
        assert_eq!(vm.x[4], 0x7ab);
        assert_eq!(&vm.mem[0x101..0x103], &[0xab, 0x07]);
    }

    #[test]
    fn lh_sh_oob_fault() {
        // base = PAGE_SIZE (one past end of 1-page mem); -1 offset → halfword straddles end.
        let base = lui(2, (PAGE_SIZE as u32) >> 12);
        assert_eq!(
            run_fault(&[base, enc_i(OP_LOAD, 1, 3, 2, -1), EBREAK]),
            ExitReason::Fault(FaultKind::MemOob)
        );
        assert_eq!(
            run_fault(&[base, enc_s(1, 2, 0, -1), EBREAK]),
            ExitReason::Fault(FaultKind::MemOob)
        );
    }

    #[test]
    fn load_funct3_3_and_6_illegal_store_funct3_3_illegal() {
        for f3 in [3u32, 6, 7] {
            assert!(matches!(
                run_fault(&[enc_i(OP_LOAD, f3, 1, 0, 0), EBREAK]),
                ExitReason::Fault(FaultKind::IllegalOpcode(0x03))
            ));
        }
        assert!(matches!(
            run_fault(&[enc_s(3, 0, 0, 0), EBREAK]),
            ExitReason::Fault(FaultKind::IllegalOpcode(0x23))
        ));
    }

    // --- OP-IMM ---
    #[test]
    fn slti_sltiu_signed_vs_unsigned() {
        let vm = run_ok(&[
            addi(1, 0, -1),
            enc_i(OP_OP_IMM, 2, 2, 1, 0),  // slti x2,x1,0 → 1
            enc_i(OP_OP_IMM, 3, 3, 1, 0),  // sltiu x3,x1,0 → 0
            enc_i(OP_OP_IMM, 3, 4, 0, -1), // sltiu x4,x0,-1 → 0 < 0xffffffff → 1
            EBREAK,
        ]);
        assert_eq!((vm.x[2], vm.x[3], vm.x[4]), (1, 0, 1));
    }

    #[test]
    fn xori_ori_andi() {
        let vm = run_ok(&[
            addi(1, 0, 0x0f0),
            enc_i(OP_OP_IMM, 4, 2, 1, -1),    // xori -1 → ~x1
            enc_i(OP_OP_IMM, 6, 3, 1, 0x00f), // ori
            enc_i(OP_OP_IMM, 7, 4, 1, 0x0ff), // andi
            EBREAK,
        ]);
        assert_eq!(vm.x[2], !0x0f0u32);
        assert_eq!(vm.x[3], 0x0ff);
        assert_eq!(vm.x[4], 0x0f0);
    }

    #[test]
    fn slli_srli_srai() {
        let vm = run_ok(&[
            addi(1, 0, 1),
            enc_i(OP_OP_IMM, 1, 2, 1, 31), // slli x2,x1,31 → 0x80000000
            enc_i(OP_OP_IMM, 5, 3, 2, 31), // srli → 1
            enc_i(OP_OP_IMM, 5, 4, 2, 31 | 0x400), // srai → 0xffffffff
            EBREAK,
        ]);
        assert_eq!(vm.x[2], 0x8000_0000);
        assert_eq!(vm.x[3], 1);
        assert_eq!(vm.x[4], 0xffff_ffff);
    }

    #[test]
    fn shift_imm_shamt_over_31_or_bad_funct7_illegal() {
        for insn in [
            enc_i(OP_OP_IMM, 1, 1, 1, 32),         // slli shamt=32
            enc_i(OP_OP_IMM, 5, 1, 1, 32),         // srli shamt=32
            enc_i(OP_OP_IMM, 5, 1, 1, 32 | 0x400), // srai shamt=32
            enc_i(OP_OP_IMM, 1, 1, 1, 0x400),      // slli with funct7=0x20
            enc_i(OP_OP_IMM, 5, 1, 1, 0x200),      // srli with bad funct7
        ] {
            assert!(
                matches!(
                    run_fault(&[insn, EBREAK]),
                    ExitReason::Fault(FaultKind::IllegalOpcode(0x13))
                ),
                "insn {insn:08x}"
            );
        }
    }

    // --- OP ---
    #[test]
    fn sll_srl_sra_use_low_5_bits_of_rs2() {
        let vm = run_ok(&[
            lui(1, 0x80000),         // x1 = 0x80000000
            addi(2, 0, 33),          // shamt = 33 & 31 = 1
            enc_r(0x00, 5, 3, 1, 2), // srl → 0x40000000
            enc_r(0x20, 5, 4, 1, 2), // sra → 0xc0000000
            addi(5, 0, 1),
            enc_r(0x00, 1, 6, 5, 2), // sll 1<<1 = 2
            EBREAK,
        ]);
        assert_eq!(vm.x[3], 0x4000_0000);
        assert_eq!(vm.x[4], 0xc000_0000);
        assert_eq!(vm.x[6], 2);
    }

    #[test]
    fn slt_sltu_register() {
        let vm = run_ok(&[
            addi(1, 0, -1),
            addi(2, 0, 1),
            enc_r(0, 2, 3, 1, 2), // slt: -1 < 1 → 1
            enc_r(0, 3, 4, 1, 2), // sltu: big < 1 → 0
            EBREAK,
        ]);
        assert_eq!((vm.x[3], vm.x[4]), (1, 0));
    }

    #[test]
    fn op_bad_funct7_illegal() {
        for insn in [
            enc_r(0x01, 0, 1, 1, 1), // would-be MUL (M excluded)
            enc_r(0x20, 1, 1, 1, 1), // sll with funct7=0x20
            enc_r(0x20, 4, 1, 1, 1), // xor with funct7=0x20
            enc_r(0x20, 2, 1, 1, 1), // slt with funct7=0x20
            enc_r(0x40, 0, 1, 1, 1),
        ] {
            assert!(
                matches!(
                    run_fault(&[insn, EBREAK]),
                    ExitReason::Fault(FaultKind::IllegalOpcode(0x33))
                ),
                "insn {insn:08x}"
            );
        }
    }

    // --- system / fence ---
    #[test]
    fn fence_is_nop_ecall_ebreak_halt() {
        let vm = run_ok(&[0x0ff0_000f, addi(1, 0, 7), EBREAK]); // fence iorw,iorw
        assert_eq!(vm.x[1], 7);
        let vm = run_ok(&[addi(1, 0, 9), 0x0000_0073]); // ecall → Halt (stub)
        assert_eq!(vm.x[1], 9);
    }

    #[test]
    fn malformed_system_encodings_illegal() {
        for insn in [
            0x0000_00f3, // ecall with rd=x1
            0x0010_00f3, // ebreak with rd=x1
            0x0000_8073, // ecall with rs1=x1
            0x0010_8073, // ebreak with rs1=x1
            0x0020_0073, // imm=2 (uret-like)
            0x3020_0073, // mret
        ] {
            assert!(
                matches!(
                    run_fault(&[insn, EBREAK]),
                    ExitReason::Fault(FaultKind::IllegalOpcode(0x73))
                ),
                "insn {insn:08x}"
            );
        }
    }

    #[test]
    fn fence_i_fence_tso_pause_illegal() {
        for insn in [0x0000_100f, 0x8330_000f, 0x0100_000f] {
            assert!(
                matches!(
                    run_fault(&[insn, EBREAK]),
                    ExitReason::Fault(FaultKind::IllegalOpcode(0x0f))
                ),
                "insn {insn:08x}"
            );
        }
    }

    #[test]
    fn compressed_16bit_encoding_illegal() {
        // low 2 bits != 0b11 → RVC; V1 has no C.
        assert!(matches!(
            run_fault(&[0x0000_4501, EBREAK]), // c.li a0,0
            ExitReason::Fault(FaultKind::IllegalOpcode(_))
        ));
    }

    // --- bilisa/2: custom-3 Crucible control + ECALL fault ---
    const ECALL: u32 = 0x0000_0073;

    /// `bil.weaken <cap>`: funct7=1 (imm[11:5]), Cap byte in the rs2 slot (imm[4:0]).
    fn bil_weaken(cap: u32) -> u32 {
        (1 << 25) | (cap << 20) | OP_CUSTOM3
    }
    /// `bil.out rs1`.
    fn bil_out(rs1: u32) -> u32 {
        (2 << 25) | (rs1 << 15) | OP_CUSTOM3
    }
    /// `bil.out_buf rs1(ptr), rs2(len)`.
    fn bil_out_buf(rs1: u32, rs2: u32) -> u32 {
        (3 << 25) | (rs2 << 20) | (rs1 << 15) | OP_CUSTOM3
    }

    fn vm2(prog: &[u32], caps: Cap, budget: ResourceBudget) -> BilVm {
        BilVm::new_v2(&words(prog), 0, budget, caps).expect("new_v2")
    }
    fn run2(prog: &[u32], caps: Cap) -> (BilVm, EnclaveResult) {
        let mut vm = vm2(prog, caps, ResourceBudget::new(256, 8, 1));
        let res = vm.run();
        (vm, res)
    }

    #[test]
    fn v2_constants_and_path() {
        assert_eq!(PATH_TAG, "bilisa");
        assert_eq!(PATH_TAG_V2, "bilisa/2");
        let code = words(&[EBREAK]);
        let b = ResourceBudget::new(8, 8, 1);
        assert_eq!(BilVm::new(&code, 0, b, Cap::Compute).unwrap().path, BilPath::V1);
        assert_eq!(BilVm::new_v2(&code, 0, b, Cap::Compute).unwrap().path, BilPath::V2);
        // Encodings pinned in docs/isa/bilisa-rv32i.md §7.1.
        assert_eq!(bil_weaken(1), 0x0210_007b);
    }

    #[test]
    fn v2_ecall_is_envcall_ebreak_halts() {
        let (_, res) = run2(&[addi(1, 0, 9), ECALL], Cap::Compute);
        assert_eq!(res.exit, ExitReason::Fault(FaultKind::EnvCall));
        let (vm, res) = run2(&[addi(1, 0, 9), EBREAK], Cap::Compute);
        assert_eq!(res.exit, ExitReason::Halt);
        assert_eq!(vm.x[1], 9);
    }

    #[test]
    fn v1_ecall_still_halts_and_custom3_still_illegal() {
        // V1 frozen: ECALL → Halt, custom-3 → IllegalOpcode(0x7b).
        let vm = run_ok(&[addi(1, 0, 9), ECALL]);
        assert_eq!(vm.x[1], 9);
        assert_eq!(
            run_fault(&[bil_weaken(1), EBREAK]),
            ExitReason::Fault(FaultKind::IllegalOpcode(0x7b))
        );
        assert_eq!(
            run_fault(&[bil_out(0), EBREAK]),
            ExitReason::Fault(FaultKind::IllegalOpcode(0x7b))
        );
    }

    #[test]
    fn v2_illegal_reports_full_word() {
        for w in [0x0000_0000u32, enc_r(0x01, 0, 1, 1, 1), 0x0020_0073, 0x0000_4501] {
            let (_, res) = run2(&[w, EBREAK], Cap::Compute);
            assert_eq!(res.exit, ExitReason::Fault(FaultKind::IllegalInsn(w)), "{w:08x}");
        }
        // Unknown XL_GFX funct7 is re-tagged too.
        let xl = (0x7f << 25) | 0x0b;
        let (_, res) = run2(&[xl, EBREAK], Cap::Compute);
        assert_eq!(res.exit, ExitReason::Fault(FaultKind::IllegalInsn(xl)));
    }

    #[test]
    fn v2_custom1_stays_illegal() {
        let w = (1 << 25) | OP_CUSTOM1;
        let (_, res) = run2(&[w, EBREAK], Cap::Compute);
        assert_eq!(res.exit, ExitReason::Fault(FaultKind::IllegalInsn(w)));
        assert_eq!(
            run_fault(&[w, EBREAK]),
            ExitReason::Fault(FaultKind::IllegalOpcode(0x2b))
        );
    }

    #[test]
    fn bil_weaken_compute_ok_and_ratchets() {
        let (vm, res) = run2(&[bil_weaken(1), EBREAK], Cap::IoOutBounded);
        assert_eq!(res.exit, ExitReason::Halt);
        assert_eq!(vm.caps, Cap::Compute);
        assert_eq!(res.caps_at_exit, Cap::Compute);
        // Weaken to the same level is allowed (non-strict ratchet).
        let (_, res) = run2(&[bil_weaken(2), EBREAK], Cap::IoOutBounded);
        assert_eq!(res.exit, ExitReason::Halt);
    }

    #[test]
    fn bil_weaken_strengthen_or_unknown_is_missing_cap() {
        let (vm, res) = run2(&[bil_weaken(2), EBREAK], Cap::Compute);
        assert_eq!(res.exit, ExitReason::Fault(FaultKind::MissingCap));
        assert_eq!(vm.caps, Cap::Compute);
        for unknown in [3u32, 31] {
            let (_, res) = run2(&[bil_weaken(unknown), EBREAK], Cap::IoOutBounded);
            assert_eq!(res.exit, ExitReason::Fault(FaultKind::MissingCap), "cap {unknown}");
        }
    }

    #[test]
    fn bil_weaken_to_none_faults_next_step() {
        let (vm, res) = run2(&[bil_weaken(0), EBREAK], Cap::IoOutBounded);
        assert_eq!(vm.caps, Cap::None);
        assert_eq!(res.exit, ExitReason::Fault(FaultKind::MissingCap));
        assert_eq!(res.cycles, 2);
    }

    #[test]
    fn bil_out_needs_io_cap() {
        let (_, res) = run2(&[addi(5, 0, 0x41), bil_out(5), EBREAK], Cap::Compute);
        assert_eq!(res.exit, ExitReason::Fault(FaultKind::MissingCap));
        assert!(res.out.is_empty());
    }

    #[test]
    fn bil_out_appends_low_byte() {
        // 0x141 & 0xff = 0x41 ('A'); x0 as source emits 0x00.
        let (vm, res) = run2(
            &[addi(5, 0, 0x141), bil_out(5), bil_out(0), bil_weaken(1), EBREAK],
            Cap::IoOutBounded,
        );
        assert_eq!(res.exit, ExitReason::Halt);
        assert_eq!(res.out, alloc::vec![0x41, 0x00]);
        assert_eq!(vm.account.out_bytes, 2);
        assert_eq!(res.out_digest, sha256(&[0x41, 0x00]));
    }

    #[test]
    fn bil_out_overflow_charges_first() {
        let mut vm = vm2(
            &[bil_out(0), bil_out(0), EBREAK],
            Cap::IoOutBounded,
            ResourceBudget::new(16, 1, 1),
        );
        let res = vm.run();
        assert_eq!(res.exit, ExitReason::Fault(FaultKind::OutOverflow));
        assert_eq!(res.out.len(), 1);
        // max_out_bytes = 0 → first out already overflows.
        let mut vm = vm2(&[bil_out(0), EBREAK], Cap::IoOutBounded, ResourceBudget::new(16, 0, 1));
        let res = vm.run();
        assert_eq!(res.exit, ExitReason::Fault(FaultKind::OutOverflow));
        assert!(res.out.is_empty());
    }

    /// `prog` words, zero pad to 0x80, then `data` at 0x80.
    fn image_with_data(prog: &[u32], data: &[u8]) -> Vec<u8> {
        let mut img = words(prog);
        assert!(img.len() <= 0x80);
        img.resize(0x80, 0);
        img.extend_from_slice(data);
        img
    }
    fn run_img2(img: &[u8], caps: Cap, max_out: u32) -> EnclaveResult {
        BilVm::new_v2(img, 0, ResourceBudget::new(64, max_out, 1), caps)
            .expect("new_v2")
            .run()
    }

    #[test]
    fn bil_out_buf_copies_exact_bytes() {
        let img = image_with_data(
            &[addi(1, 0, 0x80), addi(2, 0, 3), bil_out_buf(1, 2), bil_weaken(1), EBREAK],
            b"OK\n",
        );
        let res = run_img2(&img, Cap::IoOutBounded, 8);
        assert_eq!(res.exit, ExitReason::Halt);
        assert_eq!(res.out, b"OK\n");
        assert_eq!(res.out_digest, sha256(b"OK\n"));
    }

    #[test]
    fn bil_out_buf_len_zero_is_noop() {
        // Even an out-of-range ptr is fine for len = 0.
        let img = image_with_data(&[lui(1, 0xfffff), bil_out_buf(1, 0), EBREAK], b"");
        let res = run_img2(&img, Cap::IoOutBounded, 0);
        assert_eq!(res.exit, ExitReason::Halt);
        assert!(res.out.is_empty());
    }

    #[test]
    fn bil_out_buf_needs_io_cap() {
        let img = image_with_data(
            &[addi(1, 0, 0x80), addi(2, 0, 1), bil_out_buf(1, 2), EBREAK],
            b"x",
        );
        let res = run_img2(&img, Cap::Compute, 8);
        assert_eq!(res.exit, ExitReason::Fault(FaultKind::MissingCap));
        assert!(res.out.is_empty());
    }

    #[test]
    fn bil_out_buf_overflow_is_all_or_nothing() {
        // 3 bytes fit (max 4); the second 3-byte copy overflows and appends nothing.
        let img = image_with_data(
            &[
                addi(1, 0, 0x80),
                addi(2, 0, 3),
                bil_out_buf(1, 2),
                bil_out_buf(1, 2),
                EBREAK,
            ],
            b"abc",
        );
        let res = run_img2(&img, Cap::IoOutBounded, 4);
        assert_eq!(res.exit, ExitReason::Fault(FaultKind::OutOverflow));
        assert_eq!(res.out, b"abc");
        // Single copy larger than the whole budget appends nothing at all.
        let img = image_with_data(
            &[addi(1, 0, 0x80), addi(2, 0, 3), bil_out_buf(1, 2), EBREAK],
            b"abc",
        );
        let res = run_img2(&img, Cap::IoOutBounded, 2);
        assert_eq!(res.exit, ExitReason::Fault(FaultKind::OutOverflow));
        assert!(res.out.is_empty());
    }

    #[test]
    fn bil_out_buf_oob_is_mem_oob_and_appends_nothing() {
        // ptr = 4095, len = 2 straddles the 1-page arena end.
        let img = image_with_data(
            &[lui(1, 1), addi(1, 1, -1), addi(2, 0, 2), bil_out_buf(1, 2), EBREAK],
            b"",
        );
        let res = run_img2(&img, Cap::IoOutBounded, 8);
        assert_eq!(res.exit, ExitReason::Fault(FaultKind::MemOob));
        assert!(res.out.is_empty());
        // Huge len: charge fails first → OutOverflow (charge-first ordering).
        let img = image_with_data(
            &[addi(1, 0, 0x80), addi(2, 0, -1), bil_out_buf(1, 2), EBREAK],
            b"",
        );
        let res = run_img2(&img, Cap::IoOutBounded, 8);
        assert_eq!(res.exit, ExitReason::Fault(FaultKind::OutOverflow));
    }

    #[test]
    fn custom3_illegal_funct7_funct3_rd_and_operand_fields() {
        let bad = [
            (4u32 << 25) | OP_CUSTOM3,            // unknown funct7
            (0x7f << 25) | OP_CUSTOM3,            // unknown funct7
            bil_out(0) | (1 << 12),               // funct3 != 0
            bil_out(0) | (1 << 7),                // rd != x0
            bil_weaken(1) | (1 << 7),             // rd != x0
            bil_weaken(1) | (1 << 15),            // weaken with rs1 != x0
            bil_out(5) | (1 << 20),               // out with rs2 != x0
            (0 << 25) | OP_CUSTOM3,               // funct7 = 0
        ];
        for w in bad {
            let (_, res) = run2(&[w, EBREAK], Cap::IoOutBounded);
            assert_eq!(res.exit, ExitReason::Fault(FaultKind::IllegalInsn(w)), "{w:08x}");
        }
    }

    #[test]
    fn crucible_workload_shape_out_weaken_ebreak() {
        // Idiomatic sealed-job tail: emit, drop to Compute, EBREAK; ceiling Compute ratifies.
        let (_, res) = run2(
            &[addi(5, 0, 0x2a), bil_out(5), bil_weaken(1), EBREAK],
            Cap::IoOutBounded,
        );
        let spec = RatifySpec {
            allowed_exits: &[ExitReason::Halt],
            max_cycles: 16,
            max_out_bytes: 8,
            required_caps_ceiling: Cap::Compute,
            out_predicate: OutPred::ExactBytes(b"\x2a"),
        };
        assert!(matches!(
            crate::chamber::chamber_ratify(&res, &spec),
            crate::chamber::ChamberDecision::Ratified { .. }
        ));
        // Forgetting to weaken violates the Compute ceiling.
        let (_, res) = run2(&[addi(5, 0, 0x2a), bil_out(5), EBREAK], Cap::IoOutBounded);
        assert!(matches!(
            crate::chamber::chamber_ratify(&res, &spec),
            crate::chamber::ChamberDecision::Reject { .. }
        ));
    }

    #[test]
    fn bil1_header_word_is_not_an_instruction() {
        // Documents the future-image-magic rule (bilisa-rv32i.md §3): `BIL1` can never execute.
        let hdr = u32::from_le_bytes(*b"BIL1");
        assert_eq!(hdr, 0x314c_4942);
        assert_eq!(
            run_fault(&[hdr, EBREAK]),
            ExitReason::Fault(FaultKind::IllegalOpcode(0x42))
        );
        let (_, res) = run2(&[hdr, EBREAK], Cap::Compute);
        assert_eq!(res.exit, ExitReason::Fault(FaultKind::IllegalInsn(hdr)));
    }
}
