//! `bilisa/2` acceptance suite: the seven SoftISA sealed workloads ported to idiomatic RV32I
//! + `bil.out` / `bil.out_buf` + `bil.weaken Compute` + `EBREAK`.
//!
//! Each port keeps the SoftISA **sealed payload and `ExactBytes`**; `cycles`, `code_digest` and
//! the (BKART2) artifact digest differ by design (different ISA, `bilisa/2` framing). Fail twins
//! mutate the sealed payload only — the instruction stream is byte-identical to the pass twin.
//!
//! Image layout (raw RV32I, entry `0`, no `BIL1` header): code at `0x000..`, zero pad, sealed
//! data at [`DATA`] (`0x100`). The VM starts with `IoOutBounded` and every job drops to
//! `Compute` right before `EBREAK` (ratify ceiling `Compute`).

use alloc::vec::Vec;

use crate::budget::ResourceBudget;
use crate::cap::Cap;
use crate::chamber::{OutPred, RatifySpec};
use crate::isa::{EnclaveResult, ExitReason, FaultKind};

use super::slot::{bil_blast, bil_blast_with_tariff, BilBlastError, BilIsaEnclaveSlot, BilLoadError};
use super::{BilPath, BilTariff};

/// Guest address of the sealed data block in every ported image.
pub const DATA: u32 = 0x100;
/// Cycle ceiling for every `bilisa2_*` ratify spec (actual per-job counts pinned in tests).
pub const V2_MAX_CYCLES: u64 = 64;
/// `out` ceiling for every `bilisa2_*` job.
pub const V2_MAX_OUT_BYTES: u32 = 8;

/// Budget for running a ported workload (matches its ratify spec).
pub const fn v2_budget() -> ResourceBudget {
    ResourceBudget::new(V2_MAX_CYCLES, V2_MAX_OUT_BYTES, 1)
}

/// Tiny label-resolving RV32I assembler (also used by host fixtures/tests).
#[derive(Default)]
pub struct Asm {
    words: Vec<u32>,
    labels: Vec<Option<usize>>,
    fixups: Vec<(usize, usize, bool)>, // (word index, label, is_jal)
}

/// Label handle for [`Asm`].
#[derive(Clone, Copy)]
pub struct Label(usize);

fn enc_i(op: u32, f3: u32, rd: u32, rs1: u32, imm: i32) -> u32 {
    ((imm as u32 & 0xfff) << 20) | (rs1 << 15) | (f3 << 12) | (rd << 7) | op
}

fn enc_r(op: u32, f7: u32, f3: u32, rd: u32, rs1: u32, rs2: u32) -> u32 {
    (f7 << 25) | (rs2 << 20) | (rs1 << 15) | (f3 << 12) | (rd << 7) | op
}

fn enc_s(f3: u32, rs2: u32, rs1: u32, imm: i32) -> u32 {
    let u = imm as u32;
    ((u >> 5) & 0x7f) << 25
        | (rs2 << 20)
        | (rs1 << 15)
        | (f3 << 12)
        | ((u & 0x1f) << 7)
        | 0x23
}

fn patch_b(word: u32, off: i32) -> u32 {
    let i = off as u32;
    word | (((i >> 12) & 1) << 31)
        | (((i >> 5) & 0x3f) << 25)
        | (((i >> 1) & 0xf) << 8)
        | (((i >> 11) & 1) << 7)
}

fn patch_j(word: u32, off: i32) -> u32 {
    let i = off as u32;
    word | (((i >> 20) & 1) << 31)
        | (((i >> 1) & 0x3ff) << 21)
        | (((i >> 11) & 1) << 20)
        | (((i >> 12) & 0xff) << 12)
}

impl Asm {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn label(&mut self) -> Label {
        self.labels.push(None);
        Label(self.labels.len() - 1)
    }

    pub fn bind(&mut self, l: Label) {
        self.labels[l.0] = Some(self.words.len());
    }

    pub fn raw(&mut self, w: u32) {
        self.words.push(w);
    }

