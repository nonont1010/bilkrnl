//! **DRAFT / UNSEALED** lockstep corpus for the C `bilisa64/draft` body
//! (`softcpu/qemu/bil_bilisa64.c`). Sibling of `test_bilisa_c_fixtures.rs` (sealed `bilisa/2`).
//!
//! The Rust draft oracle (`BilVm64`) is the source of truth. This test builds every case the C
//! body must reproduce (named RV64IM + custom-3 edge programs, the 14 sealed `bilisa/2` chamber
//! workloads run on RV64, and a deterministic random RV64IM + custom-3 corpus), runs
//! them on `BilVm64`, and checks the committed files under `tests/bilisa64/fixtures/` are exactly
//! what that run generates — so `make -C softcpu/qemu test-bilisa64` feeds C the same bytes the
//! oracle ran. There are NO sealed goldens here; draft digests may change without notice.
//!
//! `BILISA_BLESS=1 cargo test -p bilkrnl-tests --test test_bilisa64_c_fixtures` rewrites them.

use std::env;
use std::fmt::Write as _;
use std::fs;
use std::path::PathBuf;

use bilkrnl_core::bilisa::bilisa64::{
    bilisa64_artifact_digest, fixture_rv64_smoke, state_digest64, BilVm64,
};
use bilkrnl_core::bilisa::digest::exit_fault_code;
use bilkrnl_core::bilisa::workloads;
use bilkrnl_core::budget::ResourceBudget;
use bilkrnl_core::cap::Cap;
use bilkrnl_core::digest::hex32;
use bilkrnl_core::isa::{ExitReason, FaultKind};

struct Case {
    name: String,
    code: Vec<u8>,
    caps: Cap,
    budget: ResourceBudget,
}

fn dir() -> PathBuf {
    PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"))
        .join("bilisa64")
        .join("fixtures")
}

fn bless() -> bool {
    env::var("BILISA_BLESS").is_ok()
}

fn words(w: &[u32]) -> Vec<u8> {
    w.iter().flat_map(|x| x.to_le_bytes()).collect()
}

fn hex(b: &[u8]) -> String {
    let mut s = String::with_capacity(b.len() * 2);
    for x in b {
        write!(s, "{x:02x}").unwrap();
    }
    s
}

/// One line of fields shared by manifest and corpus:
/// `caps max_cycles pages exit_tag fault_code cycles mem_hw caps_exit artifact_digest state_digest`.
/// Every case uses `max_out_bytes = 8` (the C harness hard-codes it).
fn result_fields(c: &Case) -> (String, u8, u16, usize) {
    assert_eq!(c.budget.max_out_bytes, 8, "{}: C harness assumes max_out_bytes = 8", c.name);
    let mut vm = BilVm64::new(&c.code, 0, c.budget, c.caps).expect("BilVm64::new");
    let r = vm.run();
    let tag = match r.exit {
        ExitReason::Halt => 0u8,
        ExitReason::BudgetExceeded => 1,
        ExitReason::Fault(_) => 2,
    };
    let fault = exit_fault_code(r.exit);
    let line = format!(
        "{} {} {} {} {} {} {} {} {} {}",
        c.caps.as_u8(),
        c.budget.max_cycles,
        c.budget.max_mem_pages,
        tag,
        fault,
        r.cycles,
        r.mem_high_water,
        r.caps_at_exit.as_u8(),
        hex32(&bilisa64_artifact_digest(&r)).as_str(),
        hex32(&state_digest64(&vm)).as_str(),
    );
    (line, tag, fault, r.out.len())
}

// --- encoders --------------------------------------------------------------------------

fn enc_i(op: u32, f3: u32, rd: u32, rs1: u32, imm: i32) -> u32 {
    ((imm as u32 & 0xfff) << 20) | (rs1 << 15) | (f3 << 12) | (rd << 7) | op
}
fn enc_r(op: u32, f7: u32, f3: u32, rd: u32, rs1: u32, rs2: u32) -> u32 {
    (f7 << 25) | (rs2 << 20) | (rs1 << 15) | (f3 << 12) | (rd << 7) | op
}
fn enc_s(f3: u32, rs1: u32, rs2: u32, imm: i32) -> u32 {
    let i = imm as u32 & 0xfff;
    ((i >> 5) << 25) | (rs2 << 20) | (rs1 << 15) | (f3 << 12) | ((i & 0x1f) << 7) | 0x23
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
        | 0x63
}
fn enc_j(rd: u32, off: i32) -> u32 {
    let i = off as u32;
    (((i >> 20) & 1) << 31)
        | (((i >> 1) & 0x3ff) << 21)
        | (((i >> 11) & 1) << 20)
        | (((i >> 12) & 0xff) << 12)
        | (rd << 7)
        | 0x6f
}
const EBREAK: u32 = 0x0010_0073;
const SPIN: u32 = 0x0000_006f;
/// A sealed `bilisa/2` chamber workload constructor: `(entry, image)`.
type ChamberFixture = fn() -> (u32, Vec<u8>);

// custom-3 Crucible control (same encodings as bilisa/2 §7.1)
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
    enc_i(0x13, 0, rd, rs1, imm)
}
fn slli(rd: u32, rs1: u32, sh: u32) -> u32 {
    enc_i(0x13, 1, rd, rs1, sh as i32)
}
fn lui(rd: u32, imm20: u32) -> u32 {
    (imm20 << 12) | (rd << 7) | 0x37
}

fn case(name: &str, caps: Cap, budget: ResourceBudget, w: &[u32]) -> Case {
    Case {
        name: name.into(),
        code: words(w),
        caps,
        budget,
    }
}

// --- RV64A / RV64C encoders (spec field layouts; independent of BilVm64::expand_c) --------

fn amo(f5: u32, aqrl: u32, f3: u32, rd: u32, rs1: u32, rs2: u32) -> u32 {
    (f5 << 27) | (aqrl << 25) | (rs2 << 20) | (rs1 << 15) | (f3 << 12) | (rd << 7) | 0x2f
}
const LR: u32 = 0x02;
const SC: u32 = 0x03;

