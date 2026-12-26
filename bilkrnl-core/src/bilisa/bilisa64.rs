//! **DRAFT / UNSEALED** `bilisa64/draft` — RV64I soft-emulation skeleton.
//!
//! This is *not* the sealed `bilisa64/` product path (that is an M6 ~2027 go/no-go ADR gate,
//! `docs/roadmap/3a-bilisa-crucible-evolution.md`). It exists so RV64 semantics can be soft-emulated
//! and iterated now. Nothing here is frozen: encodings, fault mapping, and the `BKART64D` framing
//! below may change without a version bump. Sealed `bilisa` / `bilisa/2`, SoftISA and every
//! `v2_*` golden are untouched; digests cannot alias them because
//!
//! * [`PATH_TAG_V64`] is a distinct path tag, and
//! * artifacts use [`BKART64D_MAGIC`] framing with explicit `isa_id`, `xlen = 64` and
//!   `isa_version = 0` (draft) fields.
//!
//! Scope: RV64I base (64-bit `x[]`/PC, `*W` ops, `LWU`/`LD`/`SD`, 6-bit shamt) plus the
//! `bilisa/2` custom-3 Crucible control ops (`bil.weaken` / `bil.out` / `bil.out_buf`,
//! `docs/isa/bilisa-rv32i.md` §7.1) with the same encodings, strict decode, charge order and
//! fault mapping, widened to 64-bit registers (see [`BilVm64::exec_custom3`]). custom-1 is
//! unallocated (illegal). **RV64A** (`LR`/`SC`/`AMO*`, `.W`/`.D`; see [`BilVm64::amo`]) and
//! **RV64C** (IALIGN = 16; every RV64C parcel except the F/D forms, see [`expand_c`]) are live. **RV64M** (`MUL*`/`DIV*`/`REM*` and the `*W` forms) is live with
//! standard RISC-V results (division by zero and signed overflow do not trap) at the flat 1-cycle
//! draft tariff.
//!
//! **XL on RV64.** The XL engines are shared with `bilisa/2` through `xl_host::XlHost`:
//! * XL_GFX (`custom-0`: `gfx.dot4` / `gfx.madd4` / `gfx.pack_rgba8`) is live under every tariff,
//!   flat 1 cycle, as on `bilisa/2`.
//! * The XL_SYS int8 tile v2 (`custom-2`) is live only under `tariff_id = 2`
//!   ([`BilVm64::new_tariff2`]), with the sealed pulse surcharges; under the flat tariff `custom-2`
//!   is `IllegalInsn` (no V1 scalar stub).
//! * The **DRAFT** XL_SYS systolic profile (`tariff_id = 0xD002`, [`BilVm64::new_xl_draft`]) is the
//!   same `bilisa/2` draft engine (`xl_sys/draft.rs`): the tile v2 plus `sys.sync_tile`,
//!   `sys.zero_tile`, `sys.halt_tile`, `sys.atomic_add_c` and `sys.pulse_run`, same surcharges.
//! * Draft XLEN rules: descriptors stay the frozen u32 arena offsets; a register operand is the
//!   full 64-bit value, **not** truncated (`≥ 2^32` ⇒ `MemOob` at its first access); a 32-bit
//!   result (`gfx.dot4` f32 bits, `gfx.pack_rgba8`) is **sign-extended** into `rd`.
//!
//! `EBREAK` halts, `ECALL` faults `EnvCall`, undefined encodings fault `IllegalInsn(word)`.
//! Cycle tariff is flat 1 per instruction (`tariff_id = 1`) unless built with `tariff_id = 2` or
//! `0xD002`.
//! Guest addresses must fit the linear arena (< 4 GiB, in practice ≤ 1 MiB) else `MemOob`.

use alloc::vec::Vec;

use crate::budget::{BudgetAccount, BudgetError, ResourceBudget};
use crate::cap::{Cap, CapPoset};
use crate::digest::sha256;
use crate::isa::{EnclaveResult, ExitReason, FaultKind, MAX_LINEAR_BYTES, PAGE_SIZE};

use super::digest::exit_fault_code;
use super::xl_host::XlHost;
use super::xl_sys::{self, XlSysState};
use super::BilTariff;

/// Draft path tag. Never equals [`super::PATH_TAG`] (`"bilisa"`) or [`super::PATH_TAG_V2`].
pub const PATH_TAG_V64: &str = "bilisa64/draft";
/// `"BKART64D"` — BKART framing for the unsealed 64-bit draft (the `D` is "draft").
pub const BKART64D_MAGIC: [u8; 8] = *b"BKART64D";
/// Distinct from SoftISA (1) and BilISA (2).
pub const ISA_ID_BILISA64: u32 = 3;
/// `0` = draft; the first sealed `bilisa64/` version must be ≥ 1.
pub const ISA_VERSION_V64_DRAFT: u16 = 0;
/// Explicit register width bound into the digest.
pub const XLEN_64: u16 = 64;
/// Bytes before `out`: magic 8 + isa_id 4 + isa_version 2 + xlen 2 + tariff_id 2 + fault_kind 2
/// + exit_tag 1 + cycles 8 + out_len 4.
pub const BKART64D_HEADER_LEN: usize = 33;

/// RV64I guest, draft path. 64-bit `x[]` and `pc`.
#[derive(Debug)]
pub struct BilVm64 {
    pub x: [u64; 32],
    pub pc: u64,
    pub mem: Vec<u8>,
    pub out: Vec<u8>,
    pub account: BudgetAccount,
    pub budget: ResourceBudget,
    pub caps: Cap,
    pub code_digest: [u8; 32],
    /// XL_SYS tile state (`tariff_id = 2` / `0xD002` only; default otherwise).
    pub xl_sys: XlSysState,
    /// [`BilTariff::Flat1`] (default), [`BilTariff::XlPulse`] or [`BilTariff::XlDraft`].
    tariff: BilTariff,
    /// RV64A `LR` reservation: the exact address of the last `LR.W`/`LR.D`, cleared by every `SC`.
    /// Not architectural state for the digests.
    pub resv: Option<u64>,
}

/// Guest data must not outlive the VM (the draft path has no dispose step of its own).
impl Drop for BilVm64 {
    fn drop(&mut self) {
        crate::wipe::wipe(&mut self.mem);
        crate::wipe::wipe(&mut self.out);
        self.x = [0; 32];
        self.xl_sys.wipe();
    }
}

fn sx12(insn: u32) -> i64 {
    ((insn as i32) >> 20) as i64
}

fn imm_s(insn: u32) -> i64 {
    ((((insn & 0xfe00_0000) as i32) >> 20) as i64) | (((insn >> 7) & 0x1f) as i64)
}

fn imm_b(insn: u32) -> i64 {
    ((((insn & 0x8000_0000) as i32) >> 19) as i64)
        | (((insn >> 7) & 1) as i64) << 11
        | (((insn >> 25) & 0x3f) as i64) << 5
        | (((insn >> 8) & 0xf) as i64) << 1
}

fn imm_j(insn: u32) -> i64 {
    ((((insn & 0x8000_0000) as i32) >> 11) as i64)
        | (insn & 0x000f_f000) as i64
        | (((insn >> 20) & 1) as i64) << 11
        | (((insn >> 21) & 0x3ff) as i64) << 1
}

fn sext32(v: u32) -> u64 {
    v as i32 as i64 as u64
}

impl BilVm64 {
    pub fn new(
        code: &[u8],
        entry: u64,
        budget: ResourceBudget,
        caps: Cap,
    ) -> Result<Self, FaultKind> {
        Self::new_with_tariff(code, entry, budget, caps, BilTariff::Flat1)
    }

