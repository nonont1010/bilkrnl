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
use bilkrnl_core::isa::ExitReason;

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
    v.push(case("d64_pc_misalign", c, b1(), &[addi(1, 0, 2), enc_i(0x67, 0, 0, 1, 0), EBREAK]));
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
        "# DRAFT bilisa64/draft deterministic RV64IM + custom-3 corpus (xorshift64*, unsealed; may change).\n\
         # caps max_cycles pages exit_tag fault_code cycles mem_hw caps_exit artifact_digest state_digest code_hex\n",
    );
    let mut kinds = [0usize; 3];
    let mut faults = std::collections::BTreeSet::new();
    let mut with_out = 0usize;
    for c in corpus_cases() {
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

#[test]
fn bilisa64_c_fixtures_match_rust_oracle() {
    check_or_write("manifest.txt", &manifest());
    check_or_write("corpus.txt", &corpus());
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