/// A program of 32-bit words (`W`) and 16-bit RV64C parcels (`H`), little-endian, unpadded.
#[derive(Clone, Copy)]
enum I {
    W(u32),
    H(u16),
}
fn mix(items: &[I]) -> Vec<u8> {
    let mut b = Vec::new();
    for i in items {
        match *i {
            I::W(w) => b.extend_from_slice(&w.to_le_bytes()),
            I::H(h) => b.extend_from_slice(&h.to_le_bytes()),
        }
    }
    b
}
fn case_mix(name: &str, budget: ResourceBudget, items: &[I]) -> Case {
    Case { name: name.into(), code: mix(items), caps: Cap::Compute, budget }
}
fn bf(v: u32, hi: u32, lo: u32, at: u32) -> u16 {
    (((v >> lo) & ((1 << (hi - lo + 1)) - 1)) << at) as u16
}
/// CI format: funct3 | imm[5] | rd | imm[4:0] | op
fn c_ci(f3: u16, rd: u32, imm: i32, op: u16) -> u16 {
    (f3 << 13) | bf(imm as u32, 5, 5, 12) | ((rd as u16) << 7) | bf(imm as u32, 4, 0, 2) | op
}
fn c_addi(rd: u32, imm: i32) -> u16 { c_ci(0, rd, imm, 1) }
fn c_addiw(rd: u32, imm: i32) -> u16 { c_ci(1, rd, imm, 1) }
fn c_li(rd: u32, imm: i32) -> u16 { c_ci(2, rd, imm, 1) }
fn c_lui(rd: u32, imm6: i32) -> u16 { c_ci(3, rd, imm6, 1) }
fn c_slli(rd: u32, sh: u32) -> u16 { c_ci(0, rd, sh as i32, 2) }
fn c_addi16sp(imm: i32) -> u16 {
    let u = imm as u32;
    (3 << 13) | bf(u, 9, 9, 12) | (2 << 7) | bf(u, 4, 4, 6) | bf(u, 6, 6, 5) | bf(u, 8, 7, 3)
        | bf(u, 5, 5, 2) | 1
}
fn c_addi4spn(rdp: u32, u: u32) -> u16 {
    bf(u, 5, 4, 11) | bf(u, 9, 6, 7) | bf(u, 2, 2, 6) | bf(u, 3, 3, 5) | (((rdp - 8) as u16) << 2)
}
/// C.LW/C.SW (`f3` 2/6, word offset) and C.LD/C.SD (`f3` 3/7, doubleword offset).
fn c_mem(f3: u16, r: u32, base: u32, u: u32) -> u16 {
    let lo = if f3 & 1 == 0 { bf(u, 2, 2, 6) | bf(u, 6, 6, 5) } else { bf(u, 7, 6, 5) };
    (f3 << 13) | bf(u, 5, 3, 10) | (((base - 8) as u16) << 7) | lo | (((r - 8) as u16) << 2)
}
fn c_lwsp(rd: u32, u: u32) -> u16 { (2 << 13) | bf(u, 5, 5, 12) | ((rd as u16) << 7) | bf(u, 4, 2, 4) | bf(u, 7, 6, 2) | 2 }
fn c_ldsp(rd: u32, u: u32) -> u16 { (3 << 13) | bf(u, 5, 5, 12) | ((rd as u16) << 7) | bf(u, 4, 3, 5) | bf(u, 8, 6, 2) | 2 }
fn c_swsp(rs2: u32, u: u32) -> u16 { (6 << 13) | bf(u, 5, 2, 9) | bf(u, 7, 6, 7) | ((rs2 as u16) << 2) | 2 }
fn c_sdsp(rs2: u32, u: u32) -> u16 { (7 << 13) | bf(u, 5, 3, 10) | bf(u, 8, 6, 7) | ((rs2 as u16) << 2) | 2 }
fn c_cr(b12: u16, rd: u32, rs2: u32) -> u16 { (4 << 13) | (b12 << 12) | ((rd as u16) << 7) | ((rs2 as u16) << 2) | 2 }
fn c_mv(rd: u32, rs2: u32) -> u16 { c_cr(0, rd, rs2) }
fn c_add(rd: u32, rs2: u32) -> u16 { c_cr(1, rd, rs2) }
fn c_jr(rs1: u32) -> u16 { c_cr(0, rs1, 0) }
fn c_jalr(rs1: u32) -> u16 { c_cr(1, rs1, 0) }
const C_EBREAK: u16 = 0x9002;
/// C.SRLI (0) / C.SRAI (1) / C.ANDI (2) on rd' (`imm` = shamt or 6-bit signed).
fn c_cb_alu(f2: u16, rdp: u32, imm: i32) -> u16 {
    (4 << 13) | bf(imm as u32, 5, 5, 12) | (f2 << 10) | (((rdp - 8) as u16) << 7) | bf(imm as u32, 4, 0, 2) | 1
}
/// C.SUB XOR OR AND (w = 0, k = 0..3) and C.SUBW ADDW (w = 1, k = 0..1).
fn c_ca(w: u16, k: u16, rdp: u32, rs2p: u32) -> u16 {
    (4 << 13) | (w << 12) | (3 << 10) | (((rdp - 8) as u16) << 7) | (k << 5) | (((rs2p - 8) as u16) << 2) | 1
}
fn c_j(off: i32) -> u16 {
    let u = off as u32;
    (5 << 13) | bf(u, 11, 11, 12) | bf(u, 4, 4, 11) | bf(u, 9, 8, 9) | bf(u, 10, 10, 8) | bf(u, 6, 6, 7)
        | bf(u, 7, 7, 6) | bf(u, 3, 1, 3) | bf(u, 5, 5, 2) | 1
}
/// C.BEQZ (`ne` = 0) / C.BNEZ (`ne` = 1).
fn c_bz(ne: u16, rs1p: u32, off: i32) -> u16 {
    let u = off as u32;
    ((6 + ne) << 13) | bf(u, 8, 8, 12) | bf(u, 4, 3, 10) | (((rs1p - 8) as u16) << 7) | bf(u, 7, 6, 5)
        | bf(u, 2, 1, 3) | bf(u, 5, 5, 2) | 1
}

fn b1() -> ResourceBudget {
    ResourceBudget::new(64, 8, 1)
}