    /// DRAFT RV64 under `tariff_id = 2`: the sealed `bilisa/2` XL pulse tariff and int8 tile v2
    /// (`custom-2`), with the same surcharges and fault order as [`super::BilVm::new_v2_tariff2`].
    pub fn new_tariff2(
        code: &[u8],
        entry: u64,
        budget: ResourceBudget,
        caps: Cap,
    ) -> Result<Self, FaultKind> {
        Self::new_with_tariff(code, entry, budget, caps, BilTariff::XlPulse)
    }

    /// DRAFT RV64 under `tariff_id = 0xD002`: the unsealed `bilisa/2` XL_SYS systolic draft profile
    /// (tile v2 plus the draft ops), as [`super::BilVm::new_v2_xl_draft`].
    pub fn new_xl_draft(
        code: &[u8],
        entry: u64,
        budget: ResourceBudget,
        caps: Cap,
    ) -> Result<Self, FaultKind> {
        Self::new_with_tariff(code, entry, budget, caps, BilTariff::XlDraft)
    }

    fn new_with_tariff(
        code: &[u8],
        entry: u64,
        budget: ResourceBudget,
        caps: Cap,
        tariff: BilTariff,
    ) -> Result<Self, FaultKind> {
        let mem_bytes = (budget.max_mem_pages as usize).saturating_mul(PAGE_SIZE);
        if mem_bytes == 0 || mem_bytes > MAX_LINEAR_BYTES {
            return Err(FaultKind::MemOob);
        }
        if (entry >= code.len() as u64 && !code.is_empty()) || entry & 1 != 0 {
            return Err(FaultKind::PcOob);
        }
        if code.len() > mem_bytes {
            return Err(FaultKind::MemOob);
        }
        let mut mem = alloc::vec![0u8; mem_bytes];
        mem[..code.len()].copy_from_slice(code);
        Ok(Self {
            x: [0; 32],
            pc: entry,
            mem,
            out: Vec::new(),
            account: BudgetAccount::default(),
            budget,
            caps,
            code_digest: sha256(code),
            xl_sys: XlSysState::default(),
            tariff,
            resv: None,
        })
    }

    #[inline]
    fn rr(&self, r: usize) -> u64 {
        if r == 0 {
            0
        } else {
            self.x[r]
        }
    }

    #[inline]
    fn rw(&mut self, r: usize, v: u64) {
        if r != 0 {
            self.x[r] = v;
        }
    }

    /// IALIGN = 16 (RV64C): a 16-bit parcel at `pc`; if its low bits are `0b11` the second parcel
    /// at `pc + 2` completes a 32-bit word. Returns `(word, 2 | 4)`; either parcel outside the
    /// arena is `PcOob`.
    fn fetch(&self) -> Result<(u32, u64), FaultKind> {
        let parcel = |a: u64| -> Result<u32, FaultKind> {
            let o = usize::try_from(a).map_err(|_| FaultKind::PcOob)?;
            match self.mem.get(o..o.checked_add(2).ok_or(FaultKind::PcOob)?) {
                Some(b) => Ok(u16::from_le_bytes([b[0], b[1]]) as u32),
                None => Err(FaultKind::PcOob),
            }
        };
        if self.pc & 1 != 0 {
            return Err(FaultKind::PcOob);
        }
        let lo = parcel(self.pc)?;
        if lo & 3 != 3 {
            return Ok((lo, 2));
        }
        Ok((lo | parcel(self.pc.wrapping_add(2))? << 16, 4))
    }

    fn mem_range(&mut self, addr: u64, n: usize) -> Result<usize, FaultKind> {
        let last = addr.checked_add(n as u64 - 1).ok_or(FaultKind::MemOob)?;
        if last > u32::MAX as u64 {
            return Err(FaultKind::MemOob);
        }
        for a in [addr as u32, last as u32] {
            self.account
                .note_addr(a, &self.budget)
                .map_err(|_| FaultKind::MemOob)?;
        }
        let a = addr as usize;
        if a.saturating_add(n) > self.mem.len() {
            return Err(FaultKind::MemOob);
        }
        Ok(a)
    }

    fn load(&mut self, addr: u64, n: usize) -> Result<u64, FaultKind> {
        let a = self.mem_range(addr, n)?;
        let mut b = [0u8; 8];
        b[..n].copy_from_slice(&self.mem[a..a + n]);
        Ok(u64::from_le_bytes(b))
    }

    fn store(&mut self, addr: u64, v: u64, n: usize) -> Result<(), FaultKind> {
        let a = self.mem_range(addr, n)?;
        self.mem[a..a + n].copy_from_slice(&v.to_le_bytes()[..n]);
        Ok(())
    }

    fn charge_out(&mut self, n: u32) -> Result<(), FaultKind> {
        match self.account.charge_out(n, &self.budget) {
            Ok(()) => Ok(()),
            Err(BudgetError::OutBytesExceeded { .. }) => Err(FaultKind::OutOverflow),
            Err(_) => unreachable!(),
        }
    }

    /// custom-3 (`0x7B`) Crucible control — DRAFT RV64 widening of `bilisa/2` §7.1.
    ///
    /// Encodings, strict decode (`funct3 = 000`, `rd = x0`, per-op `x0` fields, unknown `funct7`
    /// ⇒ `IllegalInsn(word)`), capability checks and charge order are exactly the RV32 ones. The
    /// only XLEN-dependent rules (draft, unsealed):
    ///
    /// * `bil.out` appends the low 8 bits of the 64-bit `x[rs1]`.
    /// * `bil.out_buf`: `len = x[rs2]` is 64-bit. `len = 0` is a no-op (no charge, no bounds
    ///   check, `ptr` ignored). `len > u32::MAX` ⇒ `OutOverflow` with nothing charged (no `u32`
    ///   out budget can admit it; charge-first, so it wins over any OOB). Otherwise charge `len`,
    ///   then bounds-check `[ptr, ptr+len)` with the 64-bit `ptr` through the normal memory path
    ///   (`ptr + len - 1` beyond 4 GiB or the arena ⇒ `MemOob`), then copy (all-or-nothing).
    fn exec_custom3(&mut self, insn: u32) -> Result<(), FaultKind> {
        let illegal = Err(FaultKind::IllegalInsn(insn));
        let rd = (insn >> 7) & 0x1f;
        let f3 = (insn >> 12) & 7;
        let rs1 = ((insn >> 15) & 0x1f) as usize;
        let rs2 = ((insn >> 20) & 0x1f) as usize;
        if f3 != 0 || rd != 0 {
            return illegal;
        }
        match insn >> 25 {
            0b000_0001 => {
                // bil.weaken: imm[4:0] (the rs2 slot) = Cap byte; rs1 = x0.
                if rs1 != 0 {
                    return illegal;
                }
                let to = Cap::from_u8(rs2 as u8).ok_or(FaultKind::MissingCap)?;
                self.caps = CapPoset::weaken(self.caps, to).map_err(|_| FaultKind::MissingCap)?;
            }
            0b000_0010 => {
                // bil.out
                if rs2 != 0 {
                    return illegal;
                }
                if self.caps < Cap::IoOutBounded {
                    return Err(FaultKind::MissingCap);
                }
                self.charge_out(1)?;
                let byte = self.rr(rs1) as u8;
                crate::wipe::extend_wiping(&mut self.out, &[byte]);
            }
            0b000_0011 => {
                // bil.out_buf
                if self.caps < Cap::IoOutBounded {
                    return Err(FaultKind::MissingCap);
                }
                let ptr = self.rr(rs1);
                let len = self.rr(rs2);
                if len != 0 {
                    let n = u32::try_from(len).map_err(|_| FaultKind::OutOverflow)?;
                    self.charge_out(n)?;
                    let a = self.mem_range(ptr, n as usize)?;
                    let end = a + n as usize;
                    crate::wipe::extend_wiping(&mut self.out, &self.mem[a..end]);
                }
            }
            _ => return illegal,
        }
        Ok(())
    }