    pub fn addi(&mut self, rd: u32, rs1: u32, imm: i32) {
        self.raw(enc_i(0x13, 0, rd, rs1, imm));
    }

    pub fn lui(&mut self, rd: u32, imm20: u32) {
        self.raw(((imm20 & 0xfffff) << 12) | (rd << 7) | 0x37);
    }

    pub fn slli(&mut self, rd: u32, rs1: u32, shamt: u32) {
        self.raw(enc_i(0x13, 1, rd, rs1, shamt as i32));
    }

    pub fn lbu(&mut self, rd: u32, rs1: u32, imm: i32) {
        self.raw(enc_i(0x03, 4, rd, rs1, imm));
    }

    pub fn sb(&mut self, rs2: u32, rs1: u32, imm: i32) {
        self.raw(enc_s(0, rs2, rs1, imm));
    }

    pub fn sh(&mut self, rs2: u32, rs1: u32, imm: i32) {
        self.raw(enc_s(1, rs2, rs1, imm));
    }

    pub fn sw(&mut self, rs2: u32, rs1: u32, imm: i32) {
        self.raw(enc_s(2, rs2, rs1, imm));
    }

    pub fn add(&mut self, rd: u32, rs1: u32, rs2: u32) {
        self.raw(enc_r(0x33, 0, 0, rd, rs1, rs2));
    }

    pub fn or(&mut self, rd: u32, rs1: u32, rs2: u32) {
        self.raw(enc_r(0x33, 0, 6, rd, rs1, rs2));
    }

    pub fn beq(&mut self, rs1: u32, rs2: u32, to: Label) {
        self.branch(0, rs1, rs2, to);
    }

    pub fn bne(&mut self, rs1: u32, rs2: u32, to: Label) {
        self.branch(1, rs1, rs2, to);
    }

    fn branch(&mut self, f3: u32, rs1: u32, rs2: u32, to: Label) {
        self.fixups.push((self.words.len(), to.0, false));
        self.raw((rs2 << 20) | (rs1 << 15) | (f3 << 12) | 0x63);
    }

    /// `jal x0, to`
    pub fn j(&mut self, to: Label) {
        self.fixups.push((self.words.len(), to.0, true));
        self.raw(0x6f);
    }

    /// `bil.weaken <cap>` (custom-3 `funct7=1`, Cap byte in the `rs2` slot).
    pub fn weaken(&mut self, cap: Cap) {
        self.raw((1 << 25) | ((cap.as_u8() as u32) << 20) | 0x7b);
    }

    /// `bil.out rs1` (custom-3 `funct7=2`).
    pub fn out(&mut self, rs1: u32) {
        self.raw((2 << 25) | (rs1 << 15) | 0x7b);
    }

    /// `bil.out_buf rs1(ptr), rs2(len)` (custom-3 `funct7=3`).
    pub fn out_buf(&mut self, ptr: u32, len: u32) {
        self.raw((3 << 25) | (len << 20) | (ptr << 15) | 0x7b);
    }

    pub fn ebreak(&mut self) {
        self.raw(0x0010_0073);
    }

    pub fn ecall(&mut self) {
        self.raw(0x0000_0073);
    }

    /// Resolve labels → little-endian code bytes.
    pub fn finish(mut self) -> Vec<u8> {
        for (at, label, is_jal) in core::mem::take(&mut self.fixups) {
            let target = self.labels[label].expect("unbound label");
            let off = (target as i32 - at as i32) * 4;
            self.words[at] = if is_jal {
                patch_j(self.words[at], off)
            } else {
                patch_b(self.words[at], off)
            };
        }
        let mut v = Vec::with_capacity(self.words.len() * 4);
        for w in &self.words {
            v.extend_from_slice(&w.to_le_bytes());
        }
        v
    }
}

/// Code bytes zero-padded to [`DATA`], followed by `data`.
fn image(code: Vec<u8>, data: &[u8]) -> Vec<u8> {
    assert!(code.len() <= DATA as usize, "code overruns data block");
    let mut img = code;
    img.resize(DATA as usize, 0);
    img.extend_from_slice(data);
    img
}