fn named_cases() -> Vec<Case> {
    let c = Cap::Compute;
    let mut v = vec![Case {
        name: "d64_smoke".into(),
        code: fixture_rv64_smoke().1,
        caps: c,
        budget: b1(),
    }];
    // x5 = 0x8000_0000_0000_0000 via addi/slli; sra/srl by 63, sltu/slt on the sign bit.
    v.push(case(
        "d64_signbit",
        c,
        b1(),
        &[
            addi(5, 0, 1),
            slli(5, 5, 63),
            enc_i(0x13, 5, 6, 5, 63),                     // srli x6,x5,63 -> 1
            enc_i(0x13, 5, 7, 5, 63 | 0x400),             // srai x7,x5,63 -> -1
            enc_r(0x33, 0, 2, 8, 5, 0),                   // slt x8,x5,x0 -> 1
            enc_r(0x33, 0, 3, 9, 0, 5),                   // sltu x9,x0,x5 -> 1
            enc_r(0x33, 0x20, 5, 10, 5, 6),               // sra x10,x5,x6 (sh 1)
            enc_r(0x33, 0, 5, 11, 5, 6),                  // srl x11,x5,x6
            EBREAK,
        ],
    ));
    // W ops: sign extension of 32-bit results, shift amount masked to 5 bits.
    v.push(case(
        "d64_wops",
        c,
        b1(),
        &[
            lui(5, 0x7ffff),
            addi(5, 5, 0x7ff),                            // x5 = 0x7fff_f7ff
            addi(6, 0, 0x7ff),
            enc_r(0x3b, 0, 0, 7, 5, 6),                   // addw
            enc_r(0x3b, 0x20, 0, 8, 6, 5),                // subw
            enc_i(0x1b, 1, 9, 5, 1),                      // slliw x9,x5,1
            enc_i(0x1b, 5, 10, 9, 4),                     // srliw
            enc_i(0x1b, 5, 11, 9, 4 | 0x400),             // sraiw
            addi(12, 0, 33),
            enc_r(0x3b, 0, 1, 13, 5, 12),                 // sllw by (33&31)=1
            enc_r(0x3b, 0x20, 5, 14, 9, 12),              // sraw
            enc_i(0x1b, 0, 15, 5, -1),                    // addiw
            EBREAK,
        ],
    ));
    // Loads/stores of every width + sign rules; SD/LD, LWU, LW.
    v.push(case(
        "d64_ldst",
        c,
        b1(),
        &[
            addi(1, 0, 0x100),
            addi(5, 0, -2),                               // x5 = 0xffff..fe
            enc_s(3, 1, 5, 0),                            // sd
            enc_i(0x03, 0, 6, 1, 0),                      // lb
            enc_i(0x03, 4, 7, 1, 0),                      // lbu
            enc_i(0x03, 1, 8, 1, 0),                      // lh
            enc_i(0x03, 5, 9, 1, 0),                      // lhu
            enc_i(0x03, 2, 10, 1, 0),                     // lw
            enc_i(0x03, 6, 11, 1, 0),                     // lwu
            enc_i(0x03, 3, 12, 1, 0),                     // ld
            enc_s(0, 1, 5, 9),                            // sb at +9
            enc_s(1, 1, 5, 10),                           // sh at +10
            enc_s(2, 1, 5, 12),                           // sw at +12
            EBREAK,
        ],
    ));
    // auipc / lui sign extension / jal / jalr link + low bit clear.
    v.push(case(
        "d64_jumps",
        c,
        b1(),
        &[
            lui(5, 0x80000),                              // x5 = 0xffff_ffff_8000_0000
            0x0000_0017 | (6 << 7) | (1 << 12),           // auipc x6,1
            enc_j(7, 8),                                  // jal x7,+8
            addi(8, 0, 99),                               // skipped
            addi(9, 0, 0x1d),                             // x9 = 0x1d (odd target)
            enc_i(0x67, 0, 10, 9, 0),                     // jalr x10,0(x9) -> pc 0x1c (ebreak)
            addi(11, 0, 1),                               // skipped by jalr
            EBREAK,
        ],
    ));
    // Branches: signed vs unsigned on the sign bit.
    v.push(case(
        "d64_branches",
        c,
        b1(),
        &[
            addi(5, 0, -1),
            addi(6, 0, 1),
            enc_b(4, 5, 6, 8),                            // blt x5,x6 taken
            addi(7, 0, 77),                               // skipped
            enc_b(6, 5, 6, 8),                            // bltu x5,x6 not taken
            addi(8, 0, 5),                                // executes
            enc_b(7, 5, 6, 8),                            // bgeu taken
            addi(9, 0, 77),                               // skipped
            EBREAK,
        ],
    ));
    // Illegal / fault shapes.
    v.push(case("d64_ecall", c, b1(), &[addi(1, 0, 7), 0x0000_0073]));
    v.push(case("d64_custom0", c, b1(), &[0x0000_000b, EBREAK]));
    v.push(case("d64_custom1", c, b1(), &[0x0000_002b, EBREAK]));
    v.push(case("d64_custom2", c, b1(), &[0x0000_005b, EBREAK]));
    v.push(case("d64_custom3", c, b1(), &[0x0000_007b, EBREAK]));
    // RV64M (draft: live, flat tariff). x5 = -1, x6 = 1<<63 (MIN), x7 = 7, x8 = -7, x9 = 0.
    let m_pre = [
        addi(5, 0, -1),
        addi(6, 0, 1),
        slli(6, 6, 63),
        addi(7, 0, 7),
        addi(8, 0, -7),
        lui(10, 0x12345),
        addi(10, 10, 0x678),
        slli(10, 10, 20),
        addi(10, 10, -0x123), // x10: genuinely 64-bit, odd
    ];
    let m = |ops: &[u32]| -> Vec<u32> {
        let mut w = m_pre.to_vec();
        w.extend_from_slice(ops);
        w.push(EBREAK);
        w
    };
    v.push(case(
        "d64_m_mul",
        c,
        b1(),
        &m(&[
            enc_r(0x33, 1, 0, 11, 10, 10), // mul
            enc_r(0x33, 1, 1, 12, 6, 6),   // mulh MIN*MIN
            enc_r(0x33, 1, 1, 13, 10, 5),  // mulh x10*-1
            enc_r(0x33, 1, 2, 14, 5, 5),   // mulhsu -1 * (2^64-1)
            enc_r(0x33, 1, 2, 15, 10, 6),  // mulhsu
            enc_r(0x33, 1, 3, 16, 5, 5),   // mulhu
            enc_r(0x33, 1, 3, 17, 10, 10), // mulhu
            enc_r(0x33, 1, 0, 0, 5, 5),    // mul to x0 discarded
        ]),
    ));
    v.push(case(
        "d64_m_div",
        c,
        b1(),
        &m(&[
            enc_r(0x33, 1, 4, 11, 8, 7),   // div -7/7
            enc_r(0x33, 1, 4, 12, 7, 9),   // div /0 => -1
            enc_r(0x33, 1, 4, 13, 6, 5),   // div MIN/-1 => MIN
            enc_r(0x33, 1, 5, 14, 5, 7),   // divu
            enc_r(0x33, 1, 5, 15, 7, 9),   // divu /0
            enc_r(0x33, 1, 6, 16, 8, 10),  // rem -7 % big
            enc_r(0x33, 1, 6, 17, 10, 8),  // rem big % -7
            enc_r(0x33, 1, 6, 18, 6, 5),   // rem MIN % -1 => 0
            enc_r(0x33, 1, 6, 19, 8, 9),   // rem /0 => dividend
            enc_r(0x33, 1, 7, 20, 10, 7),  // remu
            enc_r(0x33, 1, 7, 21, 5, 9),   // remu /0
        ]),
    ));
    v.push(case(
        "d64_m_w",
        c,
        b1(),
        &m(&[
            enc_r(0x3b, 1, 0, 11, 10, 10), // mulw (sext of low32 product)
            enc_r(0x3b, 1, 0, 12, 6, 5),   // mulw low32(MIN)=0
            enc_r(0x3b, 1, 4, 13, 10, 8),  // divw
            enc_r(0x3b, 1, 4, 14, 7, 6),   // divw /0 (low32(MIN) = 0)
            enc_r(0x3b, 1, 5, 15, 5, 7),   // divuw 0xffffffff/7
            enc_r(0x3b, 1, 6, 16, 10, 8),  // remw
            enc_r(0x3b, 1, 7, 17, 5, 9),   // remuw /0 => sext(0xffffffff)
            enc_r(0x3b, 1, 7, 18, 10, 7),  // remuw
        ]),
    ));
    v.push(case(
        "d64_m_w_overflow",
        c,
        b1(),
        &[
            lui(5, 0x80000), // x5 = sext(0x8000_0000) = 0xffff_ffff_8000_0000
            addi(6, 0, -1),
            enc_r(0x3b, 1, 4, 7, 5, 6), // divw MIN32/-1 => sext(MIN32)
            enc_r(0x3b, 1, 6, 8, 5, 6), // remw MIN32 % -1 => 0
            EBREAK,
        ],
    ));
    // OP-32 funct7=1 funct3=1/2/3 has no RV64M meaning (no MULHW*): IllegalInsn.
    v.push(case("d64_m_mulhw_illegal", c, b1(), &[enc_r(0x3b, 1, 1, 1, 0, 0), EBREAK]));
    v.push(case("d64_m_op32_f3_3_illegal", c, b1(), &[enc_r(0x3b, 1, 3, 1, 0, 0), EBREAK]));
    v.push(case("d64_slli_bit25_w", c, b1(), &[enc_i(0x1b, 1, 1, 0, 32), EBREAK]));
    v.push(case("d64_fence_i", c, b1(), &[0x0000_100f, EBREAK]));
    v.push(case("d64_fence_tso_ok", c, b1(), &[0x0330_000f, EBREAK]));
    v.push(case("d64_fence_pause", c, b1(), &[0x0100_000f, EBREAK]));
    v.push(case("d64_csr", c, b1(), &[0x3000_2073, EBREAK]));
    v.push(case("d64_missing_cap", Cap::None, b1(), &[addi(1, 0, 1), EBREAK]));
    v.push(case("d64_budget", c, ResourceBudget::new(16, 8, 1), &[SPIN]));
    // IALIGN = 16: a jump to pc 2 is legal; the parcel there (upper half of the JALR) is 0x0000.
    v.push(case("d64_jalr_halfword_target", c, b1(), &[addi(1, 0, 2), enc_i(0x67, 0, 0, 1, 0), EBREAK]));
    ac_named_cases(&mut v);
    v.push(case("d64_pc_oob", c, b1(), &[addi(1, 0, 0x7ff), slli(1, 1, 9), enc_i(0x67, 0, 0, 1, 0)]));
    v.push(case("d64_ld_oob", c, b1(), &[addi(1, 0, -1), enc_i(0x03, 3, 2, 1, 0)]));
    v.push(case(
        "d64_ld_hi_addr",
        c,
        b1(),
        &[addi(1, 0, 1), slli(1, 1, 32), enc_i(0x03, 3, 2, 1, 0)],
    ));
    v.push(case(
        "d64_sd_straddle",
        c,
        b1(),
        &[lui(1, 1), addi(1, 1, -4), enc_s(3, 1, 0, 0), EBREAK],
    ));
    v.push(case(
        "d64_sd_page2_ok",
        c,
        ResourceBudget::new(64, 8, 2),
        &[lui(1, 1), addi(1, 1, -4), addi(2, 0, 5), enc_s(3, 1, 2, 0), enc_i(0x03, 3, 3, 1, 0), EBREAK],
    ));

    // --- custom-3 Crucible control on RV64 (DRAFT widening of bilisa/2 §7.1) ---
    let io = Cap::IoOutBounded;
    // out takes the low 8 bits of a 64-bit register; weaken to Compute before EBREAK.
    v.push(case(
        "d64_c3_out_low8",
        io,
        b1(),
        &[addi(5, 0, 1), slli(5, 5, 40), addi(5, 5, 0x4f), c3_out(5), addi(6, 0, 0x4b), c3_out(6), c3_weaken(1), EBREAK],
    ));
    // sd a 64-bit value, out_buf all 8 bytes of it.
    v.push(case(
        "d64_c3_out_buf_sd",
        io,
        b1(),
        &[
            lui(5, 0x41424),
            addi(5, 5, 0x344),
            slli(5, 5, 32),
            addi(5, 5, 0x7ff),
            addi(1, 0, 0x100),
            enc_s(3, 1, 5, 0),
            addi(2, 0, 8),
            c3_out_buf(1, 2),
            c3_weaken(1),
            EBREAK,
        ],
    ));
    v.push(case("d64_c3_out_overflow", io, b1(), &[addi(1, 0, 0x100), addi(2, 0, 9), c3_out_buf(1, 2), EBREAK]));
    v.push(case(
        "d64_c3_out_nine_singles",
        io,
        b1(),
        &[c3_out(0), c3_out(0), c3_out(0), c3_out(0), c3_out(0), c3_out(0), c3_out(0), c3_out(0), c3_out(0), EBREAK],
    ));
    // 64-bit-only operand shapes.
    v.push(case(
        "d64_c3_out_buf_len_2p32",
        io,
        b1(),
        &[addi(1, 0, 0x100), addi(2, 0, 1), slli(2, 2, 32), c3_out_buf(1, 2), EBREAK],
    ));
    v.push(case(
        "d64_c3_out_buf_len_neg",
        io,
        b1(),
        &[addi(1, 0, 0x100), addi(2, 0, -1), c3_out_buf(1, 2), EBREAK],
    ));
    v.push(case(
        "d64_c3_out_buf_ptr_hi",
        io,
        b1(),
        &[addi(1, 0, 1), slli(1, 1, 32), addi(1, 1, 0x100), addi(2, 0, 1), c3_out_buf(1, 2), EBREAK],
    ));
    v.push(case("d64_c3_out_buf_len0_wild", io, b1(), &[addi(1, 0, -1), c3_out_buf(1, 0), c3_weaken(1), EBREAK]));
    v.push(case("d64_c3_overflow_beats_oob", io, b1(), &[addi(1, 0, -1), addi(2, 0, 9), c3_out_buf(1, 2), EBREAK]));
    v.push(case("d64_c3_out_buf_oob", io, b1(), &[lui(1, 1), addi(1, 1, -2), addi(2, 0, 4), c3_out_buf(1, 2), EBREAK]));
    // Capability gate and ratchet.
    v.push(case("d64_c3_out_missing_cap", c, b1(), &[c3_out(0), EBREAK]));
    v.push(case("d64_c3_out_buf_missing_cap", c, b1(), &[c3_out_buf(0, 0), EBREAK]));
    v.push(case("d64_c3_weaken_strengthen", c, b1(), &[c3_weaken(2), EBREAK]));
    v.push(case("d64_c3_weaken_bad_cap", io, b1(), &[c3_weaken(3), EBREAK]));
    v.push(case("d64_c3_weaken_none_next", c, b1(), &[c3_weaken(0), addi(1, 0, 1), EBREAK]));
    v.push(case("d64_c3_weaken_same", io, b1(), &[c3_weaken(2), c3_out(0), c3_weaken(1), EBREAK]));
    // Strict decode => IllegalInsn(word).
    v.push(case("d64_c3_rd_nonzero", io, b1(), &[c3_out(5) | (1 << 7), EBREAK]));
    v.push(case("d64_c3_f3_nonzero", io, b1(), &[c3_out(5) | (1 << 12), EBREAK]));
    v.push(case("d64_c3_out_rs2", io, b1(), &[c3_out(5) | (3 << 20), EBREAK]));
    v.push(case("d64_c3_weaken_rs1", io, b1(), &[c3_weaken(1) | (5 << 15), EBREAK]));
    v.push(case("d64_c3_funct7_4", io, b1(), &[(4 << 25) | 0x7b, EBREAK]));

    // --- the 14 sealed bilisa/2 chamber workloads (RV32 images) run on the RV64 draft ---
    let jobs: [(&str, ChamberFixture); 14] = [
        ("policy_pass", workloads::fixture_policy_pass),
        ("policy_fail", workloads::fixture_policy_fail),
        ("rev4_pass", workloads::fixture_rev4_pass),
        ("rev4_fail", workloads::fixture_rev4_fail),
        ("rot4_pass", workloads::fixture_rot4_pass),
        ("rot4_fail", workloads::fixture_rot4_fail),
        ("sum4_pass", workloads::fixture_sum4_pass),
        ("sum4_fail", workloads::fixture_sum4_fail),
        ("cmp4_pass", workloads::fixture_cmp4_pass),
        ("cmp4_fail", workloads::fixture_cmp4_fail),
        ("lenn_pass", workloads::fixture_lenn_pass),
        ("lenn_fail", workloads::fixture_lenn_fail),
        ("pack2_pass", workloads::fixture_pack2_pass),
        ("pack2_fail", workloads::fixture_pack2_fail),
    ];
    for (name, f) in jobs {
        let (entry, code) = f();
        assert_eq!(entry, 0, "{name}: C harness starts at entry 0");
        v.push(Case {
            name: format!("d64_chamber_{name}"),
            code,
            caps: io,
            budget: workloads::v2_budget(),
        });
    }
    v
}