    /// One RV64I instruction. `pc` is unchanged on fault.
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
        let (word, len) = self.fetch()?;
        // RV64C: expand a 16-bit parcel to its 32-bit equivalent; reserved / F-D parcels fault
        // with the parcel (zero-extended) as the payload, as RISC-V `mtval` does.
        let insn = if len == 2 {
            expand_c(word as u16).ok_or(FaultKind::IllegalInsn(word))?
        } else {
            word
        };
        let illegal = || Err(FaultKind::IllegalInsn(insn));
        let rd = ((insn >> 7) & 0x1f) as usize;
        let f3 = (insn >> 12) & 7;
        let rs1 = ((insn >> 15) & 0x1f) as usize;
        let rs2 = ((insn >> 20) & 0x1f) as usize;
        let f7 = insn >> 25;
        let next = pc.wrapping_add(len);
        let a = self.rr(rs1);
        let b = self.rr(rs2);
        let imm = sx12(insn);
        let mut npc = next;

        match insn & 0x7f {
            0x37 => self.rw(rd, ((insn & 0xffff_f000) as i32) as i64 as u64), // LUI
            0x17 => self.rw(rd, pc.wrapping_add(((insn & 0xffff_f000) as i32) as i64 as u64)), // AUIPC
            0x6f => {
                self.rw(rd, next);
                npc = pc.wrapping_add(imm_j(insn) as u64);
            }
            0x67 if f3 == 0 => {
                npc = a.wrapping_add(imm as u64) & !1;
                self.rw(rd, next);
            }
            0x63 => {
                let t = match f3 {
                    0 => a == b,
                    1 => a != b,
                    4 => (a as i64) < (b as i64),
                    5 => (a as i64) >= (b as i64),
                    6 => a < b,
                    7 => a >= b,
                    _ => return illegal(),
                };
                if t {
                    npc = pc.wrapping_add(imm_b(insn) as u64);
                }
            }
            0x03 => {
                let addr = a.wrapping_add(imm as u64);
                let v = match f3 {
                    0 => self.load(addr, 1)? as u8 as i8 as i64 as u64, // LB
                    1 => self.load(addr, 2)? as u16 as i16 as i64 as u64, // LH
                    2 => sext32(self.load(addr, 4)? as u32),            // LW
                    3 => self.load(addr, 8)?,                           // LD
                    4 => self.load(addr, 1)?,                           // LBU
                    5 => self.load(addr, 2)?,                           // LHU
                    6 => self.load(addr, 4)?,                           // LWU
                    _ => return illegal(),
                };
                self.rw(rd, v);
            }
            0x23 => {
                let addr = a.wrapping_add(imm_s(insn) as u64);
                match f3 {
                    0..=3 => self.store(addr, b, 1 << f3)?, // SB SH SW SD
                    _ => return illegal(),
                }
            }
            0x13 => {
                let sh = (insn >> 20) & 0x3f; // 6-bit shamt (RV32: 5-bit)
                let hi = insn >> 26;
                let v = match f3 {
                    0 => a.wrapping_add(imm as u64),
                    2 => ((a as i64) < imm) as u64,
                    3 => (a < imm as u64) as u64,
                    4 => a ^ imm as u64,
                    6 => a | imm as u64,
                    7 => a & imm as u64,
                    1 if hi == 0 => a << sh,
                    5 if hi == 0 => a >> sh,
                    5 if hi == 0x10 => ((a as i64) >> sh) as u64,
                    _ => return illegal(),
                };
                self.rw(rd, v);
            }
            0x1b => {
                let sh = (insn >> 20) & 0x1f;
                let a32 = a as u32;
                let v = match f3 {
                    0 => sext32(a32.wrapping_add(imm as u32)), // ADDIW
                    1 if f7 == 0 => sext32(a32 << sh),         // SLLIW
                    5 if f7 == 0 => sext32(a32 >> sh),         // SRLIW
                    5 if f7 == 0x20 => sext32(((a32 as i32) >> sh) as u32), // SRAIW
                    _ => return illegal(),
                };
                self.rw(rd, v);
            }
            0x33 => {
                let sh = (b & 0x3f) as u32;
                let v = match (f7, f3) {
                    (0, 0) => a.wrapping_add(b),
                    (0x20, 0) => a.wrapping_sub(b),
                    (0, 1) => a << sh,
                    (0, 2) => ((a as i64) < (b as i64)) as u64,
                    (0, 3) => (a < b) as u64,
                    (0, 4) => a ^ b,
                    (0, 5) => a >> sh,
                    (0x20, 5) => ((a as i64) >> sh) as u64,
                    (0, 6) => a | b,
                    (0, 7) => a & b,
                    (1, _) => mext64(f3, a, b),
                    _ => return illegal(),
                };
                self.rw(rd, v);
            }
            0x3b => {
                let (a32, b32) = (a as u32, b as u32);
                let sh = b32 & 0x1f;
                let v = match (f7, f3) {
                    (0, 0) => sext32(a32.wrapping_add(b32)), // ADDW
                    (0x20, 0) => sext32(a32.wrapping_sub(b32)), // SUBW
                    (0, 1) => sext32(a32 << sh),             // SLLW
                    (0, 5) => sext32(a32 >> sh),             // SRLW
                    (0x20, 5) => sext32(((a32 as i32) >> sh) as u32), // SRAW
                    (1, 0 | 4..=7) => mext32(f3, a32, b32), // MULW DIVW DIVUW REMW REMUW
                    _ => return illegal(),
                };
                self.rw(rd, v);
            }
            0x0f => {
                if f3 != 0 || (insn >> 28) != 0 || insn == 0x0100_000f {
                    return illegal();
                }
            }
            0x2f => {
                let v = self.amo(insn, f3, a, b)?;
                self.rw(rd, v);
            }
            0x7b => self.exec_custom3(insn)?,
            // XL_GFX: tariff-independent, as on `bilisa/2`.
            0x0b => super::xl_gfx::execute(self, insn).map_err(|k| xl_fault(k, insn))?,
            // XL_SYS int8 tile: `tariff_id = 2`, or the `0xD002` draft profile; illegal under flat.
            0x5b if self.tariff != BilTariff::Flat1 => {
                let r = if self.tariff == BilTariff::XlDraft {
                    xl_sys::draft_step(self, f3, f7, rs1)
                } else {
                    xl_sys::tile_step(self, f3, f7, rs1)
                };
                if let Some(exit) = r.map_err(|k| xl_fault(k, insn))? {
                    return Ok(Some(exit));
                }
            }
            0x73 if f3 == 0 => match insn {
                0x0000_0073 => return Err(FaultKind::EnvCall),
                0x0010_0073 => return Ok(Some(ExitReason::Halt)),
                _ => return illegal(),
            },
            _ => return illegal(),
        }
        self.pc = npc;
        Ok(None)
    }

    /// RV64A (`AMO` major opcode, `funct3` 2 = `.W`, 3 = `.D`; `aq`/`rl` accepted and ignored —
    /// one hart). Returns the value for `rd`. Fault order: illegal encoding, then a misaligned
    /// address (`MemOob`: RISC-V requires natural alignment here, unlike plain loads/stores),
    /// then the arena bounds check (also for an `SC` that will fail). `LR` reserves its exact
    /// address; `SC` succeeds (`rd = 0`) iff that reservation is held at the same address
    /// (either width), otherwise writes nothing and returns 1; every `SC` drops the reservation.
    /// Ordinary stores do not break it. `.W` results are sign-extended.
    fn amo(&mut self, insn: u32, f3: u32, addr: u64, src: u64) -> Result<u64, FaultKind> {
        let f5 = insn >> 27;
        let n: usize = match f3 {
            2 => 4,
            3 => 8,
            _ => return Err(FaultKind::IllegalInsn(insn)),
        };
        let lr = f5 == 0x02;
        if !matches!(f5, 0x00 | 0x01 | 0x03 | 0x04 | 0x08 | 0x0c | 0x10 | 0x14 | 0x18 | 0x1c)
            && !(lr && (insn >> 20) & 0x1f == 0)
        {
            return Err(FaultKind::IllegalInsn(insn));
        }
        if addr & (n as u64 - 1) != 0 {
            return Err(FaultKind::MemOob);
        }
        let ext = |v: u64| if n == 4 { sext32(v as u32) } else { v };
        if f5 == 0x03 {
            self.mem_range(addr, n)?;
            let ok = self.resv.take() == Some(addr);
            if ok {
                self.store(addr, src, n)?;
            }
            return Ok(!ok as u64);
        }
        let old = ext(self.load(addr, n)?);
        if lr {
            self.resv = Some(addr);
            return Ok(old);
        }
        let s = ext(src);
        let new = match f5 {
            0x01 => s,
            0x00 => old.wrapping_add(s),
            0x04 => old ^ s,
            0x0c => old & s,
            0x08 => old | s,
            0x10 => (old as i64).min(s as i64) as u64,
            0x14 => (old as i64).max(s as i64) as u64,
            0x18 => old.min(s),
            _ => old.max(s), // 0x1c
        };
        self.store(addr, new, n)?;
        Ok(old)
    }

    pub fn run(&mut self) -> EnclaveResult {
        let exit = loop {
            match self.step() {
                Ok(Some(r)) => break r,
                Ok(None) => {}
                Err(k) => break ExitReason::Fault(k),
            }
        };
        EnclaveResult {
            exit,
            out: self.out.clone(),
            cycles: self.account.cycles,
            mem_high_water: self.account.mem_high_water_pages,
            code_digest: self.code_digest,
            out_digest: sha256(&self.out),
            caps_at_exit: self.caps,
        }
    }
}