/// Common tail: drop `IoOutBounded` → `Compute`, then `EBREAK` (Halt).
fn tail(a: &mut Asm) {
    a.weaken(Cap::Compute);
    a.ebreak();
}

fn fixture_policy(candidate: u8) -> (u32, Vec<u8>) {
    let mut a = Asm::new();
    let (pass, done) = (a.label(), a.label());
    a.addi(1, 0, DATA as i32);
    a.lbu(5, 1, 0); // candidate
    for ok in [0x2a, 0x55, 0x7f] {
        a.addi(6, 0, ok);
        a.beq(5, 6, pass);
    }
    a.addi(2, 1, 6); // "FAIL\n"
    a.addi(3, 0, 5);
    a.out_buf(2, 3);
    a.j(done);
    a.bind(pass);
    a.addi(2, 1, 1); // "PASS\n"
    a.addi(3, 0, 5);
    a.out_buf(2, 3);
    a.bind(done);
    tail(&mut a);
    let mut data = alloc::vec![candidate];
    data.extend_from_slice(b"PASS\nFAIL\n");
    (0, image(a.finish(), &data))
}

/// Sealed policy gate: candidate `0x2A` ∈ {`0x2A`,`0x55`,`0x7F`} → `PASS\n`.
pub fn fixture_policy_pass() -> (u32, Vec<u8>) {
    fixture_policy(0x2a)
}

/// Fail twin: candidate `0x00` → `FAIL\n`.
pub fn fixture_policy_fail() -> (u32, Vec<u8>) {
    fixture_policy(0x00)
}

fn fixture_rev4(payload: [u8; 4]) -> (u32, Vec<u8>) {
    let mut a = Asm::new();
    a.addi(1, 0, DATA as i32);
    for i in (0..4).rev() {
        a.lbu(5, 1, i);
        a.out(5);
    }
    tail(&mut a);
    (0, image(a.finish(), &payload))
}

/// `BIL!` → `!LIB`.
pub fn fixture_rev4_pass() -> (u32, Vec<u8>) {
    fixture_rev4(*b"BIL!")
}

/// Fail twin: `XXXX` → `XXXX`.
pub fn fixture_rev4_fail() -> (u32, Vec<u8>) {
    fixture_rev4(*b"XXXX")
}

fn fixture_rot4(payload: [u8; 4]) -> (u32, Vec<u8>) {
    let mut a = Asm::new();
    a.addi(1, 0, DATA as i32);
    a.addi(2, 1, 1);
    a.addi(3, 0, 3);
    a.out_buf(2, 3); // payload[1..4]
    a.lbu(5, 1, 0);
    a.out(5); // payload[0]
    tail(&mut a);
    (0, image(a.finish(), &payload))
}

/// `BIL1` → `IL1B`.
pub fn fixture_rot4_pass() -> (u32, Vec<u8>) {
    fixture_rot4(*b"BIL1")
}

/// Fail twin: `XXXX` → `XXXX`.
pub fn fixture_rot4_fail() -> (u32, Vec<u8>) {
    fixture_rot4(*b"XXXX")
}

fn fixture_sum4(payload: [u8; 4]) -> (u32, Vec<u8>) {
    let mut a = Asm::new();
    let lp = a.label();
    a.addi(1, 0, DATA as i32);
    a.addi(2, 0, 0); // sum
    a.addi(3, 1, 0); // p
    a.addi(4, 1, 4); // end
    a.bind(lp);
    a.lbu(5, 3, 0);
    a.add(2, 2, 5);
    a.addi(3, 3, 1);
    a.bne(3, 4, lp);
    a.out(2); // low 8 bits of the wrapping sum
    tail(&mut a);
    (0, image(a.finish(), &payload))
}

