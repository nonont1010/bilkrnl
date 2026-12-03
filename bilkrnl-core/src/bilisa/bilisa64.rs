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
//! Scope: RV64I base only (64-bit `x[]`/PC, `*W` ops, `LWU`/`LD`/`SD`, 6-bit shamt). No custom
//! opcodes (custom-0/1/2/3 are all illegal; custom-1 stays unallocated), no M/A/C, no XL.
//! `EBREAK` halts, `ECALL` faults `EnvCall`, undefined encodings fault `IllegalInsn(word)`.
//! Cycle tariff is flat 1 per instruction (`tariff_id = 1`). Guest addresses must fit the
//! linear arena (< 4 GiB, in practice ≤ 1 MiB) else `MemOob`.

use alloc::vec::Vec;

use crate::budget::{BudgetAccount, BudgetError, ResourceBudget};
use crate::cap::Cap;
use crate::digest::sha256;
use crate::isa::{EnclaveResult, ExitReason, FaultKind, MAX_LINEAR_BYTES, PAGE_SIZE};

use super::digest::{exit_fault_code, TARIFF_ID_FLAT1};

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
        let mem_bytes = (budget.max_mem_pages as usize).saturating_mul(PAGE_SIZE);
        if mem_bytes == 0 || mem_bytes > MAX_LINEAR_BYTES {
            return Err(FaultKind::MemOob);
        }
        if (entry >= code.len() as u64 && !code.is_empty()) || entry & 3 != 0 {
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

    fn fetch(&self) -> Result<u32, FaultKind> {
        if self.pc & 3 != 0 || self.pc > usize::MAX as u64 - 4 {
            return Err(FaultKind::PcOob);
        }
        let o = self.pc as usize;
        match self.mem.get(o..o + 4) {
            Some(b) => Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]])),
            None => Err(FaultKind::PcOob),
        }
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
        let insn = self.fetch()?;
        let illegal = || Err(FaultKind::IllegalInsn(insn));
        let rd = ((insn >> 7) & 0x1f) as usize;
        let f3 = (insn >> 12) & 7;
        let rs1 = ((insn >> 15) & 0x1f) as usize;
        let rs2 = ((insn >> 20) & 0x1f) as usize;
        let f7 = insn >> 25;
        let next = pc.wrapping_add(4);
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
                    _ => return illegal(),
                };
                self.rw(rd, v);
            }
            0x0f => {
                if f3 != 0 || (insn >> 28) != 0 || insn == 0x0100_000f {
                    return illegal();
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

/// DRAFT `BKART64D` bytes:
///
/// ```text
/// "BKART64D" ‖ isa_id_u32_le(3) ‖ isa_version_u16_le(0=draft) ‖ xlen_u16_le(64)
///   ‖ tariff_id_u16_le ‖ fault_kind_u16_le ‖ exit_tag_u8 ‖ cycles_u64_le ‖ out_len_u32_le
///   ‖ out ‖ code_digest ‖ out_digest
/// ```
pub fn bilisa64_artifact_bytes(r: &EnclaveResult) -> Vec<u8> {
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
    v.extend_from_slice(&TARIFF_ID_FLAT1.to_le_bytes());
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