/// RV64C: the 32-bit equivalent of a 16-bit parcel (`parcel[1:0] != 0b11`), or `None` for a
/// reserved / illegal parcel (including `0x0000` and the F/D forms; there is no F/D). HINT
/// encodings (`rd = x0`, `C.NOP`, shamt 0) expand to their no-effect base forms.
pub fn expand_c(h: u16) -> Option<u32> {
    let h = h as u32;
    let bit = |i: u32| (h >> i) & 1;
    let bits = |hi: u32, lo: u32| (h >> lo) & ((1 << (hi - lo + 1)) - 1);
    let rdp = 8 + bits(4, 2); // rd' / rs2'
    let rs1p = 8 + bits(9, 7); // rs1' / rd'
    let rd = bits(11, 7);
    let rs2 = bits(6, 2);
    let i_ = |op: u32, f3: u32, rd: u32, rs1: u32, imm: i32| {
        ((imm as u32 & 0xfff) << 20) | (rs1 << 15) | (f3 << 12) | (rd << 7) | op
    };
    let r_ = |op: u32, f7: u32, f3: u32, rd: u32, rs1: u32, rs2: u32| {
        (f7 << 25) | (rs2 << 20) | (rs1 << 15) | (f3 << 12) | (rd << 7) | op
    };
    let s_ = |f3: u32, rs1: u32, rs2: u32, imm: u32| {
        ((imm >> 5) << 25) | (rs2 << 20) | (rs1 << 15) | (f3 << 12) | ((imm & 0x1f) << 7) | 0x23
    };
    let b_ = |f3: u32, rs1: u32, imm: i32| {
        let u = imm as u32;
        (((u >> 12) & 1) << 31)
            | (((u >> 5) & 0x3f) << 25)
            | (rs1 << 15)
            | (f3 << 12)
            | (((u >> 1) & 0xf) << 8)
            | (((u >> 11) & 1) << 7)
            | 0x63
    };
    let sx = |v: u32, width: u32| ((v << (32 - width)) as i32) >> (32 - width);
    let imm6 = sx((bit(12) << 5) | rs2, 6);
    let shamt = (bit(12) << 5) | rs2;
    let w = match (h & 3, h >> 13) {
        // ---- quadrant 0
        (0, 0) => {
            let u = (bits(12, 11) << 4) | (bits(10, 7) << 6) | (bit(6) << 2) | (bit(5) << 3);
            if u == 0 {
                return None; // includes the all-zero parcel
            }
            i_(0x13, 0, rdp, 2, u as i32) // C.ADDI4SPN
        }
        (0, 2) => i_(0x03, 2, rdp, rs1p, ((bits(12, 10) << 3) | (bit(6) << 2) | (bit(5) << 6)) as i32),
        (0, 3) => i_(0x03, 3, rdp, rs1p, ((bits(12, 10) << 3) | (bits(6, 5) << 6)) as i32),
        (0, 6) => s_(2, rs1p, rdp, (bits(12, 10) << 3) | (bit(6) << 2) | (bit(5) << 6)),
        (0, 7) => s_(3, rs1p, rdp, (bits(12, 10) << 3) | (bits(6, 5) << 6)),
        (0, _) => return None, // C.FLD / reserved / C.FSD
        // ---- quadrant 1
        (1, 0) => i_(0x13, 0, rd, rd, imm6), // C.ADDI / C.NOP
        (1, 1) if rd != 0 => i_(0x1b, 0, rd, rd, imm6), // C.ADDIW
        (1, 1) => return None, // C.ADDIW rd = x0 is reserved
        (1, 2) => i_(0x13, 0, rd, 0, imm6), // C.LI
        (1, 3) if rd == 2 => {
            let u = (bit(12) << 9) | (bit(6) << 4) | (bit(5) << 6) | (bits(4, 3) << 7) | (bit(2) << 5);
            if u == 0 {
                return None;
            }
            i_(0x13, 0, 2, 2, sx(u, 10)) // C.ADDI16SP
        }
        (1, 3) => {
            if (bit(12) | rs2) == 0 {
                return None;
            }
            ((sx((bit(12) << 5) | rs2, 6) as u32) << 12) | (rd << 7) | 0x37 // C.LUI
        }
        (1, 4) => match (bits(11, 10), bit(12), bits(6, 5)) {
            (0, _, _) => i_(0x13, 5, rs1p, rs1p, shamt as i32), // C.SRLI
            (1, _, _) => i_(0x13, 5, rs1p, rs1p, (0x400 | shamt) as i32), // C.SRAI
            (2, _, _) => i_(0x13, 7, rs1p, rs1p, imm6), // C.ANDI
            (_, 0, 0) => r_(0x33, 0x20, 0, rs1p, rs1p, rdp), // C.SUB
            (_, 0, 1) => r_(0x33, 0, 4, rs1p, rs1p, rdp), // C.XOR
            (_, 0, 2) => r_(0x33, 0, 6, rs1p, rs1p, rdp), // C.OR
            (_, 0, _) => r_(0x33, 0, 7, rs1p, rs1p, rdp), // C.AND
            (_, _, 0) => r_(0x3b, 0x20, 0, rs1p, rs1p, rdp), // C.SUBW
            (_, _, 1) => r_(0x3b, 0, 0, rs1p, rs1p, rdp), // C.ADDW
            _ => return None,
        },
        (1, 5) => {
            let u = (bit(12) << 11)
                | (bit(11) << 4)
                | (bits(10, 9) << 8)
                | (bit(8) << 10)
                | (bit(7) << 6)
                | (bit(6) << 7)
                | (bits(5, 3) << 1)
                | (bit(2) << 5);
            let o = sx(u, 12) as u32;
            (((o >> 20) & 1) << 31) | (((o >> 1) & 0x3ff) << 21) | (((o >> 11) & 1) << 20)
                | (((o >> 12) & 0xff) << 12)
                | 0x6f // C.J
        }
        (1, f3) => {
            let u = (bit(12) << 8) | (bits(11, 10) << 3) | (bits(6, 5) << 6) | (bits(4, 3) << 1) | (bit(2) << 5);
            b_(f3 - 6, rs1p, sx(u, 9)) // C.BEQZ (6) / C.BNEZ (7)
        }
        // ---- quadrant 2
        (2, 0) => i_(0x13, 1, rd, rd, shamt as i32), // C.SLLI
        (2, 2) if rd != 0 => i_(0x03, 2, rd, 2, ((bit(12) << 5) | (bits(6, 4) << 2) | (bits(3, 2) << 6)) as i32),
        (2, 3) if rd != 0 => i_(0x03, 3, rd, 2, ((bit(12) << 5) | (bits(6, 5) << 3) | (bits(4, 2) << 6)) as i32),
        (2, 4) => match (bit(12), rd, rs2) {
            (0, 0, 0) => return None,
            (0, _, 0) => i_(0x67, 0, 0, rd, 0), // C.JR
            (0, _, _) => r_(0x33, 0, 0, rd, 0, rs2), // C.MV
            (_, 0, 0) => 0x0010_0073, // C.EBREAK
            (_, _, 0) => i_(0x67, 0, 1, rd, 0), // C.JALR
            _ => r_(0x33, 0, 0, rd, rd, rs2), // C.ADD
        },
        (2, 6) => s_(2, 2, rs2, (bits(12, 9) << 2) | (bits(8, 7) << 6)), // C.SWSP
        (2, 7) => s_(3, 2, rs2, (bits(12, 10) << 3) | (bits(9, 7) << 6)), // C.SDSP
        _ => return None, // C.FLDSP / C.FSDSP / reserved C.LWSP/C.LDSP rd=0 / C.ADDIW rd=0
    };
    Some(w)
}