/// RV64A and RV64C named edges. Arena: 1 page; data at 0x100.., x1 = 0x100 unless noted.
fn ac_named_cases(v: &mut Vec<Case>) {
    use I::{H, W};
    let c = Cap::Compute;
    let ld = |rd, rs1, off| enc_i(0x03, 3, rd, rs1, off);
    let sd = |rs1, rs2, off| enc_s(3, rs1, rs2, off);
    // value with bit 31 set in the low word, distinct high word: 0x1234_5678_8000_0005
    let big = |r: u32| [lui(r, 0x12345), addi(r, r, 0x678), slli(r, r, 32), lui(6, 0x80000), addi(6, 6, 5),
        slli(6, 6, 32), enc_i(0x13, 5, 6, 6, 32), enc_r(0x33, 0, 6, r, r, 6)];
    // LR.D / SC.D success, then a second SC fails (reservation consumed).
    v.push(case("d64_a_lr_sc", c, b1(), &[
        addi(1, 0, 0x100), addi(5, 0, -7), sd(1, 5, 0),
        amo(LR, 0, 3, 6, 1, 0), addi(7, 6, 100), amo(SC, 0, 3, 8, 1, 7),
        amo(SC, 0, 3, 9, 1, 7), ld(10, 1, 0), EBREAK,
    ]));
    // SC without LR; SC to another address than the LR (both fail, memory untouched).
    v.push(case("d64_a_sc_fail", c, b1(), &[
        addi(1, 0, 0x100), addi(2, 0, 0x108), addi(7, 0, 55),
        amo(SC, 0, 3, 5, 1, 7),
        amo(LR, 0, 3, 6, 1, 0), amo(SC, 0, 3, 8, 2, 7), amo(SC, 0, 3, 9, 1, 7),
        ld(10, 1, 0), ld(11, 2, 0), EBREAK,
    ]));
    // LR.W sign-extends; SC.W stores the low word only; aq/rl bits accepted.
    let mut w = vec![addi(1, 0, 0x100)];
    w.extend(big(5));
    w.extend([sd(1, 5, 0), amo(LR, 3, 2, 6, 1, 0), addi(7, 0, -2), amo(SC, 1, 2, 8, 1, 7), ld(9, 1, 0), EBREAK]);
    v.push(case("d64_a_lr_sc_w", c, b1(), &w));
    // Every AMO op, .W and .D: rd gets the old value, memory gets op(old, rs2).
    for (f3, sfx) in [(2u32, "w"), (3, "d")] {
        for (f5, op) in [(0x00u32, "add"), (0x01, "swap"), (0x04, "xor"), (0x0c, "and"), (0x08, "or"),
            (0x10, "min"), (0x14, "max"), (0x18, "minu"), (0x1c, "maxu")] {
            let mut w = vec![addi(1, 0, 0x100)];
            w.extend(big(5));
            w.extend([sd(1, 5, 0), addi(7, 0, -3), amo(f5, 0, f3, 8, 1, 7), ld(9, 1, 0),
                addi(7, 0, 9), amo(f5, 2, f3, 10, 1, 7), ld(11, 1, 0), EBREAK]);
            v.push(case(&format!("d64_a_amo{op}_{sfx}"), c, b1(), &w));
        }
    }
    // rd == rs2 and rd == rs1: the old value lands in rd after the address/source were read.
    v.push(case("d64_a_amo_rd_alias", c, b1(), &[
        addi(1, 0, 0x100), addi(5, 0, 40), sd(1, 5, 0), addi(7, 0, 2),
        amo(0x00, 0, 3, 7, 1, 7), amo(0x01, 0, 3, 1, 1, 7), ld(9, 0, 0x100), EBREAK,
    ]));
    // Faults: misaligned (MemOob), outside the arena (MemOob), bad encodings (IllegalInsn).
    v.push(case("d64_a_amo_misaligned", c, b1(), &[addi(1, 0, 0x104), amo(0x00, 0, 3, 5, 1, 0), EBREAK]));
    v.push(case("d64_a_lr_misaligned", c, b1(), &[addi(1, 0, 0x102), amo(LR, 0, 2, 5, 1, 0), EBREAK]));
    v.push(case("d64_a_sc_misaligned", c, b1(), &[addi(1, 0, 0x101), amo(SC, 0, 3, 5, 1, 0), EBREAK]));
    v.push(case("d64_a_amo_oob", c, b1(), &[lui(1, 1), amo(0x01, 0, 3, 5, 1, 0), EBREAK]));
    v.push(case("d64_a_lr_rs2_illegal", c, b1(), &[addi(1, 0, 0x100), amo(LR, 0, 3, 5, 1, 1), EBREAK]));
    v.push(case("d64_a_funct5_illegal", c, b1(), &[addi(1, 0, 0x100), amo(0x05, 0, 3, 5, 1, 0), EBREAK]));
    v.push(case("d64_a_funct3_illegal", c, b1(), &[addi(1, 0, 0x100), amo(0x00, 0, 4, 5, 1, 0), EBREAK]));

    // RV64C. ALU: every CI/CR/CB/CA form, incl. ADDIW/SUBW/ADDW sign extension.
    v.push(case_mix("d64_c_alu", b1(), &[
        H(c_li(8, -5)), H(c_addi(8, 31)), H(c_lui(9, -1)), H(c_addiw(9, 1)), H(c_slli(9, 33)),
        H(c_mv(10, 9)), H(c_add(10, 8)), H(c_li(11, 7)), H(c_cb_alu(0, 10, 3)), H(c_cb_alu(1, 9, 40)),
        H(c_cb_alu(2, 11, -2)), H(c_ca(0, 0, 8, 11)), H(c_ca(0, 1, 11, 10)), H(c_ca(0, 2, 12, 9)),
        H(c_ca(0, 3, 13, 10)), W(lui(14, 0x7ffff)), H(c_addiw(14, 31)), H(c_addiw(14, 31)),
        H(c_ca(1, 0, 15, 14)), H(c_ca(1, 1, 14, 14)), H(c_addi(0, 3)), H(c_slli(0, 1)), H(0x0001),
        H(C_EBREAK),
    ]));
    // Memory: ADDI4SPN / ADDI16SP and every compressed load/store.
    v.push(case_mix("d64_c_mem", b1(), &[
        W(addi(2, 0, 0x200)), H(c_addi16sp(-64)), H(c_addi4spn(8, 64)), H(c_addi4spn(9, 1020)),
        H(c_li(10, -9)), H(c_sdsp(10, 8)), H(c_swsp(10, 252)), H(c_ldsp(11, 8)), H(c_lwsp(12, 252)),
        H(c_ldsp(13, 504)), H(c_mem(7, 10, 8, 248)), H(c_mem(6, 10, 8, 124)), H(c_mem(3, 14, 8, 248)),
        H(c_mem(2, 15, 8, 124)), H(c_lui(5, 0x1f)), H(c_mem(7, 15, 8, 0)), H(C_EBREAK),
    ]));
    // Control flow: C.J / C.BEQZ / C.BNEZ both ways, C.JALR link = pc + 2, C.JR, a 32-bit insn
    // at pc % 4 == 2, and a 32-bit JAL to a halfword target.
    v.push(case_mix("d64_c_jumps", b1(), &[
        H(c_li(8, 0)), H(c_bz(0, 8, 6)), H(c_li(9, 1)), H(c_li(9, 2)), H(c_bz(1, 8, 4)), H(c_li(10, 3)),
        H(c_j(4)), H(c_li(10, 4)), W(addi(11, 0, 22)), H(c_jalr(11)), H(c_li(12, 5)), H(c_li(12, 6)),
        W(enc_j(13, 4)), H(c_li(14, 7)), H(c_li(14, 8)), W(addi(5, 0, 42)), H(c_jr(5)), H(c_li(15, 1)),
        H(C_EBREAK),
    ]));
    // Backward C.J / C.BNEZ loop.
    v.push(case_mix("d64_c_loop", ResourceBudget::new(200, 8, 1), &[
        H(c_li(8, 10)), H(c_li(9, 0)), H(c_add(9, 8)), H(c_addi(8, -1)), H(c_bz(1, 8, -4)), H(c_j(2)),
        H(C_EBREAK),
    ]));
    // Reserved / F-D parcels: IllegalInsn(parcel).
    for (name, h) in [("zero", 0x0000u16), ("addi4spn_0", 0x0004), ("fld", 0x2000), ("q0_f3_4", 0x8000),
        ("addiw_x0", 0x2001), ("addi16sp_0", 0x6101), ("lui_0", 0x6081), ("subw_rsv", 0x9c41),
        ("lwsp_x0", 0x4002), ("ldsp_x0", 0x6002), ("jr_x0", 0x8002), ("fsdsp", 0xa002)] {
        v.push(case_mix(&format!("d64_c_rsv_{name}"), b1(), &[H(c_li(8, 1)), H(h), H(C_EBREAK)]));
    }
    // A 32-bit word straddling the end of the arena (second parcel outside): PcOob at its pc.
    v.push(case_mix("d64_c_fetch_straddle", b1(), &[
        W(lui(1, 1)), W(addi(5, 0, 0x13)), W(enc_s(1, 1, 5, -2)), W(enc_i(0x67, 0, 0, 1, -2)),
    ]));
    // The last parcel of the arena is a full compressed insn (no second fetch): it executes.
    v.push(case_mix("d64_c_fetch_tail", b1(), &[
        W(lui(1, 1)), W(lui(5, 4)), W(addi(5, 5, 0x505)), W(enc_s(1, 1, 5, -2)), W(enc_i(0x67, 0, 0, 1, -2)),
    ]));
}