/// `03 05 07 01` → `\x10`.
pub fn fixture_sum4_pass() -> (u32, Vec<u8>) {
    fixture_sum4([0x03, 0x05, 0x07, 0x01])
}

/// Fail twin: zeros → `\x00`.
pub fn fixture_sum4_fail() -> (u32, Vec<u8>) {
    fixture_sum4([0; 4])
}

fn fixture_cmp4(a_bytes: [u8; 4], b_bytes: [u8; 4]) -> (u32, Vec<u8>) {
    let mut a = Asm::new();
    let (lp, fail, done) = (a.label(), a.label(), a.label());
    a.addi(1, 0, DATA as i32);
    a.addi(2, 1, 0); // pa
    a.addi(3, 1, 4); // pb
    a.addi(4, 1, 4); // end of A
    a.bind(lp);
    a.lbu(5, 2, 0);
    a.lbu(6, 3, 0);
    a.bne(5, 6, fail);
    a.addi(2, 2, 1);
    a.addi(3, 3, 1);
    a.bne(2, 4, lp);
    a.addi(7, 0, 1);
    a.out(7);
    a.j(done);
    a.bind(fail);
    a.out(0);
    a.bind(done);
    tail(&mut a);
    let mut data = Vec::new();
    data.extend_from_slice(&a_bytes);
    data.extend_from_slice(&b_bytes);
    (0, image(a.finish(), &data))
}

/// `A == B == AA BB CC DD` → `\x01`.
pub fn fixture_cmp4_pass() -> (u32, Vec<u8>) {
    fixture_cmp4([0xaa, 0xbb, 0xcc, 0xdd], [0xaa, 0xbb, 0xcc, 0xdd])
}

/// Fail twin: `B[0] = 0x00` → `\x00`.
pub fn fixture_cmp4_fail() -> (u32, Vec<u8>) {
    fixture_cmp4([0xaa, 0xbb, 0xcc, 0xdd], [0x00, 0xbb, 0xcc, 0xdd])
}

fn fixture_lenn(n: u8) -> (u32, Vec<u8>) {
    let mut a = Asm::new();
    a.addi(1, 0, DATA as i32);
    a.lbu(3, 1, 0); // N
    a.addi(2, 1, 1); // payload ptr
    a.out_buf(2, 3); // exactly N bytes, all-or-nothing
    tail(&mut a);
    (0, image(a.finish(), &[n, 0x41, 0x42, 0x43, 0x00]))
}

/// `N = 3`, payload `41 42 43 00` → `ABC`.
pub fn fixture_lenn_pass() -> (u32, Vec<u8>) {
    fixture_lenn(3)
}

/// Fail twin: `N = 2` → `AB`.
pub fn fixture_lenn_fail() -> (u32, Vec<u8>) {
    fixture_lenn(2)
}

fn fixture_pack2(hi: u8, lo: u8) -> (u32, Vec<u8>) {
    let mut a = Asm::new();
    a.addi(1, 0, DATA as i32);
    a.lbu(5, 1, 0);
    a.lbu(6, 1, 1);
    a.slli(5, 5, 4);
    a.or(5, 5, 6);
    a.out(5);
    tail(&mut a);
    (0, image(a.finish(), &[hi, lo]))
}

/// `hi = 0x0A`, `lo = 0x0B` → `\xab`.
pub fn fixture_pack2_pass() -> (u32, Vec<u8>) {
    fixture_pack2(0x0a, 0x0b)
}

/// Fail twin: `lo = 0x00` → `\xa0`.
pub fn fixture_pack2_fail() -> (u32, Vec<u8>) {
    fixture_pack2(0x0a, 0x00)
}

/// One ported SoftISA workload.
#[derive(Clone, Copy)]
pub struct V2Workload {
    /// SoftISA-style short name (`policy`, `rev4`, ..., `lenN`, `pack2`).
    pub name: &'static str,
    /// Registry / job name (`bilisa2_<name>`).
    pub job: &'static str,
    pub pass: fn() -> (u32, Vec<u8>),
    pub fail: fn() -> (u32, Vec<u8>),
    /// `ExactBytes` of the pass twin (identical to the SoftISA workload).
    pub pass_out: &'static [u8],
    /// `ExactBytes` of the fail twin (identical to the SoftISA fail spec).
    pub fail_out: &'static [u8],
}