/// RV64M `OP` (`funct7 = 1`): MUL MULH MULHSU MULHU DIV DIVU REM REMU, RISC-V semantics
/// (no traps: `/0` ⇒ all-ones quotient and dividend remainder; `MIN / -1` ⇒ `MIN`, remainder 0).
fn mext64(f3: u32, a: u64, b: u64) -> u64 {
    let (sa, sb) = (a as i64, b as i64);
    match f3 {
        0 => a.wrapping_mul(b),
        1 => ((sa as i128 * sb as i128) >> 64) as u64,
        2 => ((sa as i128 * b as i128) >> 64) as u64,
        3 => ((a as u128 * b as u128) >> 64) as u64,
        4 if b == 0 => u64::MAX,
        4 => sa.wrapping_div(sb) as u64,
        5 if b == 0 => u64::MAX,
        5 => a / b,
        6 if b == 0 => a,
        6 => sa.wrapping_rem(sb) as u64,
        _ if b == 0 => a,
        _ => a % b,
    }
}

/// RV64M `OP-32` (`funct7 = 1`, `funct3` ∈ {0,4,5,6,7}): 32-bit result sign-extended to 64.
fn mext32(f3: u32, a: u32, b: u32) -> u64 {
    let (sa, sb) = (a as i32, b as i32);
    sext32(match f3 {
        0 => a.wrapping_mul(b),
        4 if b == 0 => u32::MAX,
        4 => sa.wrapping_div(sb) as u32,
        5 if b == 0 => u32::MAX,
        5 => a / b,
        6 if b == 0 => a,
        6 => sa.wrapping_rem(sb) as u32,
        _ if b == 0 => a,
        _ => a % b,
    })
}

/// DRAFT `BKART64D` bytes:
///
/// ```text
/// "BKART64D" ‖ isa_id_u32_le(3) ‖ isa_version_u16_le(0=draft) ‖ xlen_u16_le(64)
///   ‖ tariff_id_u16_le ‖ fault_kind_u16_le ‖ exit_tag_u8 ‖ cycles_u64_le ‖ out_len_u32_le
///   ‖ out ‖ code_digest ‖ out_digest
/// ```
pub fn bilisa64_artifact_bytes(r: &EnclaveResult) -> Vec<u8> {
    bilisa64_artifact_bytes_tariff(r, BilTariff::Flat1)
}

/// [`bilisa64_artifact_bytes`] with an explicit `tariff_id` (`tariff_id = 2` XL jobs).
pub fn bilisa64_artifact_bytes_tariff(r: &EnclaveResult, tariff: BilTariff) -> Vec<u8> {
    let tag: u8 = match r.exit {
        ExitReason::Halt => 0,
        ExitReason::BudgetExceeded => 1,
        ExitReason::Fault(_) => 2,
    };
    let mut v = Vec::with_capacity(BKART64D_HEADER_LEN + r.out.len() + 64);
    v.extend_from_slice(&BKART64D_MAGIC);
    v.extend_from_slice(&ISA_ID_BILISA64.to_le_bytes());
    v.extend_from_slice(&ISA_VERSION_V64_DRAFT.to_le_bytes());
    v.extend_from_slice(&XLEN_64.to_le_bytes());
    v.extend_from_slice(&tariff.id().to_le_bytes());
    v.extend_from_slice(&exit_fault_code(r.exit).to_le_bytes());
    v.push(tag);
    v.extend_from_slice(&r.cycles.to_le_bytes());
    v.extend_from_slice(&(r.out.len() as u32).to_le_bytes());
    v.extend_from_slice(&r.out);
    v.extend_from_slice(&r.code_digest);
    v.extend_from_slice(&r.out_digest);
    v
}

pub fn bilisa64_artifact_digest(r: &EnclaveResult) -> [u8; 32] {
    sha256(&bilisa64_artifact_bytes(r))
}

pub fn bilisa64_artifact_digest_tariff(r: &EnclaveResult, tariff: BilTariff) -> [u8; 32] {
    sha256(&bilisa64_artifact_bytes_tariff(r, tariff))
}

/// XL engines report a bad encoding / precondition as `IllegalOpcode(op)`; the draft, like
/// `bilisa/2`, reports the full word.
fn xl_fault(k: FaultKind, insn: u32) -> FaultKind {
    match k {
        FaultKind::IllegalOpcode(_) => FaultKind::IllegalInsn(insn),
        k => k,
    }
}

impl XlHost for BilVm64 {
    fn xl_reg(&self, r: usize) -> u64 {
        self.rr(r)
    }

    fn xl_set_reg32(&mut self, rd: usize, v: u32) {
        self.rw(rd, sext32(v));
    }

    fn xl_load_u32(&mut self, addr: u64) -> Result<u32, FaultKind> {
        Ok(self.load(addr, 4)? as u32)
    }

    fn xl_load_u8(&mut self, addr: u64) -> Result<u8, FaultKind> {
        Ok(self.load(addr, 1)? as u8)
    }

    fn xl_store(&mut self, addr: u64, bytes: &[u8]) -> Result<(), FaultKind> {
        let a = self.mem_range(addr, bytes.len())?;
        self.mem[a..a + bytes.len()].copy_from_slice(bytes);
        Ok(())
    }