// --- deterministic random RV64IM corpus -------------------------------------------------

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u32 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        (self.0.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 32) as u32
    }
    fn below(&mut self, n: u32) -> u32 {
        self.next() % n
    }
    fn reg(&mut self) -> u32 {
        self.below(9)
    }
    fn simm(&mut self, bits: u32) -> i32 {
        let span = 1i32 << bits;
        self.below(span as u32) as i32 - span / 2
    }
}

fn rand_word(r: &mut Rng) -> u32 {
    let (rd, rs1, rs2) = (r.reg(), r.reg(), r.reg());
    match r.below(100) {
        0..=14 => enc_i(0x13, [0, 2, 3, 4, 6, 7][r.below(6) as usize], rd, rs1, r.simm(8)),
        15..=22 => {
            // 6-bit shift-immediate, occasionally with a bad top field
            let f3 = if r.below(2) == 0 { 1 } else { 5 };
            let top = [0x000, 0x400, 0x400, 0x200, 0x020, 0x800][r.below(6) as usize];
            enc_i(0x13, f3, rd, rs1, top | r.below(64) as i32)
        }
        23..=28 => {
            // OP-IMM-32: addiw / shifts (shamt bit 5 set is illegal)
            let f3 = [0, 1, 5, 5][r.below(4) as usize];
            let top = [0x000, 0x400][r.below(2) as usize];
            enc_i(0x1b, f3, rd, rs1, top | r.below(64) as i32)
        }
        29..=40 => enc_r(
            0x33,
            [0x00, 0x00, 0x00, 0x20, 0x01, 0x40][r.below(6) as usize],
            r.below(8),
            rd,
            rs1,
            rs2,
        ),
        41..=48 => enc_r(
            0x3b,
            [0x00, 0x00, 0x20, 0x20, 0x01][r.below(5) as usize],
            r.below(8),
            rd,
            rs1,
            rs2,
        ),
        49..=53 => (r.below(0x100000) << 12) | (rd << 7) | if r.below(2) == 0 { 0x37 } else { 0x17 },
        54..=62 => enc_i(0x03, r.below(8), rd, rs1, r.simm(9)),
        63..=69 => enc_s(r.below(5), rs1, rs2, r.simm(9)),
        70..=75 => enc_b(r.below(8), rs1, rs2, r.simm(5) & !1),
        76..=78 => enc_j(rd, r.simm(5) & !1),
        79..=80 => enc_i(0x67, r.below(2), rd, rs1, r.simm(5)),
        81..=84 => [0x0000_0073, 0x0010_0073, 0x0020_0073, 0x0000_00f3, 0x0000_8073]
            [r.below(5) as usize],
        85..=87 => [0x0ff0_000f, 0x0000_100f, 0x0100_000f, 0x8330_000f][r.below(4) as usize],
        // custom-0/1/2/3 (always IllegalInsn on the draft)
        88..=91 => (r.below(1 << 7) << 25) | [0x0b, 0x2b, 0x5b, 0x7b][r.below(4) as usize],
        _ => r.next(),
    }
}