impl V2Workload {
    pub fn spec_pass(&self) -> RatifySpec {
        spec(self.pass_out)
    }

    pub fn spec_fail(&self) -> RatifySpec {
        spec(self.fail_out)
    }
}

fn spec(out: &'static [u8]) -> RatifySpec {
    RatifySpec {
        allowed_exits: &[ExitReason::Halt],
        max_cycles: V2_MAX_CYCLES,
        max_out_bytes: V2_MAX_OUT_BYTES,
        required_caps_ceiling: Cap::Compute,
        out_predicate: OutPred::ExactBytes(out),
    }
}

/// The seven ported workloads, in `job_list` order.
pub const V2_WORKLOADS: [V2Workload; 7] = [
    V2Workload {
        name: "policy",
        job: "bilisa2_policy",
        pass: fixture_policy_pass,
        fail: fixture_policy_fail,
        pass_out: b"PASS\n",
        fail_out: b"FAIL\n",
    },
    V2Workload {
        name: "rev4",
        job: "bilisa2_rev4",
        pass: fixture_rev4_pass,
        fail: fixture_rev4_fail,
        pass_out: b"!LIB",
        fail_out: b"XXXX",
    },
    V2Workload {
        name: "rot4",
        job: "bilisa2_rot4",
        pass: fixture_rot4_pass,
        fail: fixture_rot4_fail,
        pass_out: b"IL1B",
        fail_out: b"XXXX",
    },
    V2Workload {
        name: "sum4",
        job: "bilisa2_sum4",
        pass: fixture_sum4_pass,
        fail: fixture_sum4_fail,
        pass_out: b"\x10",
        fail_out: b"\x00",
    },
    V2Workload {
        name: "cmp4",
        job: "bilisa2_cmp4",
        pass: fixture_cmp4_pass,
        fail: fixture_cmp4_fail,
        pass_out: b"\x01",
        fail_out: b"\x00",
    },
    V2Workload {
        name: "lenN",
        job: "bilisa2_lenN",
        pass: fixture_lenn_pass,
        fail: fixture_lenn_fail,
        pass_out: b"ABC",
        fail_out: b"AB",
    },
    V2Workload {
        name: "pack2",
        job: "bilisa2_pack2",
        pass: fixture_pack2_pass,
        fail: fixture_pack2_fail,
        pass_out: b"\xab",
        fail_out: b"\xa0",
    },
];

/// Lookup by registry job name (`bilisa2_<name>`).
pub fn v2_workload(job: &str) -> Option<&'static V2Workload> {
    V2_WORKLOADS.iter().find(|w| w.job == job)
}

/// Run a `bilisa/2` image under the standard workload budget with `IoOutBounded` through the
/// typed [`BilIsaEnclaveSlot`] lifecycle (load → run → dispose) and return the result for
/// ratification.
pub fn run_v2(entry: u32, code: &[u8]) -> Result<EnclaveResult, FaultKind> {
    run_v2_with(entry, code, v2_budget(), Cap::IoOutBounded)
}

/// [`run_v2`] with an explicit budget / initial caps.
pub fn run_v2_with(
    entry: u32,
    code: &[u8],
    budget: ResourceBudget,
    caps: Cap,
) -> Result<EnclaveResult, FaultKind> {
    let mut slot = BilIsaEnclaveSlot::new();
    match bil_blast(&mut slot, BilPath::V2, code, entry, budget, caps) {
        Ok(result) => Ok(result),
        Err(BilBlastError::Load(BilLoadError::Init(kind))) => Err(kind),
        // A fresh slot cannot be busy; run/dispose only fail on id mismatch.
        Err(other) => unreachable!("fresh BilIsaEnclaveSlot blast failed: {other:?}"),
    }
}