    fn xl_sys(&mut self) -> &mut XlSysState {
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

/// DRAFT architectural end-state digest for differential testing (not part of `BKART64D`):
/// `SHA-256( x[0..32] u64 LE ‖ pc u64 LE ‖ SHA-256(mem) )`. C twin: `bil_bilisa64_state_digest`.
pub fn state_digest64(vm: &BilVm64) -> [u8; 32] {
    let mut b = Vec::with_capacity(32 * 8 + 8 + 32);
    for r in vm.x {
        b.extend_from_slice(&r.to_le_bytes());
    }
    b.extend_from_slice(&vm.pc.to_le_bytes());
    b.extend_from_slice(&sha256(&vm.mem));
    sha256(&b)
}

/// RV64 smoke program (8 instructions, entry 0). Its first word is byte-identical to the RV32
/// `fixture_addi42_ebreak` first word (`addi x1, x0, 42`).
///
/// ```text
/// 00 addi  x1, x0, 42        ; x1 = 42
/// 04 slli  x1, x1, 32        ; RV64: x1 = 42<<32 ; RV32 bilisa/2: shamt 32 ⇒ IllegalInsn
/// 08 addi  x2, x0, -1
/// 0c srli  x2, x2, 1         ; RV64: 0x7fff_ffff_ffff_ffff ; RV32: 0x7fff_ffff
/// 10 addiw x3, x2, 0         ; low32(x2)=0xffff_ffff sign-extended ⇒ 0xffff_ffff_ffff_ffff
/// 14 sd    x1, 256(x0)
/// 18 ld    x4, 256(x0)       ; x4 = x1
/// 1c ebreak
/// ```
pub fn fixture_rv64_smoke() -> (u64, Vec<u8>) {
    let w: [u32; 8] = [
        0x02a0_0093, // addi x1,x0,42   (same word as RV32 addi42)
        0x0200_9093, // slli x1,x1,32
        0xfff0_0113, // addi x2,x0,-1
        0x0011_5113, // srli x2,x2,1
        0x0001_019b, // addiw x3,x2,0
        0x1010_3023, // sd x1,256(x0)
        0x1000_3203, // ld x4,256(x0)
        0x0010_0073, // ebreak
    ];
    (0, w.iter().flat_map(|x| x.to_le_bytes()).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bilisa::{digest::bilisa_artifact_digest, BilVm, PATH_TAG, PATH_TAG_V2};

    const EBREAK: u32 = 0x0010_0073;
    /// A sealed `bilisa/2` chamber workload constructor: `(entry, image)`.
    type ChamberFixture = fn() -> (u32, Vec<u8>);

    fn budget() -> ResourceBudget {
        ResourceBudget::new(64, 8, 1)
    }

    fn run64(code: &[u8]) -> (BilVm64, EnclaveResult) {
        let mut vm = BilVm64::new(code, 0, budget(), Cap::Compute).unwrap();
        let r = vm.run();
        (vm, r)
    }

    fn hex(d: &[u8; 32]) -> alloc::string::String {
        use alloc::string::String;
        use core::fmt::Write;
        let mut s = String::new();
        for b in d {
            write!(s, "{b:02x}").unwrap();
        }
        s
    }

    #[test]
    fn bilisa64_path_tag_does_not_alias_sealed_tags() {
        assert_eq!(PATH_TAG_V64, "bilisa64/draft");
        assert_ne!(PATH_TAG_V64, PATH_TAG);
        assert_ne!(PATH_TAG_V64, PATH_TAG_V2);
        assert_ne!(BKART64D_MAGIC[..7], super::super::digest::BKART2_MAGIC[..7]);
        assert_ne!(ISA_ID_BILISA64, super::super::digest::ISA_ID_BILISA);
    }

    /// RV64M vectors from the RISC-V unprivileged spec (M chapter, division-by-zero / overflow
    /// table) and hand-computed products; independent of `mext64` / `mext32`.
    #[test]
    fn bilisa64_m_extension_results() {
        const MIN: u64 = 1 << 63;
        const M1: u64 = u64::MAX;
        let r = |f7: u32, f3: u32, op: u32| (f7 << 25) | (2 << 20) | (1 << 15) | (f3 << 12) | (3 << 7) | op;
        let cases: &[(u32, u64, u64, u64)] = &[
            (r(1, 0, 0x33), 7, 6, 42),                                       // mul
            (r(1, 0, 0x33), M1, M1, 1),                                      // mul -1*-1
            (r(1, 1, 0x33), M1, M1, 0),                                      // mulh -1*-1 hi
            (r(1, 1, 0x33), MIN, MIN, 1 << 62),                              // mulh MIN*MIN
            (r(1, 2, 0x33), M1, M1, M1),                                     // mulhsu -1*(2^64-1)
            (r(1, 3, 0x33), M1, M1, M1 - 1),                                 // mulhu
            (r(1, 3, 0x33), 1 << 32, 1 << 32, 1),                            // mulhu 2^64
            (r(1, 4, 0x33), (-7i64) as u64, 2, (-3i64) as u64),              // div truncates
            (r(1, 4, 0x33), 5, 0, M1),                                       // div /0
            (r(1, 4, 0x33), MIN, M1, MIN),                                   // div overflow
            (r(1, 5, 0x33), 5, 0, M1),                                       // divu /0
            (r(1, 5, 0x33), M1, 2, M1 >> 1),                                 // divu
            (r(1, 6, 0x33), (-7i64) as u64, 2, M1),                          // rem sign of dividend
            (r(1, 6, 0x33), 5, 0, 5),                                        // rem /0
            (r(1, 6, 0x33), MIN, M1, 0),                                     // rem overflow
            (r(1, 7, 0x33), 5, 0, 5),                                        // remu /0
            (r(1, 7, 0x33), M1, 10, 5),                                      // remu
            (r(1, 0, 0x3b), 0x1_0000_0003, 0x8000_0000, 0xffff_ffff_8000_0000),           // mulw sext
            (r(1, 4, 0x3b), 0xdead_8000_0000, M1, 0xffff_ffff_8000_0000),    // divw overflow
            (r(1, 4, 0x3b), 9, 0x1_0000_0000, M1),                           // divw /0 (low32 = 0)
            (r(1, 5, 0x3b), 0xffff_fffe, 1, M1 - 1),                         // divuw sext of 0xffff_fffe
            (r(1, 6, 0x3b), 0x1_ffff_fff9, 2, M1),                           // remw -7 % 2 = -1
            (r(1, 6, 0x3b), 0x8000_0000, M1, 0),                             // remw overflow
            (r(1, 7, 0x3b), 0x8000_0005, 0, 0xffff_ffff_8000_0005),          // remuw /0 sext
        ];
        for &(insn, a, b, want) in cases {
            let code: Vec<u8> = [insn, EBREAK].iter().flat_map(|x| x.to_le_bytes()).collect();
            let mut vm = BilVm64::new(&code, 0, budget(), Cap::Compute).unwrap();
            vm.x[1] = a;
            vm.x[2] = b;
            let res = vm.run();
            assert_eq!(res.exit, ExitReason::Halt, "{insn:#010x}");
            assert_eq!(res.cycles, 2, "flat draft tariff: {insn:#010x}");
            assert_eq!(vm.x[3], want, "{insn:#010x} a={a:#x} b={b:#x}");
        }
        // OP-32 funct7=1 with funct3 1/2/3 (there is no MULHW*) stays illegal.
        for f3 in 1..=3 {
            let w = r(1, f3, 0x3b);
            let code: Vec<u8> = [w, EBREAK].iter().flat_map(|x| x.to_le_bytes()).collect();
            let (_, res) = run64(&code);
            assert_eq!(res.exit, ExitReason::Fault(FaultKind::IllegalInsn(w)));
        }
    }

    #[test]
    fn bilisa64_smoke_architectural_state() {
        let (entry, code) = fixture_rv64_smoke();
        assert_eq!(entry, 0);
        let (vm, r) = run64(&code);
        assert_eq!(r.exit, ExitReason::Halt);
        assert_eq!(r.cycles, 8);
        assert_eq!(vm.x[1], 42u64 << 32);
        assert_eq!(vm.x[2], 0x7fff_ffff_ffff_ffff);
        assert_eq!(vm.x[3], u64::MAX); // addiw truncates + sign-extends
        assert_eq!(vm.x[4], 42u64 << 32); // sd/ld round-trip
        assert_eq!(vm.pc, 0x1c); // ebreak does not advance pc
        assert!(r.out.is_empty());
    }

    /// Same instruction bytes, different architecture: the RV32 `addi x1,x0,42` word followed by
    /// `slli x1,x1,32`. RV32 (`bilisa/2`): shamt=32 is an illegal encoding ⇒ `IllegalInsn`.
    /// RV64: legal, x1 = 42<<32. Also `addi x2,x0,-1; srli x2,x2,1` ⇒ 0x7fff_ffff (RV32) vs
    /// 0x7fff_ffff_ffff_ffff (RV64).
    #[test]
    fn bilisa64_same_bytes_differ_from_rv32() {
        let (_, code) = fixture_rv64_smoke();
        // Shared prefix is byte-identical to the sealed RV32 addi42 fixture's first insn.
        assert_eq!(code[..4], crate::bilisa::fixture_addi42_ebreak().1[..4]);

        let mut v32 = BilVm::new_v2(&code, 0, budget(), Cap::Compute).unwrap();
        let r32 = v32.run();
        assert_eq!(r32.exit, ExitReason::Fault(FaultKind::IllegalInsn(0x0200_9093)));
        assert_eq!(v32.x[1], 42); // stopped before the shift

        let (v64, r64) = run64(&code);
        assert_eq!(r64.exit, ExitReason::Halt);
        assert_eq!(v64.x[1], 42u64 << 32);

        // srli on all-ones, isolated from the illegal slli: addi,srli,ebreak.
        let w = [0xfff0_0113u32, 0x0011_5113, 0x0010_0073];
        let short: Vec<u8> = w.iter().flat_map(|x| x.to_le_bytes()).collect();
        let mut a = BilVm::new_v2(&short, 0, budget(), Cap::Compute).unwrap();
        assert_eq!(a.run().exit, ExitReason::Halt);
        assert_eq!(a.x[2], 0x7fff_ffff);
        let (b, _) = run64(&short);
        assert_eq!(b.x[2], 0x7fff_ffff_ffff_ffff);
    }

    /// The literal sealed RV32 addi42+ebreak bytes run on both with equal register values, yet
    /// the artifact digests differ (framing binds isa/xlen), and neither aliases the other.
    #[test]
    fn bilisa64_digest_never_collides_with_rv32_on_same_image() {
        let (_, code) = crate::bilisa::fixture_addi42_ebreak();
        let mut v32 = BilVm::new_v2(&code, 0, budget(), Cap::Compute).unwrap();
        let r32 = v32.run();
        let (v64, r64) = run64(&code);
        assert_eq!(r32.exit, ExitReason::Halt);
        assert_eq!(r64.exit, ExitReason::Halt);
        assert_eq!(v32.x[1] as u64, v64.x[1]);
        assert_eq!(r32.cycles, r64.cycles);
        assert_eq!(r32.code_digest, r64.code_digest);
        let d32 = bilisa_artifact_digest(&r32);
        let d64 = bilisa64_artifact_digest(&r64);
        assert_ne!(d32, d64);
        assert_ne!(d64, crate::enclave::artifact_digest(&r64)); // SoftISA/V1 unprefixed framing
        let b = bilisa64_artifact_bytes(&r64);
        assert_eq!(&b[..8], b"BKART64D");
        assert_eq!(&b[8..12], &3u32.to_le_bytes());
        assert_eq!(&b[12..14], &0u16.to_le_bytes()); // draft
        assert_eq!(&b[14..16], &64u16.to_le_bytes()); // xlen
        assert_eq!(b.len(), BKART64D_HEADER_LEN + 64);
    }

    #[test]
    fn bilisa64_faults_and_budget() {
        let w = |ws: &[u32]| -> Vec<u8> { ws.iter().flat_map(|x| x.to_le_bytes()).collect() };
        // ecall ⇒ EnvCall
        let (_, r) = run64(&w(&[0x0000_0073]));
        assert_eq!(r.exit, ExitReason::Fault(FaultKind::EnvCall));
        // custom-1 stays illegal
        let (_, r) = run64(&w(&[0x0000_002b]));
        assert_eq!(r.exit, ExitReason::Fault(FaultKind::IllegalInsn(0x2b)));
        // ld out of arena
        let (_, r) = run64(&w(&[0xfff0_0093, 0x0000_b103])); // addi x1,x0,-1 ; ld x2,0(x1)
        assert_eq!(r.exit, ExitReason::Fault(FaultKind::MemOob));
        // infinite loop ⇒ budget
        let (_, r) = run64(&w(&[0x0000_006f]));
        assert_eq!(r.exit, ExitReason::BudgetExceeded);
    }

    // ---- custom-3 Crucible control (DRAFT RV64 widening of bilisa/2 §7.1) ----

    fn c3_weaken(cap: u32) -> u32 {
        (1 << 25) | (cap << 20) | 0x7b
    }
    fn c3_out(rs1: u32) -> u32 {
        (2 << 25) | (rs1 << 15) | 0x7b
    }
    fn c3_out_buf(ptr: u32, len: u32) -> u32 {
        (3 << 25) | (len << 20) | (ptr << 15) | 0x7b
    }
    fn addi(rd: u32, rs1: u32, imm: i32) -> u32 {
        ((imm as u32 & 0xfff) << 20) | (rs1 << 15) | (rd << 7) | 0x13
    }
    fn slli(rd: u32, rs1: u32, sh: u32) -> u32 {
        (sh << 20) | (rs1 << 15) | (1 << 12) | (rd << 7) | 0x13
    }
    fn prog(w: &[u32]) -> Vec<u8> {
        w.iter().flat_map(|x| x.to_le_bytes()).collect()
    }
    fn run_caps(code: &[u8], caps: Cap) -> (BilVm64, EnclaveResult) {
        let mut vm = BilVm64::new(code, 0, budget(), caps).unwrap();
        let r = vm.run();
        (vm, r)
    }

    #[test]
    fn bilisa64_custom3_weaken_and_out() {
        // `bil.weaken Compute` keeps the sealed RV32 encoding.
        assert_eq!(c3_weaken(1), 0x0210_007b);
        // x5 = 'O' | 1<<40: out takes the low 8 bits of the 64-bit register.
        let code = prog(&[
            addi(5, 0, 1),
            slli(5, 5, 40),
            addi(5, 5, b'O' as i32),
            c3_out(5),
            addi(6, 0, b'K' as i32),
            c3_out(6),
            c3_weaken(1),
            EBREAK,
        ]);
        let (vm, r) = run_caps(&code, Cap::IoOutBounded);
        assert_eq!(r.exit, ExitReason::Halt);
        assert_eq!(r.out, b"OK");
        assert_eq!(r.caps_at_exit, Cap::Compute);
        assert_eq!(vm.account.out_bytes, 2);
        assert_eq!(r.cycles, 8);
    }

    #[test]
    fn bilisa64_custom3_out_buf_64bit_operands() {
        // sd "BILISA64" at 0x100, out_buf(0x100, 8).
        let mut code = prog(&[
            addi(1, 0, 0x100),
            addi(2, 0, 8),
            c3_out_buf(1, 2),
            c3_weaken(1),
            EBREAK,
        ]);
        code.resize(0x100, 0);
        code.extend_from_slice(b"BILISA64");
        let (_, r) = run_caps(&code, Cap::IoOutBounded);
        assert_eq!(r.exit, ExitReason::Halt);
        assert_eq!(r.out, b"BILISA64");

        // len = 1<<32: no u32 budget can admit it ⇒ OutOverflow, nothing charged/appended.
        let (vm, r) = run_caps(
            &prog(&[addi(1, 0, 0x100), addi(2, 0, 1), slli(2, 2, 32), c3_out_buf(1, 2), EBREAK]),
            Cap::IoOutBounded,
        );
        assert_eq!(r.exit, ExitReason::Fault(FaultKind::OutOverflow));
        assert_eq!(vm.account.out_bytes, 0);
        assert!(r.out.is_empty());

        // ptr = (1<<32) + 0x100: high bits are not truncated ⇒ MemOob, out unchanged.
        let (_, r) = run_caps(
            &prog(&[
                addi(1, 0, 1),
                slli(1, 1, 32),
                addi(1, 1, 0x100),
                addi(2, 0, 1),
                c3_out_buf(1, 2),
                EBREAK,
            ]),
            Cap::IoOutBounded,
        );
        assert_eq!(r.exit, ExitReason::Fault(FaultKind::MemOob));
        assert!(r.out.is_empty());

        // len = 0 is a no-op even with a wild ptr.
        let (_, r) = run_caps(&prog(&[addi(1, 0, -1), c3_out_buf(1, 0), EBREAK]), Cap::IoOutBounded);
        assert_eq!(r.exit, ExitReason::Halt);

        // Both over budget and OOB: OutOverflow wins (charge-first).
        let (_, r) = run_caps(
            &prog(&[addi(1, 0, -1), addi(2, 0, 9), c3_out_buf(1, 2), EBREAK]),
            Cap::IoOutBounded,
        );
        assert_eq!(r.exit, ExitReason::Fault(FaultKind::OutOverflow));
    }

    #[test]
    fn bilisa64_custom3_caps_and_strict_decode() {
        let mc = ExitReason::Fault(FaultKind::MissingCap);
        // out / out_buf without IoOutBounded
        assert_eq!(run_caps(&prog(&[c3_out(0), EBREAK]), Cap::Compute).1.exit, mc);
        assert_eq!(run_caps(&prog(&[c3_out_buf(0, 0), EBREAK]), Cap::Compute).1.exit, mc);
        // strengthen and unknown Cap byte
        assert_eq!(run_caps(&prog(&[c3_weaken(2), EBREAK]), Cap::Compute).1.exit, mc);
        assert_eq!(run_caps(&prog(&[c3_weaken(3), EBREAK]), Cap::IoOutBounded).1.exit, mc);
        // weaken to None: the *next* step faults on the Compute gate
        let (_, r) = run_caps(&prog(&[c3_weaken(0), addi(1, 0, 1), EBREAK]), Cap::Compute);
        assert_eq!((r.exit, r.cycles, r.caps_at_exit), (mc, 2, Cap::None));
        // strict decode ⇒ IllegalInsn(full word)
        for w in [
            c3_out(5) | (1 << 7),    // rd != x0
            c3_out(5) | (1 << 12),   // funct3 != 0
            c3_out(5) | (3 << 20),   // bil.out with rs2 != x0
            c3_weaken(1) | (5 << 15), // bil.weaken with rs1 != x0
            0x7b,                     // funct7 = 0
            (4 << 25) | 0x7b,         // unallocated funct7
        ] {
            let (_, r) = run_caps(&prog(&[w, EBREAK]), Cap::IoOutBounded);
            assert_eq!(r.exit, ExitReason::Fault(FaultKind::IllegalInsn(w)), "{w:#010x}");
        }
        // custom-1 is unallocated; custom-0 with an unallocated funct7 (3) is illegal; custom-2
        // is illegal under the flat tariff (the XL_SYS tile needs tariff_id = 2).
        for w in [0x0600_000bu32, 0x0400_002b, 0x0400_005b] {
            let (_, r) = run_caps(&prog(&[w, EBREAK]), Cap::IoOutBounded);
            assert_eq!(r.exit, ExitReason::Fault(FaultKind::IllegalInsn(w)));
        }
    }

    /// Cross-XLEN differential: the 14 sealed `bilisa/2` chamber workloads (RV32 images) run
    /// unchanged on the RV64 draft and must produce the same architectural result (exit, cycles,
    /// out, high-water, caps at exit) — while the artifact digests never alias.
    #[test]
    fn bilisa64_chamber_workloads_match_rv32() {
        use crate::bilisa::workloads as w;
        let jobs: [(&str, ChamberFixture); 14] = [
            ("policy_pass", w::fixture_policy_pass),
            ("policy_fail", w::fixture_policy_fail),
            ("rev4_pass", w::fixture_rev4_pass),
            ("rev4_fail", w::fixture_rev4_fail),
            ("rot4_pass", w::fixture_rot4_pass),
            ("rot4_fail", w::fixture_rot4_fail),
            ("sum4_pass", w::fixture_sum4_pass),
            ("sum4_fail", w::fixture_sum4_fail),
            ("cmp4_pass", w::fixture_cmp4_pass),
            ("cmp4_fail", w::fixture_cmp4_fail),
            ("lenn_pass", w::fixture_lenn_pass),
            ("lenn_fail", w::fixture_lenn_fail),
            ("pack2_pass", w::fixture_pack2_pass),
            ("pack2_fail", w::fixture_pack2_fail),
        ];
        for (name, f) in jobs {
            let (entry, code) = f();
            let mut v32 = BilVm::new_v2(&code, entry, w::v2_budget(), Cap::IoOutBounded).unwrap();
            let r32 = v32.run();
            let mut v64 =
                BilVm64::new(&code, entry as u64, w::v2_budget(), Cap::IoOutBounded).unwrap();
            let r64 = v64.run();
            assert_eq!(r32.exit, ExitReason::Halt, "{name} rv32");
            assert_eq!(r64.exit, r32.exit, "{name} exit");
            assert_eq!(r64.cycles, r32.cycles, "{name} cycles");
            assert_eq!(r64.out, r32.out, "{name} out");
            assert!(!r64.out.is_empty(), "{name} produced no out");
            assert_eq!(r64.mem_high_water, r32.mem_high_water, "{name} hw");
            assert_eq!(r64.caps_at_exit, r32.caps_at_exit, "{name} caps");
            assert_eq!(r64.out_digest, r32.out_digest, "{name} out digest");
            assert_ne!(
                bilisa64_artifact_digest(&r64),
                bilisa_artifact_digest(&r32),
                "{name} artifact must not alias"
            );
        }
    }

    /// DRAFT golden (unsealed; may change). Pinned to catch accidental semantic drift only.
    #[test]
    fn bilisa64_draft_golden_smoke() {
        let (_, code) = fixture_rv64_smoke();
        let (_, r) = run64(&code);
        assert_eq!(
            hex(&bilisa64_artifact_digest(&r)),
            "14434107eb733a1ea17437a828c08b4e1b91050a60d110505e0065943f28c50d"
        );
    }
}
