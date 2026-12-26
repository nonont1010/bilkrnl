//! 6502-style soft ISA: linear address space, direct step, no speculative paths.

use alloc::vec::Vec;

use crate::budget::{BudgetAccount, BudgetError, ResourceBudget};
use crate::cap::Cap;
use crate::digest::sha256;

pub const PAGE_SIZE: usize = 4096;
pub const MAX_LINEAR_BYTES: usize = 256 * PAGE_SIZE; // 1 MiB hard ceiling

/// Exit reasons reported to the blast chamber.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExitReason {
    Halt,
    BudgetExceeded,
    Fault(FaultKind),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FaultKind {
    IllegalOpcode(u8),
    PcOob,
    MemOob,
    HostEscapeAttempt(u8),
    MissingCap,
    OutOverflow,
    /// BilISA `bilisa/2` only: `ECALL` retired (SoftISA never produces this).
    EnvCall,
    /// BilISA `bilisa/2` only: undefined encoding; payload is the full 32-bit word
    /// (SoftISA keeps `IllegalOpcode(u8)`).
    IllegalInsn(u32),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EnclaveResult {
    pub exit: ExitReason,
    pub out: Vec<u8>,
    pub cycles: u64,
    pub mem_high_water: u16,
    pub code_digest: [u8; 32],
    pub out_digest: [u8; 32],
    pub caps_at_exit: Cap,
}

/// Soft machine: accumulator + PC + linear RAM + bounded out buffer.
#[derive(Debug)]
pub struct Vm {
    pub mem: Vec<u8>,
    pub pc: u32,
    pub acc: u8,
    pub out: Vec<u8>,
    pub account: BudgetAccount,
    pub budget: ResourceBudget,
    pub caps: Cap,
    pub code_digest: [u8; 32],
    pub code_len: u32,
}

/// Opcodes. Values in 0xE0..=0xEF are reserved "host/EFI shaped" traps (TC-08).
#[repr(u8)]
#[derive(Clone, Copy)]
pub enum Op {
    Halt = 0x00,
    Nop = 0x01,
    LoadImm = 0x02,  // ACC <- imm8
    Load = 0x03,     // ACC <- mem[u16]
    Store = 0x04,    // mem[u16] <- ACC
    AddImm = 0x05,   // ACC <- ACC + imm8
    SubImm = 0x06,   // ACC <- ACC - imm8
    Jmp = 0x07,      // PC <- u16
    Jz = 0x08,       // if ACC==0 PC <- u16
    Out = 0x09,      // append ACC to out (needs IoOutBounded)
    Weaken = 0x0A,   // weaken caps to imm8 Cap
}

impl Vm {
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
        let mut mem = alloc::vec![0u8; mem_bytes];
        mem[..code.len()].copy_from_slice(code);
        let code_digest = sha256(code);
        Ok(Self {
            mem,
            pc: entry,
            acc: 0,
            out: Vec::new(),
            account: BudgetAccount::default(),
            budget,
            caps,
            code_digest,
            code_len: code.len() as u32,
        })
    }

    fn read_u8(&mut self) -> Result<u8, FaultKind> {
        let pc = self.pc as usize;
        if pc >= self.mem.len() {
            return Err(FaultKind::PcOob);
        }
        let b = self.mem[pc];
        self.pc = self.pc.wrapping_add(1);
        Ok(b)
    }

    fn read_u16(&mut self) -> Result<u16, FaultKind> {
        let lo = self.read_u8()? as u16;
        let hi = self.read_u8()? as u16;
        Ok(lo | (hi << 8))
    }

    fn mem_load(&mut self, addr: u16) -> Result<u8, FaultKind> {
        let a = addr as u32;
        self.account
            .note_addr(a, &self.budget)
            .map_err(|_| FaultKind::MemOob)?;
        let idx = a as usize;
        if idx >= self.mem.len() {
            return Err(FaultKind::MemOob);
        }
        Ok(self.mem[idx])
    }

    fn mem_store(&mut self, addr: u16, val: u8) -> Result<(), FaultKind> {
        let a = addr as u32;
        self.account
            .note_addr(a, &self.budget)
            .map_err(|_| FaultKind::MemOob)?;
        let idx = a as usize;
        if idx >= self.mem.len() {
            return Err(FaultKind::MemOob);
        }
        self.mem[idx] = val;
        Ok(())
    }

    /// Execute exactly one instruction. Commits or faults — no alternate-path prefetch.
    pub fn step(&mut self) -> Result<Option<ExitReason>, FaultKind> {
        match self.account.charge_cycle(&self.budget) {
            Err(BudgetError::CyclesExceeded { .. }) => return Ok(Some(ExitReason::BudgetExceeded)),
            Err(_) => unreachable!(),
            Ok(()) => {}
        }

        if self.caps < Cap::Compute {
            return Err(FaultKind::MissingCap);
        }

        let op = self.read_u8()?;

        // Host/EFI-shaped opcodes: hard fault, never side-effect host.
        if (0xE0..=0xEF).contains(&op) {
            return Err(FaultKind::HostEscapeAttempt(op));
        }

        match op {
            x if x == Op::Halt as u8 => Ok(Some(ExitReason::Halt)),
            x if x == Op::Nop as u8 => Ok(None),
            x if x == Op::LoadImm as u8 => {
                self.acc = self.read_u8()?;
                Ok(None)
            }
            x if x == Op::Load as u8 => {
                let addr = self.read_u16()?;
                self.acc = self.mem_load(addr)?;
                Ok(None)
            }
            x if x == Op::Store as u8 => {
                let addr = self.read_u16()?;
                self.mem_store(addr, self.acc)?;
                Ok(None)
            }
            x if x == Op::AddImm as u8 => {
                let imm = self.read_u8()?;
                self.acc = self.acc.wrapping_add(imm);
                Ok(None)
            }
            x if x == Op::SubImm as u8 => {
                let imm = self.read_u8()?;
                self.acc = self.acc.wrapping_sub(imm);
                Ok(None)
            }
            x if x == Op::Jmp as u8 => {
                let addr = self.read_u16()?;
                if addr as usize >= self.mem.len() {
                    return Err(FaultKind::PcOob);
                }
                self.pc = addr as u32;
                Ok(None)
            }
            x if x == Op::Jz as u8 => {
                let addr = self.read_u16()?;
                if self.acc == 0 {
                    if addr as usize >= self.mem.len() {
                        return Err(FaultKind::PcOob);
                    }
                    self.pc = addr as u32;
                }
                Ok(None)
            }
            x if x == Op::Out as u8 => {
                if self.caps < Cap::IoOutBounded {
                    return Err(FaultKind::MissingCap);
                }
                match self.account.charge_out(1, &self.budget) {
                    Err(BudgetError::OutBytesExceeded { .. }) => {
                        return Err(FaultKind::OutOverflow);
                    }
                    Err(_) => unreachable!(),
                    Ok(()) => {}
                }
                crate::wipe::extend_wiping(&mut self.out, &[self.acc]);
                Ok(None)
            }
            x if x == Op::Weaken as u8 => {
                let raw = self.read_u8()?;
                let to = Cap::from_u8(raw).ok_or(FaultKind::IllegalOpcode(raw))?;
                self.caps = crate::cap::CapPoset::weaken(self.caps, to)
                    .map_err(|_| FaultKind::MissingCap)?;
                Ok(None)
            }
            other => Err(FaultKind::IllegalOpcode(other)),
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

    /// Zeroize linear memory and out buffer (dispose helper).
    pub fn zeroize(&mut self) {
        crate::wipe::wipe(&mut self.mem);
        crate::wipe::wipe(&mut self.out);
        self.out.clear();
        self.acc = 0;
        self.pc = 0;
        self.caps = Cap::None;
        self.account = BudgetAccount::default();
    }
}

/// A VM dropped without [`Vm::zeroize`] still must not free guest data.
impl Drop for Vm {
    fn drop(&mut self) {
        self.zeroize();
    }
}

/// Assemble a tiny "write OK\\n and Halt" fixture used by e2e tests.
pub fn fixture_ok_program() -> Vec<u8> {
    // LOAD_IMM 'O'; OUT; LOAD_IMM 'K'; OUT; LOAD_IMM '\n'; OUT; HALT
    alloc::vec![
        Op::LoadImm as u8,
        b'O',
        Op::Out as u8,
        Op::LoadImm as u8,
        b'K',
        Op::Out as u8,
        Op::LoadImm as u8,
        b'\n',
        Op::Out as u8,
        Op::Halt as u8,
    ]
}

/// Sealed policy-gate image (PASS): candidate `0x2A` at `@0`, entry=1.
///
/// Bytes match `tools/bil1asm/examples/policy_pass.bil1.ir` (B3.1). SoftISA needs
/// `Compute` to execute `Halt`, so the program weakens `IoOutBounded → Compute`.
pub fn fixture_policy_pass_program() -> (u32, Vec<u8>) {
    (
        1,
        alloc::vec![
            0x2a, // candidate
            0x03, 0x00, 0x00, 0x06, 0x2a, 0x08, 0x2b, 0x00, // ld @0; subi 0x2A; jz pass
            0x03, 0x00, 0x00, 0x06, 0x55, 0x08, 0x2b, 0x00, // ld @0; subi 0x55; jz pass
            0x03, 0x00, 0x00, 0x06, 0x7f, 0x08, 0x2b, 0x00, // ld @0; subi 0x7F; jz pass
            0x02, 0x46, 0x09, 0x02, 0x41, 0x09, 0x02, 0x49, 0x09, 0x02, 0x4c, 0x09, 0x02, 0x0a,
            0x09, // FAIL\n
            0x0a, 0x01, 0x00, // weaken Compute; halt
            0x02, 0x50, 0x09, 0x02, 0x41, 0x09, 0x02, 0x53, 0x09, 0x02, 0x53, 0x09, 0x02, 0x0a,
            0x09, // PASS\n
            0x0a, 0x01, 0x00, // weaken Compute; halt
        ],
    )
}

/// Sealed policy-gate image (FAIL): candidate `0x00` at `@0`, same code as PASS twin.
pub fn fixture_policy_fail_program() -> (u32, Vec<u8>) {
    let (entry, mut code) = fixture_policy_pass_program();
    code[0] = 0x00;
    (entry, code)
}

/// Sealed attested-reverse workload (PASS): four sealed bytes `@0..@3` = `BIL!`,
/// entry=4; program Outs them in reverse (`!LIB`) then weakens to Compute and Halts.
///
/// Bytes match `tools/bil1asm/examples/rev4_pass.bil1.ir`. Digests bind the sealed
/// payload via `code_digest`; a consumer ratifies ExactBytes(`!LIB`).
pub fn fixture_rev4_pass_program() -> (u32, Vec<u8>) {
    (
        4,
        alloc::vec![
            b'B', b'I', b'L', b'!', // sealed payload @0..@3
            // ld @3; out; ld @2; out; ld @1; out; ld @0; out
            0x03, 0x03, 0x00, 0x09, // ld @3; out
            0x03, 0x02, 0x00, 0x09, // ld @2; out
            0x03, 0x01, 0x00, 0x09, // ld @1; out
            0x03, 0x00, 0x00, 0x09, // ld @0; out
            0x0a, 0x01, // weaken Compute
            0x00, // halt
        ],
    )
}

/// Negative twin: sealed `XXXX` → Out `XXXX` (not `!LIB`).
pub fn fixture_rev4_fail_program() -> (u32, Vec<u8>) {
    let (entry, mut code) = fixture_rev4_pass_program();
    code[0] = b'X';
    code[1] = b'X';
    code[2] = b'X';
    code[3] = b'X';
    (entry, code)
}

/// Sealed attested left-rotate workload (PASS): four sealed bytes `@0..@3` = `BIL1`,
/// entry=4; program Outs them rotated left by one (`IL1B`) then weakens to Compute and Halts.
///
/// Bytes match `tools/bil1asm/examples/rot4_pass.bil1.ir`. Digests bind the sealed
/// payload via `code_digest`; a consumer ratifies ExactBytes(`IL1B`).
pub fn fixture_rot4_pass_program() -> (u32, Vec<u8>) {
    (
        4,
        alloc::vec![
            b'B', b'I', b'L', b'1', // sealed payload @0..@3
            // ld @1; out; ld @2; out; ld @3; out; ld @0; out
            0x03, 0x01, 0x00, 0x09, // ld @1; out
            0x03, 0x02, 0x00, 0x09, // ld @2; out
            0x03, 0x03, 0x00, 0x09, // ld @3; out
            0x03, 0x00, 0x00, 0x09, // ld @0; out
            0x0a, 0x01, // weaken Compute
            0x00, // halt
        ],
    )
}

/// Negative twin: sealed `XXXX` → Out `XXXX` (not `IL1B`).
pub fn fixture_rot4_fail_program() -> (u32, Vec<u8>) {
    let (entry, mut code) = fixture_rot4_pass_program();
    code[0] = b'X';
    code[1] = b'X';
    code[2] = b'X';
    code[3] = b'X';
    (entry, code)
}

/// Sealed wrapping checksum (PASS): four sealed bytes `@0..@3` = `03 05 07 01`,
/// entry=4; program folds them into one Out byte `0x10` via scratch `@4`/`@5`
/// add-loops, then weakens to Compute and Halts.
///
/// Bytes match `tools/bil1asm/examples/sum4_pass.bil1.ir`. Digests bind the sealed
/// payload via `code_digest`; a consumer ratifies ExactBytes(`\x10`).
pub fn fixture_sum4_pass_program() -> (u32, Vec<u8>) {
    (
        4,
        alloc::vec![
            0x03, 0x05, 0x07, 0x01, // sealed payload @0..@3 (sum → 0x10)
            // ldi 0; st @4
            0x02, 0x00, 0x04, 0x04, 0x00,
            // add sealed[0] via @5 counter
            0x03, 0x00, 0x00, 0x04, 0x05, 0x00, // ld @0; st @5
            0x03, 0x05, 0x00, 0x08, 0x25, 0x00, // ld @5; jz done0
            0x06, 0x01, 0x04, 0x05, 0x00, // subi 1; st @5
            0x03, 0x04, 0x00, 0x05, 0x01, 0x04, 0x04, 0x00, // ld @4; addi 1; st @4
            0x07, 0x0f, 0x00, // jmp add0
            // add sealed[1]
            0x03, 0x01, 0x00, 0x04, 0x05, 0x00,
            0x03, 0x05, 0x00, 0x08, 0x41, 0x00,
            0x06, 0x01, 0x04, 0x05, 0x00,
            0x03, 0x04, 0x00, 0x05, 0x01, 0x04, 0x04, 0x00,
            0x07, 0x2b, 0x00,
            // add sealed[2]
            0x03, 0x02, 0x00, 0x04, 0x05, 0x00,
            0x03, 0x05, 0x00, 0x08, 0x5d, 0x00,
            0x06, 0x01, 0x04, 0x05, 0x00,
            0x03, 0x04, 0x00, 0x05, 0x01, 0x04, 0x04, 0x00,
            0x07, 0x47, 0x00,
            // add sealed[3]
            0x03, 0x03, 0x00, 0x04, 0x05, 0x00,
            0x03, 0x05, 0x00, 0x08, 0x79, 0x00,
            0x06, 0x01, 0x04, 0x05, 0x00,
            0x03, 0x04, 0x00, 0x05, 0x01, 0x04, 0x04, 0x00,
            0x07, 0x63, 0x00,
            // ld @4; out; weaken Compute; halt
            0x03, 0x04, 0x00, 0x09, 0x0a, 0x01, 0x00,
        ],
    )
}

/// Negative twin: sealed zeros → Out `0x00` (same instruction stream).
pub fn fixture_sum4_fail_program() -> (u32, Vec<u8>) {
    let (entry, mut code) = fixture_sum4_pass_program();
    code[0] = 0x00;
    code[1] = 0x00;
    code[2] = 0x00;
    code[3] = 0x00;
    (entry, code)
}

/// Sealed 4-byte equality (PASS): `@0..@3` = A = `AA BB CC DD`, `@4..@7` = B = same,
/// entry=8; program compares `A[i] == B[i]` for `i = 0..3` and Outs `0x01` if all
/// match, else `0x00`, then weakens to Compute and Halts.
///
/// SoftISA has no register-register compare, so each step self-patches the imm8 of a
/// `subi` with `A[i]` (`ld @i; st @imm`), loads `B[i]`, and `jz`s on `B[i] - A[i] == 0`.
/// Bytes match `tools/bil1asm/examples/cmp4_pass.bil1.ir`. Digests bind the sealed
/// payload via `code_digest`; a consumer ratifies ExactBytes(`\x01`).
pub fn fixture_cmp4_pass_program() -> (u32, Vec<u8>) {
    (
        8,
        alloc::vec![
            0xaa, 0xbb, 0xcc, 0xdd, // A @0..@3
            0xaa, 0xbb, 0xcc, 0xdd, // B @4..@7
            // cmp0 (@8): ld @0; st @18 (imm of subi); ld @4; subi _; jz ok0; jmp fail
            0x03, 0x00, 0x00, 0x04, 0x12, 0x00, 0x03, 0x04, 0x00, 0x06, 0x00, 0x08, 0x19, 0x00,
            0x07, 0x52, 0x00,
            // cmp1 (@25): ld @1; st @35; ld @5; subi _; jz ok1; jmp fail
            0x03, 0x01, 0x00, 0x04, 0x23, 0x00, 0x03, 0x05, 0x00, 0x06, 0x00, 0x08, 0x2a, 0x00,
            0x07, 0x52, 0x00,
            // cmp2 (@42): ld @2; st @52; ld @6; subi _; jz ok2; jmp fail
            0x03, 0x02, 0x00, 0x04, 0x34, 0x00, 0x03, 0x06, 0x00, 0x06, 0x00, 0x08, 0x3b, 0x00,
            0x07, 0x52, 0x00,
            // cmp3 (@59): ld @3; st @69; ld @7; subi _; jz ok3; jmp fail
            0x03, 0x03, 0x00, 0x04, 0x45, 0x00, 0x03, 0x07, 0x00, 0x06, 0x00, 0x08, 0x4c, 0x00,
            0x07, 0x52, 0x00,
            // ok3 (@76): ldi 1; out; weaken Compute; halt
            0x02, 0x01, 0x09, 0x0a, 0x01, 0x00,
            // fail (@82): ldi 0; out; weaken Compute; halt
            0x02, 0x00, 0x09, 0x0a, 0x01, 0x00,
        ],
    )
}

/// Negative twin: `B[0] = 0x00` differs from `A[0] = 0xAA` → Out `0x00` (same instruction stream).
pub fn fixture_cmp4_fail_program() -> (u32, Vec<u8>) {
    let (entry, mut code) = fixture_cmp4_pass_program();
    code[4] = 0x00;
    (entry, code)
}

/// Sealed length-prefixed emit (PASS): `@0` = `N` = 3, `@1..@4` = payload `41 42 43 00`,
/// entry=5; program Outs exactly `N` payload bytes (`ABC`), counting `@0` down in place
/// (`st` keeps ACC, so `jz` tests the decremented count), then weakens to Compute and Halts.
///
/// Valid for `N <= 4`. Bytes match `tools/bil1asm/examples/lenN_pass.bil1.ir`. Digests bind
/// the sealed `N` + payload via `code_digest`; a consumer ratifies ExactBytes(`ABC`).
pub fn fixture_lenn_pass_program() -> (u32, Vec<u8>) {
    (
        5,
        alloc::vec![
            0x03, 0x41, 0x42, 0x43, 0x00, // N @0, payload @1..@4
            // start (@5): ld @0; jz done (@60)
            0x03, 0x00, 0x00, 0x08, 0x3c, 0x00,
            // ld @1; out
            0x03, 0x01, 0x00, 0x09,
            // ld @0; subi 1; st @0; jz done
            0x03, 0x00, 0x00, 0x06, 0x01, 0x04, 0x00, 0x00, 0x08, 0x3c, 0x00,
            // ld @2; out
            0x03, 0x02, 0x00, 0x09,
            // ld @0; subi 1; st @0; jz done
            0x03, 0x00, 0x00, 0x06, 0x01, 0x04, 0x00, 0x00, 0x08, 0x3c, 0x00,
            // ld @3; out
            0x03, 0x03, 0x00, 0x09,
            // ld @0; subi 1; st @0; jz done
            0x03, 0x00, 0x00, 0x06, 0x01, 0x04, 0x00, 0x00, 0x08, 0x3c, 0x00,
            // ld @4; out
            0x03, 0x04, 0x00, 0x09,
            // done (@60): weaken Compute; halt
            0x0a, 0x01, 0x00,
        ],
    )
}

/// Negative twin: `N = 2` (`code[0] = 0x02`) → Out `AB` (same instruction stream).
pub fn fixture_lenn_fail_program() -> (u32, Vec<u8>) {
    let (entry, mut code) = fixture_lenn_pass_program();
    code[0] = 0x02;
    (entry, code)
}

/// Sealed nibble pack (PASS): `@0` = hi = `0x0A`, `@1` = lo = `0x0B`, entry=2; program
/// computes `(hi << 4) | lo` = `0xAB` and Outs it, then weakens to Compute and Halts.
///
/// SoftISA has no shift opcode: `@2` accumulates the result (overwriting the
/// already-executed first opcode byte), `hi` ticks of `addi 16` then `lo` ticks of `addi 1`,
/// counting `@0` / `@1` down in place. Bytes match `tools/bil1asm/examples/pack2_pass.bil1.ir`.
/// A consumer ratifies ExactBytes(`\xab`).
pub fn fixture_pack2_pass_program() -> (u32, Vec<u8>) {
    (
        2,
        alloc::vec![
            0x0a, 0x0b, // hi @0, lo @1
            // start (@2): ldi 0; st @2
            0x02, 0x00, 0x04, 0x02, 0x00,
            // hi_loop (@7): ld @0; jz hi_done (@29); subi 1; st @0
            0x03, 0x00, 0x00, 0x08, 0x1d, 0x00, 0x06, 0x01, 0x04, 0x00, 0x00,
            // ld @2; addi 16; st @2; jmp hi_loop
            0x03, 0x02, 0x00, 0x05, 0x10, 0x04, 0x02, 0x00, 0x07, 0x07, 0x00,
            // lo_loop (@29): ld @1; jz lo_done (@51); subi 1; st @1
            0x03, 0x01, 0x00, 0x08, 0x33, 0x00, 0x06, 0x01, 0x04, 0x01, 0x00,
            // ld @2; addi 1; st @2; jmp lo_loop
            0x03, 0x02, 0x00, 0x05, 0x01, 0x04, 0x02, 0x00, 0x07, 0x1d, 0x00,
            // lo_done (@51): ld @2; out; weaken Compute; halt
            0x03, 0x02, 0x00, 0x09, 0x0a, 0x01, 0x00,
        ],
    )
}

/// Negative twin: `lo = 0x00` (`code[1] = 0x00`) → Out `0xA0` (same instruction stream).
pub fn fixture_pack2_fail_program() -> (u32, Vec<u8>) {
    let (entry, mut code) = fixture_pack2_pass_program();
    code[1] = 0x00;
    (entry, code)
}