/// Valid encodings writing only x5..x8; x1..x4 stay in-arena base addresses so most programs run
/// to EBREAK / budget instead of faulting on the first access.
fn tame_word(r: &mut Rng) -> u32 {
    let rd = 5 + r.below(4);
    let (rs1, rs2) = (r.below(9), r.below(9));
    let base = 1 + r.below(4);
    match r.below(16) {
        0..=1 => enc_i(0x13, [0, 4, 6, 7, 2, 3][r.below(6) as usize], rd, rs1, r.simm(8)),
        2..=4 => {
            // RV64I OP plus the eight RV64M ops (funct7 = 1).
            const OPS: [(u32, u32); 18] = [
                (0x00, 0), (0x20, 0), (0x00, 1), (0x00, 2), (0x00, 3),
                (0x00, 4), (0x00, 5), (0x20, 5), (0x00, 6), (0x00, 7),
                (0x01, 0), (0x01, 1), (0x01, 2), (0x01, 3),
                (0x01, 4), (0x01, 5), (0x01, 6), (0x01, 7),
            ];
            let (f7, f3) = OPS[r.below(18) as usize];
            enc_r(0x33, f7, f3, rd, rs1, rs2)
        }
        5..=6 => {
            const OPS: [(u32, u32); 10] = [
                (0x00, 0), (0x20, 0), (0x00, 1), (0x00, 5), (0x20, 5),
                (0x01, 0), (0x01, 4), (0x01, 5), (0x01, 6), (0x01, 7),
            ];
            let (f7, f3) = OPS[r.below(10) as usize];
            enc_r(0x3b, f7, f3, rd, rs1, rs2)
        }
        7 => (r.below(0x100000) << 12) | (rd << 7) | 0x37,
        8 => enc_i(0x03, r.below(7), rd, base, r.simm(5)),
        9 => enc_s(r.below(4), base, rs2, r.simm(5)),
        10 => {
            let (f3, top) = [(1, 0x000), (5, 0x000), (5, 0x400)][r.below(3) as usize];
            enc_i(0x13, f3, rd, rs1, top | r.below(64) as i32)
        }
        11 => {
            let (f3, top) = [(1, 0x000), (5, 0x000), (5, 0x400)][r.below(3) as usize];
            enc_i(0x1b, f3, rd, rs1, top | r.below(32) as i32)
        }
        12 => enc_i(0x1b, 0, rd, rs1, r.simm(8)),
        13 => enc_b([0, 1, 4, 5, 6, 7][r.below(6) as usize], rs1, rs2, 8),
        14 if r.below(4) == 0 => enc_i(0x67, 0, 0, 0, (4 * r.below(24)) as i32 + r.below(2) as i32),
        // custom-3: out of a 64-bit reg, out_buf from an in-arena base with a small (x3) or
        // arbitrary length, weaken to IoOutBounded/Compute (rarely None).
        15 => match r.below(5) {
            0 | 1 => c3_out(rs1),
            2 => c3_out_buf(base, 3),
            3 => c3_out_buf(base, rs2),
            _ => c3_weaken([2, 1, 1, 0][r.below(4) as usize]),
        },
        _ => enc_i(0x13, 0, rd, rs1, r.simm(8)),
    }
}

const CORPUS_N: u32 = 320;

fn corpus_cases() -> Vec<Case> {
    let mut r = Rng(0x6a09_e667_f3bc_c908);
    let mut v = Vec::new();
    for i in 0..CORPUS_N {
        let tame = r.below(10) < 7;
        let mut p: Vec<u32> = Vec::new();
        // Prelude: in-arena base addresses in x1..x4.
        p.push(addi(1, 0, 0x80 + (r.below(8) * 8) as i32));
        p.push(addi(2, 0, 0x100 + r.below(0x40) as i32));
        p.push(addi(3, 0, r.below(10) as i32));
        p.push(addi(4, 0, 0x7e0 + r.below(0x20) as i32));
        // x5..x8: genuinely 64-bit values (lui; addi; slli; addi) plus sign-bit-heavy ones.
        for reg in 5..=8 {
            p.push(lui(reg, r.below(0x100000)));
            p.push(addi(reg, reg, r.simm(12)));
            match r.below(3) {
                0 => {}
                1 => {
                    p.push(slli(reg, reg, 1 + r.below(63)));
                    p.push(addi(reg, reg, r.simm(12)));
                }
                _ => {
                    p.push(slli(reg, reg, 32));
                    p.push(addi(reg, reg, r.simm(12)));
                }
            }
        }
        for _ in 0..(8 + r.below(14)) {
            p.push(if tame { tame_word(&mut r) } else { rand_word(&mut r) });
            if tame && r.below(6) == 0 {
                // store a full-width register, reload part of it
                let (base, off) = (1 + r.below(4), r.simm(4) & !7);
                let src = 5 + r.below(4);
                p.push(enc_s(3, base, src, off));
                let f3 = [0, 1, 2, 3, 4, 5, 6][r.below(7) as usize];
                p.push(enc_i(0x03, f3, 5 + r.below(4), base, off + r.below(8) as i32));
            }
        }
        if tame {
            p.push(if r.below(10) == 0 { SPIN } else { EBREAK });
        } else if r.below(10) < 7 {
            p.push(EBREAK);
        }
        let caps = if tame {
            // half IoOutBounded so the custom-3 out channel is exercised
            [Cap::Compute, Cap::Compute, Cap::IoOutBounded, Cap::IoOutBounded, Cap::IoOutBounded, Cap::None]
                [r.below(6) as usize]
        } else {
            [Cap::None, Cap::Compute, Cap::IoOutBounded, Cap::Compute][r.below(4) as usize]
        };
        let max_cycles = [48u64, 96, 96, 160][r.below(4) as usize];
        let pages = [1u16, 1, 1, 2][r.below(4) as usize];
        v.push(Case {
            name: format!("corpus64_{i:03}"),
            code: words(&p),
            caps,
            budget: ResourceBudget::new(max_cycles, 8, pages),
        });
    }
    v
}