/// [`run_v2_with`] under `tariff_id = 2` ([`BilTariff::XlPulse`]): XL pulse tariff + int8 tile v2.
/// Ratify the result with `digest::bilisa_ratify_tariff(.., BilTariff::XlPulse)`.
pub fn run_v2_tariff2_with(
    entry: u32,
    code: &[u8],
    budget: ResourceBudget,
    caps: Cap,
) -> Result<EnclaveResult, FaultKind> {
    let mut slot = BilIsaEnclaveSlot::new();
    match bil_blast_with_tariff(&mut slot, BilPath::V2, BilTariff::XlPulse, code, entry, budget, caps)
    {
        Ok(result) => Ok(result),
        Err(BilBlastError::Load(BilLoadError::Init(kind))) => Err(kind),
        Err(other) => unreachable!("fresh BilIsaEnclaveSlot blast failed: {other:?}"),
    }
}

#[cfg(test)]
mod tests {
    use super::super::digest::bilisa_ratify;
    use super::*;
    use crate::chamber::{ChamberDecision, ChamberReject};

    #[test]
    fn seven_workloads_ratify_pass_and_reject_cross_specs() {
        for w in V2_WORKLOADS {
            let (e, c) = (w.pass)();
            let pass = run_v2(e, &c).expect(w.job);
            assert_eq!(pass.exit, ExitReason::Halt, "{}", w.job);
            assert_eq!(pass.out, w.pass_out, "{}", w.job);
            assert_eq!(pass.caps_at_exit, Cap::Compute, "{}", w.job);
            assert!(matches!(
                bilisa_ratify(&pass, &w.spec_pass()),
                ChamberDecision::Ratified { .. }
            ));

            let (e, c2) = (w.fail)();
            assert_eq!(c.len(), c2.len(), "{} twin length", w.job);
            // Fail twin differs from pass only inside the sealed data block.
            assert_eq!(c[..DATA as usize], c2[..DATA as usize], "{} code", w.job);
            assert_ne!(c, c2, "{}", w.job);
            let fail = run_v2(e, &c2).expect(w.job);
            assert_eq!(fail.exit, ExitReason::Halt, "{}", w.job);
            assert_eq!(fail.out, w.fail_out, "{}", w.job);
            assert_eq!(
                bilisa_ratify(&fail, &w.spec_pass()),
                ChamberDecision::Reject {
                    reason: ChamberReject::OutPredicateFailed
                },
                "{} fail twin vs pass spec",
                w.job
            );
            assert!(matches!(
                bilisa_ratify(&fail, &w.spec_fail()),
                ChamberDecision::Ratified { .. }
            ));
            assert_ne!(pass.code_digest, fail.code_digest);
        }
    }

    #[test]
    fn registry_names_match_softisa_twins() {
        let names: Vec<&str> = V2_WORKLOADS.iter().map(|w| w.name).collect();
        assert_eq!(names, ["policy", "rev4", "rot4", "sum4", "cmp4", "lenN", "pack2"]);
        for w in V2_WORKLOADS {
            assert_eq!(w.job.strip_prefix("bilisa2_"), Some(w.name));
            assert!(v2_workload(w.job).is_some());
        }
        assert!(v2_workload("bilisa_addi42").is_none());
    }

    #[test]
    fn asm_branch_and_jal_offsets_roundtrip() {
        let mut a = Asm::new();
        let (back, fwd) = (a.label(), a.label());
        a.bind(back);
        a.addi(1, 1, 1);
        a.bne(1, 0, fwd); // +8 (skip the backward jump)
        a.j(back); // -8
        a.bind(fwd);
        a.ebreak();
        let code = a.finish();
        let w = |i: usize| u32::from_le_bytes(code[i * 4..i * 4 + 4].try_into().unwrap());
        // bne x1,x0,+8 ; jal x0,-8
        assert_eq!(w(1), 0x0000_9463);
        assert_eq!(w(2), 0xff9f_f06f);
    }
}