const CORPUS_AC_N: u32 = 160;

/// A random RV64C parcel; jumps (C.J / branches / C.JR / C.JALR) are kept rare so most programs
/// run on. Any parcel is allowed, reserved ones included.
fn rand_parcel(r: &mut Rng) -> u16 {
    loop {
        let h = r.next() as u16;
        if h & 3 == 3 {
            continue;
        }
        let (q, f3) = (h & 3, h >> 13);
        let jump = (q == 1 && f3 >= 5) || (q == 2 && f3 == 4 && (h >> 2) & 0x1f == 0 && (h >> 7) & 0x1f != 0);
        if jump && r.below(6) != 0 {
            continue;
        }
        // Mostly decodable parcels (generation-time filter only; the oracle still runs all).
        if bilkrnl_core::bilisa::bilisa64::expand_c(h).is_none() && r.below(16) != 0 {
            continue;
        }
        return h;
    }
}

/// RV64A on the prelude bases x1..x4 (x1 8-aligned, x2/x3 arbitrary, x4 near the arena top):
/// a mix of successes, misaligned and out-of-arena faults, LR/SC pairs.
fn rand_amo(r: &mut Rng, p: &mut Vec<I>) {
    let rd = 5 + r.below(4);
    // mostly an 8-aligned in-arena base (x1, x8..x15); sometimes x2..x4 (misaligned / near top)
    let base = match r.below(8) {
        0 => 2 + r.below(3),
        1..=3 => 1,
        _ => 8 + r.below(8),
    };
    let src = r.below(16);
    let f3 = 2 + r.below(2);
    const F5: [u32; 11] = [0x00, 0x01, 0x04, 0x0c, 0x08, 0x10, 0x14, 0x18, 0x1c, LR, SC];
    match r.below(8) {
        0 | 1 => {
            p.push(I::W(amo(LR, r.below(4), f3, rd, base, 0)));
            if r.below(3) == 0 {
                p.push(I::W(enc_i(0x13, 0, 5 + r.below(4), src, r.simm(8))));
            }
            let b2 = if r.below(5) == 0 { 8 + r.below(8) } else { base };
            p.push(I::W(amo(SC, r.below(4), 2 + r.below(2), 5 + r.below(4), b2, src)));
        }
        _ => p.push(I::W(amo(F5[r.below(11) as usize], r.below(4), f3, rd, base, src))),
    }
}

fn corpus_ac_cases() -> Vec<Case> {
    let mut r = Rng(0xbb67_ae85_84ca_a73b);
    let mut v = Vec::new();
    for i in 0..CORPUS_AC_N {
        let mut p: Vec<I> = Vec::new();
        p.push(I::W(addi(1, 0, 0x80 + (r.below(8) * 8) as i32)));
        p.push(I::W(addi(2, 0, 0x100 + r.below(0x40) as i32)));
        p.push(I::W(addi(3, 0, r.below(10) as i32)));
        p.push(I::W(addi(4, 0, 0x7e0 + r.below(0x20) as i32)));
        for reg in 5..=15 {
            p.push(I::W(lui(reg, r.below(0x100000))));
            p.push(I::W(addi(reg, reg, r.simm(12))));
            if r.below(2) == 0 {
                p.push(I::W(slli(reg, reg, 1 + r.below(63))));
            }
        }
        // x8..x15 (the C.* rd'/rs1' registers) as in-arena 8-aligned addresses half the time
        for reg in 8..=15 {
            if r.below(8) != 0 {
                p.push(I::W(addi(reg, 0, (0x100 + 8 * r.below(0x40)) as i32)));
            }
        }
        for _ in 0..(6 + r.below(14)) {
            match r.below(10) {
                0..=4 => p.push(I::H(rand_parcel(&mut r))),
                5..=7 => rand_amo(&mut r, &mut p),
                _ => p.push(I::W(tame_word(&mut r))),
            }
        }
        p.push(if r.below(2) == 0 { I::H(C_EBREAK) } else { I::W(EBREAK) });
        v.push(Case {
            name: format!("corpus64ac_{i:03}"),
            code: mix(&p),
            caps: [Cap::Compute, Cap::IoOutBounded][r.below(2) as usize],
            budget: ResourceBudget::new([64u64, 128, 128, 200][r.below(4) as usize], 8, [1u16, 1, 2][r.below(3) as usize]),
        });
    }
    v
}

fn manifest() -> String {
    let mut m = String::from(
        "# DRAFT bilisa64/draft named cases (unsealed; may change). Generated by\n\
         # tests/bilisa/test_bilisa64_c_fixtures.rs (BILISA_BLESS=1).\n\
         # name caps max_cycles pages exit_tag fault_code cycles mem_hw caps_exit artifact_digest state_digest code_hex\n",
    );
    for c in named_cases() {
        let (line, _, _, _) = result_fields(&c);
        writeln!(m, "{} {} {}", c.name, line, hex(&c.code)).unwrap();
    }
    m
}

fn corpus() -> String {
    let mut s = String::from(
        "# DRAFT bilisa64/draft deterministic RV64IM + custom-3 corpus, then RV64A/C lines 320.. (xorshift64*, unsealed; may change).\n\
         # caps max_cycles pages exit_tag fault_code cycles mem_hw caps_exit artifact_digest state_digest code_hex\n",
    );
    let mut kinds = [0usize; 3];
    let mut faults = std::collections::BTreeSet::new();
    let mut with_out = 0usize;
    let (mut ac_halt, mut ac_faults) = (0usize, std::collections::BTreeSet::new());
    for c in corpus_ac_cases() {
        let (_, tag, fault, _) = result_fields(&c);
        ac_halt += (tag == 0) as usize;
        if tag == 2 {
            ac_faults.insert(fault);
        }
    }
    eprintln!("A/C corpus: {ac_halt} halts, faults {ac_faults:?}");
    assert!(ac_halt > 20, "A/C corpus halts: {ac_halt}");
    assert!(ac_faults.len() >= 3, "A/C corpus fault variety: {ac_faults:?}");
    for c in corpus_cases().into_iter().chain(corpus_ac_cases()) {
        let (line, tag, fault, out_len) = result_fields(&c);
        with_out += (out_len > 0) as usize;
        kinds[tag as usize] += 1;
        if tag == 2 {
            faults.insert(fault);
        }
        writeln!(s, "{} {}", line, hex(&c.code)).unwrap();
    }
    assert!(kinds[0] > 20, "corpus halts: {kinds:?}");
    assert!(kinds[1] > 5, "corpus budget exits: {kinds:?}");
    assert!(kinds[2] > 50, "corpus faults: {kinds:?}");
    assert!(faults.len() >= 4, "corpus fault variety: {faults:?}");
    // custom-3 must actually be exercised: some runs emit out, and both out-specific faults occur
    // (5 = MissingCap, 6 = OutOverflow).
    assert!(with_out > 10, "corpus cases with non-empty out: {with_out}");
    assert!(faults.contains(&5) && faults.contains(&6), "corpus custom-3 faults: {faults:?}");
    s
}

fn check_or_write(name: &str, want: &str) {
    let path = dir().join(name);
    if bless() {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, want).unwrap_or_else(|e| panic!("write {}: {e}", path.display()));
        return;
    }
    let have = fs::read_to_string(&path).unwrap_or_else(|e| {
        panic!("read {} ({e}); run with BILISA_BLESS=1 to generate", path.display())
    });
    assert_eq!(
        have, want,
        "{} is stale vs the Rust bilisa64/draft oracle; BILISA_BLESS=1 to regenerate",
        path.display()
    );
}

/// SHA-256 over the RV64C expansion of every 16-bit value with `h[1:0] != 0b11`, in order, as
/// u32 LE (0 for a reserved parcel). The C body's independent `bil_bilisa64_expand_c` must hash
/// to the same value (all 49152 parcels, not just the ones the programs happen to execute).
fn cexpand() -> String {
    let mut b = Vec::with_capacity(49152 * 4);
    for h in 0..=u16::MAX {
        if h & 3 != 3 {
            let w = bilkrnl_core::bilisa::bilisa64::expand_c(h).unwrap_or(0);
            b.extend_from_slice(&w.to_le_bytes());
        }
    }
    let n = b.len() / 4;
    let none = (0..=u16::MAX).filter(|&h| h & 3 != 3 && bilkrnl_core::bilisa::bilisa64::expand_c(h).is_none()).count();
    format!(
        "# DRAFT bilisa64/draft RV64C expansion table digest (unsealed). parcels reserved sha256\n{n} {none} {}\n",
        hex32(&bilkrnl_core::digest::sha256(&b))
    )
}

#[test]
fn bilisa64_c_fixtures_match_rust_oracle() {
    check_or_write("manifest.txt", &manifest());
    check_or_write("corpus.txt", &corpus());
    check_or_write("cexpand.txt", &cexpand());
}

/// Case table sanity.
#[test]
fn bilisa64_named_cases_all_construct_and_are_unique() {
    let cases = named_cases();
    let mut names: Vec<_> = cases.iter().map(|c| c.name.clone()).collect();
    names.sort();
    names.dedup();
    assert_eq!(names.len(), cases.len(), "duplicate case names");
    assert!(cases.len() >= 60);
}

/// Spec-derived end states for the A/C named cases (independent of the lockstep: catches a bug
/// shared by the Rust and C bodies).
#[test]
fn bilisa64_ac_named_semantics() {
    let cases = named_cases();
    let run = |name: &str| {
        let c = cases.iter().find(|c| c.name == name).unwrap_or_else(|| panic!("{name}"));
        let mut vm = BilVm64::new(&c.code, 0, c.budget, c.caps).unwrap();
        let r = vm.run();
        (vm, r.exit)
    };
    let ld = |vm: &BilVm64, a: usize| u64::from_le_bytes(vm.mem[a..a + 8].try_into().unwrap());
    let big = 0x1234_5678_8000_0005u64;

    let (vm, e) = run("d64_a_lr_sc");
    assert_eq!(e, ExitReason::Halt);
    assert_eq!((vm.x[6], vm.x[8], vm.x[9], vm.x[10]), ((-7i64) as u64, 0, 1, 93));
    let (vm, _) = run("d64_a_sc_fail");
    assert_eq!((vm.x[5], vm.x[8], vm.x[9], vm.x[10], vm.x[11]), (1, 1, 1, 0, 0));
    let (vm, _) = run("d64_a_lr_sc_w");
    assert_eq!((vm.x[6], vm.x[8], vm.x[9]), (0xffff_ffff_8000_0005, 0, 0x1234_5678_ffff_fffe));
    // .W ops see old = sext(0x8000_0005) and only rewrite the low word.
    let w_old = 0xffff_ffff_8000_0005u64;
    let m3 = (-3i64) as u64;
    for (op, new_w, new_d) in [
        ("add", 0x8000_0002u64, big.wrapping_sub(3)),
        ("swap", 0xffff_fffd, m3),
        ("min", 0x8000_0005, big.min(m3) as i64 as u64), // signed: big > 0 > -3 ⇒ -3 for .D
        ("maxu", 0xffff_fffd, m3),
        ("minu", 0x8000_0005, big),
    ] {
        let (vm, e) = run(&format!("d64_a_amo{op}_w"));
        assert_eq!(e, ExitReason::Halt, "{op}_w");
        assert_eq!(vm.x[8], w_old, "{op}_w rd");
        assert_eq!(vm.x[9], (big & !0xffff_ffff) | new_w, "{op}_w mem");
        let (vm, _) = run(&format!("d64_a_amo{op}_d"));
        assert_eq!(vm.x[8], big, "{op}_d rd");
        let want = if op == "min" { m3 } else { new_d };
        assert_eq!(vm.x[9], want, "{op}_d mem");
    }
    let (vm, _) = run("d64_a_amo_rd_alias");
    assert_eq!((vm.x[7], vm.x[1], vm.x[9]), (40, 42, 40));
    for n in ["d64_a_amo_misaligned", "d64_a_lr_misaligned", "d64_a_sc_misaligned", "d64_a_amo_oob"] {
        assert_eq!(run(n).1, ExitReason::Fault(FaultKind::MemOob), "{n}");
    }
    let (_, e) = run("d64_a_funct5_illegal");
    assert!(matches!(e, ExitReason::Fault(FaultKind::IllegalInsn(w)) if w & 0x7f == 0x2f));

    let (vm, e) = run("d64_c_jumps");
    assert_eq!(e, ExitReason::Halt);
    assert_eq!(vm.pc, 42);
    assert_eq!(
        (vm.x[9], vm.x[10], vm.x[1], vm.x[12], vm.x[13], vm.x[14], vm.x[15]),
        (0, 3, 22, 6, 30, 8, 0)
    );
    let (vm, e) = run("d64_c_loop");
    assert_eq!((e, vm.x[9], vm.x[8]), (ExitReason::Halt, 55, 0));
    let (vm, _) = run("d64_c_alu");
    // x8 = (-5 + 31) - (7 & -2); C.SUBW 0 - 0x7fff_f03e and C.ADDW 2 * 0x7fff_f03e sign-extend.
    assert_eq!((vm.x[8], vm.x[15], vm.x[14]), (20, 0xffff_ffff_8000_0fc2, 0xffff_ffff_ffff_e07c));
    let (vm, _) = run("d64_c_mem");
    assert_eq!((vm.x[2], vm.x[8], vm.x[9]), (0x1c0, 0x200, 0x1c0 + 1020));
    let m9 = (-9i64) as u64;
    assert_eq!((vm.x[11], vm.x[12], vm.x[14], vm.x[15]), (m9, m9, m9, m9));
    assert_eq!(ld(&vm, 0x1c8), m9);
    for (n, h) in [("zero", 0u32), ("fld", 0x2000), ("addiw_x0", 0x2001), ("jr_x0", 0x8002)] {
        let (vm, e) = run(&format!("d64_c_rsv_{n}"));
        assert_eq!((e, vm.pc), (ExitReason::Fault(FaultKind::IllegalInsn(h)), 2), "{n}");
    }
    let (vm, e) = run("d64_c_fetch_straddle");
    assert_eq!((e, vm.pc), (ExitReason::Fault(FaultKind::PcOob), 4094));
    let (vm, e) = run("d64_c_fetch_tail");
    assert_eq!((e, vm.pc, vm.x[10]), (ExitReason::Fault(FaultKind::PcOob), 4096, 1));
}
