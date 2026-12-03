//! 3A M3 leftover: XL_GFX (`custom-0`: `gfx.dot4` / `gfx.madd4` / `gfx.pack_rgba8`) lockstep
//! corpus for the C second body (`softcpu/qemu/bil_bilisa.c`).
//!
//! The Rust oracle is the source of truth. This test:
//! 1. builds named XL_GFX cases (happy paths, NaN canonicalisation to `0x7fc00000`, strides,
//!    overlap snapshot, descriptor/lane faults, illegal encodings, budget, page high-water) and
//!    checks each against expectations written by hand in this file (independent of the
//!    interpreter) — see [`named_cases`];
//! 2. adds a deterministic random XL_GFX corpus (NaN/inf/denormal/payload lane values, mutated
//!    descriptors, junk `custom-0` words);
//! 3. checks the committed files under `tests/bilisa/fixtures/` (`manifest_gfx.txt`,
//!    `corpus_gfx.txt`, `v2g_*.bin`) and `tests/bilisa/golden/v2g_*` are exactly what the
//!    oracle produces, so `make -C softcpu/qemu test-bilisa` feeds the C body the same bytes.
//!
//! Everything runs under `bilisa/2` `tariff_id = 1`. `custom-0` is tariff-independent in the
//! oracle; every case is also asserted identical under `tariff_id = 2` here, and the C harness
//! repeats that check. V1 / SoftISA / `v2_*` / `v2t2_*` goldens are NOT touched: new goldens live
//! under `tests/bilisa/golden/v2g_*`.
//!
//! Regenerate after an intentional contract change:
//! `BILISA_BLESS=1 cargo test -p bilkrnl-tests --test test_bilisa_xl_gfx_c`.

use std::env;
use std::fmt::Write as _;
use std::fs;
use std::path::PathBuf;

use bilkrnl_core::bilisa::digest::{bilisa_artifact_digest, exit_fault_code};
use bilkrnl_core::bilisa::workloads::run_v2_with;
use bilkrnl_core::bilisa::{fixture_dotpack_ebreak, fixture_pack8_ebreak, BilVm};
use bilkrnl_core::budget::ResourceBudget;
use bilkrnl_core::cap::Cap;
use bilkrnl_core::digest::{hex32, sha256};
use bilkrnl_core::isa::{EnclaveResult, ExitReason, FaultKind};

const NAN_CANON: u32 = 0x7fc0_0000;

// Standard layout for hand-written cases (image is zero-extended to the arena).
const DA: usize = 0x100; // descriptor A
const DB: usize = 0x110; // descriptor B
const DC: usize = 0x120; // descriptor C / madd4 destination
const LA: usize = 0x140; // lanes A
const LB: usize = 0x160; // lanes B
const LC: usize = 0x180; // lanes C

fn fixtures_dir() -> PathBuf {
    PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"))
        .join("bilisa")
        .join("fixtures")
}

fn golden_dir() -> PathBuf {
    PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"))
        .join("bilisa")
        .join("golden")
}

fn bless() -> bool {
    env::var("BILISA_BLESS").is_ok()
}

fn f(x: f32) -> u32 {
    x.to_bits()
}

// --- encoders --------------------------------------------------------------------------

fn addi(rd: u32, rs1: u32, imm: i32) -> u32 {
    ((imm as u32 & 0xfff) << 20) | (rs1 << 15) | (rd << 7) | 0x13
}
fn custom0(f7: u32, f3: u32, rd: u32, rs1: u32, rs2: u32) -> u32 {
    (f7 << 25) | (rs2 << 20) | (rs1 << 15) | (f3 << 12) | (rd << 7) | 0x0b
}
fn dot4(rd: u32, rs1: u32, rs2: u32) -> u32 {
    custom0(0b0000001, 0, rd, rs1, rs2)
}
fn madd4(rd: u32, rs1: u32, rs2: u32) -> u32 {
    custom0(0b0000010, 0, rd, rs1, rs2)
}
fn pack(rd: u32, rs1: u32) -> u32 {
    custom0(0b0000101, 0, rd, rs1, 0)
}
const EBREAK: u32 = 0x0010_0073;

// --- image builder ---------------------------------------------------------------------

struct Img(Vec<u8>);

impl Img {
    fn new(len: usize) -> Self {
        Img(vec![0; len])
    }
    fn word(mut self, at: usize, w: u32) -> Self {
        self.0[at..at + 4].copy_from_slice(&w.to_le_bytes());
        self
    }
    fn code(mut self, words: &[u32]) -> Self {
        for (i, w) in words.iter().enumerate() {
            self.0[i * 4..i * 4 + 4].copy_from_slice(&w.to_le_bytes());
        }
        self
    }
    fn desc(self, at: usize, base: u32, len: u32, stride: u32, width: u32) -> Self {
        self.word(at, base)
            .word(at + 4, len)
            .word(at + 8, stride)
            .word(at + 12, width)
    }
    fn lanes(mut self, at: usize, bits: [u32; 4]) -> Self {
        for (i, b) in bits.iter().enumerate() {
            self = self.word(at + i * 4, *b);
        }
        self
    }
}

/// `DA/DB/DC` descriptors (contiguous, `len 4`, `width 4`) over `LA/LB/LC` with the given lane
/// bit patterns, plus `prologue (x1,x2,x3 = DA,DB,DC) ; body ; ebreak`.
fn std_img(body: &[u32], a: [u32; 4], b: [u32; 4], c: [u32; 4]) -> Img {
    let mut code = vec![
        addi(1, 0, DA as i32),
        addi(2, 0, DB as i32),
        addi(3, 0, DC as i32),
    ];
    code.extend_from_slice(body);
    code.push(EBREAK);
    Img::new(0x200)
        .code(&code)
        .desc(DA, LA as u32, 4, 0, 4)
        .desc(DB, LB as u32, 4, 0, 4)
        .desc(DC, LC as u32, 4, 0, 4)
        .lanes(LA, a)
        .lanes(LB, b)
        .lanes(LC, c)
}

fn lanes_f(v: [f32; 4]) -> [u32; 4] {
    [f(v[0]), f(v[1]), f(v[2]), f(v[3])]
}

// --- named cases -----------------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
enum Want {
    Halt,
    Budget,
    Fault(FaultKind),
}

struct Case {
    name: String,
    code: Vec<u8>,
    caps: Cap,
    budget: ResourceBudget,
}

struct Named {
    case: Case,
    want: Want,
    cycles: u64,
    /// Independent register expectations `(xN, value)`.
    x: Vec<(usize, u32)>,
    /// Independent memory-word expectations `(addr, value)`.
    mem: Vec<(usize, u32)>,
}

fn named(
    name: &str,
    code: Vec<u8>,
    budget: ResourceBudget,
    want: Want,
    cycles: u64,
    x: &[(usize, u32)],
    mem: &[(usize, u32)],
) -> Named {
    Named {
        case: Case {
            name: format!("v2g_{name}"),
            code,
            caps: Cap::IoOutBounded,
            budget,
        },
        want,
        cycles,
        x: x.to_vec(),
        mem: mem.to_vec(),
    }
}

fn b1() -> ResourceBudget {
    ResourceBudget::new(64, 8, 1)
}

fn named_cases() -> Vec<Named> {
    let inf = f32::INFINITY;
    let mut v = Vec::new();
    let ones = [1.0f32; 4];

    // --- frozen demo images (the same bytes the V1 goldens use) ---
    v.push(named(
        "pack8",
        fixture_pack8_ebreak().1,
        b1(),
        Want::Halt,
        4,
        &[(5, 0x40ff_8000)],
        &[],
    ));
    v.push(named(
        "dotpack",
        fixture_dotpack_ebreak().1,
        b1(),
        Want::Halt,
        15,
        &[(6, f(0.5)), (5, 0x8080_8080)],
        &[],
    ));

    // --- dot4 ---
    v.push(named(
        "dot4_basic",
        std_img(&[dot4(5, 1, 2)], lanes_f([1.0, 2.0, 3.0, 4.0]), lanes_f([5.0, 6.0, 7.0, 8.0]), [0; 4]).0,
        b1(),
        Want::Halt,
        5,
        &[(5, f(70.0))],
        &[],
    ));
    // A lanes strided by 8 (junk 999.0 in the gaps), B contiguous: 1*5+2*6+3*7+4*8 = 70.
    v.push(named(
        "dot4_strided",
        std_img(&[dot4(5, 1, 2)], [0; 4], lanes_f([5.0, 6.0, 7.0, 8.0]), [0; 4])
            .desc(DA, LA as u32, 4, 8, 4)
            .lanes(LA, lanes_f([1.0, 999.0, 2.0, 999.0]))
            .lanes(LA + 16, lanes_f([3.0, 999.0, 4.0, 999.0]))
            .0,
        b1(),
        Want::Halt,
        5,
        &[(5, f(70.0))],
        &[],
    ));
    // inf * 0 = NaN -> canonical bits.
    v.push(named(
        "dot4_nan_inf_times_zero",
        std_img(&[dot4(5, 1, 2)], lanes_f([inf, 0.0, 0.0, 0.0]), lanes_f([0.0; 4]), [0; 4]).0,
        b1(),
        Want::Halt,
        5,
        &[(5, NAN_CANON)],
        &[],
    ));
    // Signalling NaN with payload times 1.0 -> canonical bits (payload is dropped).
    v.push(named(
        "dot4_nan_signalling_payload",
        std_img(&[dot4(5, 1, 2)], [0x7fa0_0001, 0, 0, 0], lanes_f([1.0, 0.0, 0.0, 0.0]), [0; 4]).0,
        b1(),
        Want::Halt,
        5,
        &[(5, NAN_CANON)],
        &[],
    ));
    // Negative quiet NaN with payload in a later lane.
    v.push(named(
        "dot4_nan_negative_payload",
        std_img(&[dot4(5, 1, 2)], [0, 0, 0xffc1_2345, 0], lanes_f(ones), [0; 4]).0,
        b1(),
        Want::Halt,
        5,
        &[(5, NAN_CANON)],
        &[],
    ));
    // Non-NaN specials pass through bit-exact.
    v.push(named(
        "dot4_inf_passthrough",
        std_img(&[dot4(5, 1, 2)], lanes_f([inf, 0.0, 0.0, 0.0]), lanes_f([1.0, 0.0, 0.0, 0.0]), [0; 4]).0,
        b1(),
        Want::Halt,
        5,
        &[(5, 0x7f80_0000)],
        &[],
    ));
    // 0.0 + (-0.0 * 1.0) = +0.0 (sum starts at +0).
    v.push(named(
        "dot4_negzero_sum_is_poszero",
        std_img(&[dot4(5, 1, 2)], lanes_f([-0.0; 4]), lanes_f(ones), [0; 4]).0,
        b1(),
        Want::Halt,
        5,
        &[(5, 0)],
        &[],
    ));
    // rd = x0 discards the result.
    v.push(named(
        "dot4_rd_x0",
        std_img(&[dot4(0, 1, 2)], lanes_f(ones), lanes_f(ones), [0; 4]).0,
        b1(),
        Want::Halt,
        5,
        &[(0, 0)],
        &[],
    ));

    // --- madd4 (rd register holds the destination descriptor address) ---
    v.push(named(
        "madd4_basic",
        std_img(
            &[madd4(3, 1, 2)],
            lanes_f([1.0, 2.0, 3.0, 4.0]),
            lanes_f([5.0, 6.0, 7.0, 8.0]),
            lanes_f([10.0, 20.0, 30.0, 40.0]),
        )
        .0,
        b1(),
        Want::Halt,
        5,
        &[(3, DC as u32)],
        &[(LC, f(15.0)), (LC + 4, f(32.0)), (LC + 8, f(51.0)), (LC + 12, f(72.0))],
    ));
    v.push(named(
        "madd4_nan_canonical",
        std_img(
            &[madd4(3, 1, 2)],
            lanes_f([inf, 1.0, 1.0, 1.0]),
            lanes_f([0.0, 2.0, 2.0, 2.0]),
            [f(1.0), 0xffc1_2345, f(1.0), f(-0.0)],
        )
        .0,
        b1(),
        Want::Halt,
        5,
        &[],
        &[(LC, NAN_CANON), (LC + 4, NAN_CANON), (LC + 8, f(3.0)), (LC + 12, f(2.0))],
    ));
    // -0.0 * 1.0 + -0.0 = -0.0: non-NaN results are stored bit-exact.
    v.push(named(
        "madd4_negzero_passthrough",
        std_img(&[madd4(3, 1, 2)], lanes_f([-0.0; 4]), lanes_f(ones), lanes_f([-0.0; 4])).0,
        b1(),
        Want::Halt,
        5,
        &[],
        &[(LC, 0x8000_0000), (LC + 12, 0x8000_0000)],
    ));
    // Destination lanes overlap source A lanes: all loads happen before any store.
    v.push(named(
        "madd4_overlap_snapshot",
        std_img(&[madd4(3, 1, 2)], lanes_f([1.0, 2.0, 3.0, 4.0]), lanes_f(ones), [0; 4])
            .desc(DC, (LA + 4) as u32, 4, 0, 4)
            .word(LA + 16, f(5.0))
            .0,
        b1(),
        Want::Halt,
        5,
        &[],
        &[(LA + 4, f(3.0)), (LA + 8, f(5.0)), (LA + 12, f(7.0)), (LA + 16, f(9.0))],
    ));
    // Strided destination.
    v.push(named(
        "madd4_strided_dest",
        std_img(&[madd4(3, 1, 2)], lanes_f(ones), lanes_f([2.0; 4]), [0; 4])
            .desc(DC, LC as u32, 4, 8, 4)
            .lanes(LC, lanes_f([1.0, 9.0, 1.0, 9.0]))
            .lanes(LC + 16, lanes_f([1.0, 9.0, 1.0, 9.0]))
            .0,
        b1(),
        Want::Halt,
        5,
        &[],
        &[(LC, f(3.0)), (LC + 4, f(9.0)), (LC + 8, f(3.0)), (LC + 16, f(3.0)), (LC + 24, f(3.0))],
    ));

    // --- pack_rgba8 ---
    // NaN -> 0, -inf -> 0, +inf -> 255, 0.5 -> 128 (lane 0 is the low byte).
    v.push(named(
        "pack_nan_clamp",
        std_img(&[pack(5, 1)], [NAN_CANON, f(f32::NEG_INFINITY), f(inf), f(0.5)], [0; 4], [0; 4]).0,
        b1(),
        Want::Halt,
        5,
        &[(5, 0x80ff_0000)],
        &[],
    ));
    // -0.0 -> 0, 0.5 -> 128, 2.0 clamps to 255, 1/255 -> 1.
    v.push(named(
        "pack_round_and_clamp",
        std_img(&[pack(5, 1)], lanes_f([-0.0, 0.5, 2.0, 1.0 / 255.0]), [0; 4], [0; 4]).0,
        b1(),
        Want::Halt,
        5,
        &[(5, 0x01ff_8000)],
        &[],
    ));
    // Signalling-NaN payloads in every lane -> 0.
    v.push(named(
        "pack_all_nan_payloads",
        std_img(&[pack(5, 1)], [0x7fa0_0001, 0xffc1_2345, 0x7fff_ffff, 0xffff_ffff], [0; 4], [0; 4]).0,
        b1(),
        Want::Halt,
        5,
        &[(5, 0)],
        &[],
    ));
    // rs2 is ignored by pack_rgba8; rd = x0 discards.
    v.push(named(
        "pack_ignores_rs2",
        std_img(&[custom0(0b0000101, 0, 5, 1, 7)], lanes_f([1.0; 4]), [0; 4], [0; 4]).0,
        b1(),
        Want::Halt,
        5,
        &[(5, 0xffff_ffff)],
        &[],
    ));
    v.push(named(
        "pack_rd_x0",
        std_img(&[pack(0, 1)], lanes_f([1.0; 4]), [0; 4], [0; 4]).0,
        b1(),
        Want::Halt,
        5,
        &[(0, 0)],
        &[],
    ));

    // --- descriptor / lane faults (all MemOob) ---
    let oob = Want::Fault(FaultKind::MemOob);
    v.push(named(
        "fault_desc_len3",
        std_img(&[dot4(5, 1, 2)], lanes_f(ones), lanes_f(ones), [0; 4]).desc(DA, LA as u32, 3, 0, 4).0,
        b1(),
        oob,
        4,
        &[],
        &[],
    ));
    v.push(named(
        "fault_desc_width8",
        std_img(&[dot4(5, 1, 2)], lanes_f(ones), lanes_f(ones), [0; 4]).desc(DB, LB as u32, 4, 0, 8).0,
        b1(),
        oob,
        4,
        &[],
        &[],
    ));
    // Descriptor straddles the end of the arena.
    v.push(named(
        "fault_desc_addr_oob",
        Img::new(0x200)
            .code(&[addi(1, 0, 2047), addi(1, 1, 2047), pack(5, 1), EBREAK])
            .0,
        b1(),
        oob,
        3,
        &[],
        &[],
    ));
    // lane 3 * stride overflows u32.
    v.push(named(
        "fault_lane_stride_overflow",
        std_img(&[dot4(5, 1, 2)], lanes_f(ones), lanes_f(ones), [0; 4])
            .desc(DA, LA as u32, 4, 0x6000_0000, 4)
            .0,
        b1(),
        oob,
        4,
        &[],
        &[],
    ));
    // Lane address would wrap past u32::MAX.
    v.push(named(
        "fault_lane_base_wrap",
        std_img(&[dot4(5, 1, 2)], lanes_f(ones), lanes_f(ones), [0; 4])
            .desc(DB, 0xffff_fff8, 4, 8, 4)
            .0,
        b1(),
        oob,
        4,
        &[],
        &[],
    ));
    // madd4: destination lane 1 is outside the arena; nothing may be stored.
    v.push(named(
        "fault_madd4_dest_oob_no_partial_store",
        std_img(&[madd4(3, 1, 2)], lanes_f(ones), lanes_f(ones), [0; 4])
            .desc(DC, 0xffc, 4, 0, 4)
            .0,
        b1(),
        oob,
        4,
        &[],
        &[(0xffc, 0)],
    ));
    // madd4 with rd = x0: "descriptor" at address 0 is the code itself -> invalid.
    v.push(named(
        "fault_madd4_rd_x0",
        std_img(&[madd4(0, 1, 2)], lanes_f(ones), lanes_f(ones), [0; 4]).0,
        b1(),
        oob,
        4,
        &[],
        &[],
    ));

    // --- illegal encodings (V2 reports the full word) ---
    let illegal = |w: u32| Want::Fault(FaultKind::IllegalInsn(w));
    v.push(named(
        "illegal_funct7_7f",
        Img::new(0x200).code(&[custom0(0x7f, 0, 5, 1, 2), EBREAK]).0,
        b1(),
        illegal(custom0(0x7f, 0, 5, 1, 2)),
        1,
        &[],
        &[],
    ));
    v.push(named(
        "illegal_funct7_reserved_3",
        Img::new(0x200).code(&[custom0(3, 0, 5, 1, 2), EBREAK]).0,
        b1(),
        illegal(custom0(3, 0, 5, 1, 2)),
        1,
        &[],
        &[],
    ));
    v.push(named(
        "illegal_funct7_zero",
        Img::new(0x200).code(&[custom0(0, 0, 5, 1, 2), EBREAK]).0,
        b1(),
        illegal(custom0(0, 0, 5, 1, 2)),
        1,
        &[],
        &[],
    ));
    v.push(named(
        "illegal_dot4_funct3_1",
        std_img(&[custom0(1, 1, 5, 1, 2)], lanes_f(ones), lanes_f(ones), [0; 4]).0,
        b1(),
        illegal(custom0(1, 1, 5, 1, 2)),
        4,
        &[],
        &[],
    ));

    // --- budget ---
    // 3 prologue retires + dot4 would be the 4th: max_cycles = 3 exits on the dot4 itself.
    v.push(named(
        "budget_exceeded_on_gfx",
        std_img(&[dot4(5, 1, 2)], lanes_f(ones), lanes_f(ones), [0; 4]).0,
        ResourceBudget::new(3, 8, 1),
        Want::Budget,
        4,
        &[(5, 0)],
        &[],
    ));

    // --- page high-water (descriptor straddling a page, like LW) ---
    // Descriptor at 4094 (unaligned) spans pages 0 and 1: needs a 2-page budget. The 1-page
    // image is truncated to the arena (an image larger than the arena is an init fault).
    let straddle = |len: usize| {
        let mut img = Img::new(4094 + 16 + 0x20)
            .code(&[addi(1, 0, 2047), addi(1, 1, 2047), pack(5, 1), EBREAK])
            .desc(4094, 0x80, 4, 0, 4)
            .lanes(0x80, lanes_f([1.0; 4]));
        img.0.truncate(len);
        img.0
    };
    v.push(named(
        "pack_page_straddle_two_pages",
        straddle(4094 + 16 + 0x20),
        ResourceBudget::new(64, 8, 2),
        Want::Halt,
        4,
        &[(5, 0xffff_ffff)],
        &[],
    ));
    v.push(named(
        "fault_pack_page_straddle_one_page",
        straddle(4096),
        ResourceBudget::new(64, 8, 1),
        oob,
        3,
        &[],
        &[],
    ));
    v
}

// --- deterministic random corpus -------------------------------------------------------

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u32 {
        // xorshift64*
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        (self.0.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 32) as u32
    }
    fn below(&mut self, n: u32) -> u32 {
        self.next() % n
    }
}

const BITS_POOL: [u32; 20] = [
    0x0000_0000, // +0
    0x8000_0000, // -0
    0x3f80_0000, // 1
    0xbf80_0000, // -1
    0x3f00_0000, // 0.5
    0x3e80_0000, // 0.25
    0x4000_0000, // 2
    0x7f80_0000, // +inf
    0xff80_0000, // -inf
    0x7fc0_0000, // canonical qNaN
    0x7fa0_0001, // sNaN + payload
    0xffc1_2345, // negative qNaN + payload
    0x7fff_ffff,
    0x0000_0001, // smallest denormal
    0x007f_ffff, // largest denormal
    0x7f7f_ffff, // f32::MAX
    0x3b80_8081, // 1/255
    0x3b00_0000, // 2^-9
    0x437f_0000, // 255.0
    0x3f7f_ffff, // just below 1.0
];

fn lane_bits(r: &mut Rng) -> u32 {
    match r.below(4) {
        0 | 1 => BITS_POOL[r.below(BITS_POOL.len() as u32) as usize],
        2 => f((r.below(41) as i32 - 20) as f32 / 8.0),
        _ => r.next(),
    }
}

const CORPUS_N: u32 = 320;
// Corpus layout.
const CDESC: [usize; 4] = [0x100, 0x110, 0x120, 0x130];
const CLANES: [usize; 4] = [0x200, 0x240, 0x280, 0x2c0];

fn corpus_cases() -> Vec<Case> {
    let mut r = Rng(0x1357_9bdf_2468_ace1);
    let mut v = Vec::new();
    for i in 0..CORPUS_N {
        // "Tame" cases keep every descriptor valid and every op well-formed, so the corpus mostly
        // runs XL_GFX arithmetic to EBREAK; the rest mutate descriptors / encodings.
        let tame = r.below(10) < 6;
        let mut img = Img::new(0x300);
        // Lanes: 16 random words per region (stride-16 lanes reach +52 bytes).
        for region in CLANES {
            for w in 0..16 {
                img = img.word(region + w * 4, lane_bits(&mut r));
            }
        }
        // Descriptors (mostly valid, some mutated).
        for (d, region) in CDESC.iter().zip(CLANES) {
            let base = match if tame { [12, 12, 12, 2, 3, 4, 12, 12][r.below(8) as usize] } else { r.below(12) } {
                0 => 0x0ff8,           // straddles the page end for 1-page budgets
                1 => 0xffff_fff0,      // wraps / OOB
                2 | 3 => region as u32 + 4,
                4 => region as u32 + 16, // overlaps the next region
                _ => region as u32,
            };
            let len = match if tame { 14 } else { r.below(14) } {
                0 => 3,
                1 => 0,
                2 => 9,
                _ => 4,
            };
            let stride = match r.below(14) {
                0 if !tame => 0x6000_0000,
                0 => 4,
                1 => 3,
                2..=4 => 4,
                5..=7 => 8,
                8 | 9 => 16,
                _ => 0,
            };
            let width = match if tame { 14 } else { r.below(14) } {
                0 => 8,
                1 => 2,
                2 => 0,
                _ => 4,
            };
            img = img.desc(*d, base, len, stride, width);
        }
        // Program.
        let mut code = vec![
            addi(1, 0, CDESC[0] as i32),
            addi(2, 0, CDESC[1] as i32),
            addi(3, 0, CDESC[2] as i32),
            addi(4, 0, CDESC[3] as i32),
        ];
        let pick_d = |r: &mut Rng| {
            if !tame && r.below(14) == 0 {
                5 + r.below(4) // an earlier result, not a descriptor address
            } else {
                1 + r.below(4)
            }
        };
        for _ in 0..(1 + r.below(6)) {
            let w = match if tame { r.below(9) } else { r.below(10) } {
                0..=3 => {
                    let rd = if r.below(10) == 0 { r.below(5) } else { 5 + r.below(4) };
                    dot4(rd, pick_d(&mut r), pick_d(&mut r))
                }
                4..=6 => madd4(pick_d(&mut r), pick_d(&mut r), pick_d(&mut r)),
                7 | 8 => custom0(0b0000101, 0, 5 + r.below(4), pick_d(&mut r), r.below(32)),
                _ => {
                    // junk custom-0: reserved funct7 and/or non-zero funct3
                    let f3 = if r.below(3) == 0 { 1 + r.below(7) } else { 0 };
                    let f7 = if r.below(2) == 0 { r.below(8) } else { r.below(128) };
                    custom0(f7, f3, r.below(9), r.below(9), r.below(9))
                }
            };
            code.push(w);
        }
        if r.below(20) != 0 {
            code.push(EBREAK);
        }
        let img = img.code(&code);
        let caps = [
            Cap::IoOutBounded,
            Cap::IoOutBounded,
            Cap::IoOutBounded,
            Cap::IoOutBounded,
            Cap::IoOutBounded,
            Cap::IoOutBounded,
            Cap::Compute,
            Cap::None,
        ][r.below(8) as usize];
        let max_cycles = if r.below(8) == 0 { 2 + r.below(10) as u64 } else { 64 };
        let pages = [1u16, 1, 1, 2][r.below(4) as usize];
        v.push(Case {
            name: format!("corpus_gfx_{i:03}"),
            code: img.0,
            caps,
            budget: ResourceBudget::new(max_cycles, 8, pages),
        });
    }
    v
}

// --- oracle runs -----------------------------------------------------------------------

fn state_digest(vm: &BilVm) -> [u8; 32] {
    let mut b = Vec::with_capacity(32 * 4 + 4 + 32);
    for r in vm.x {
        b.extend_from_slice(&r.to_le_bytes());
    }
    b.extend_from_slice(&vm.pc.to_le_bytes());
    b.extend_from_slice(&sha256(&vm.mem));
    sha256(&b)
}

struct Row {
    res: EnclaveResult,
    tag: u8,
    fault: u16,
    state: String,
    x: [u32; 32],
    mem: Vec<u8>,
}

/// Slot run (what the kernel does) + bare run for the end state; also asserts `custom-0` is
/// tariff-independent (tariff 2 gives the identical architectural result).
fn run_row(c: &Case) -> Row {
    let slot = run_v2_with(0, &c.code, c.budget, c.caps)
        .unwrap_or_else(|e| panic!("{}: init {e:?}", c.name));
    let mut vm = BilVm::new_v2(&c.code, 0, c.budget, c.caps).expect("new_v2");
    let res = vm.run();
    assert_eq!(res, slot, "{}: slot vs bare", c.name);
    let state = hex32(&state_digest(&vm)).as_str().to_string();

    let mut vm2 = BilVm::new_v2_tariff2(&c.code, 0, c.budget, c.caps).expect("new_v2_tariff2");
    let res2 = vm2.run();
    assert_eq!(res2.exit, res.exit, "{}: tariff 2 exit", c.name);
    assert_eq!(res2.cycles, res.cycles, "{}: tariff 2 cycles", c.name);
    assert_eq!(
        hex32(&state_digest(&vm2)).as_str(),
        state,
        "{}: tariff 2 end state",
        c.name
    );

    let tag = match res.exit {
        ExitReason::Halt => 0,
        ExitReason::BudgetExceeded => 1,
        ExitReason::Fault(_) => 2,
    };
    Row {
        fault: exit_fault_code(res.exit),
        res,
        tag,
        state,
        x: vm.x,
        mem: vm.mem.clone(),
    }
}

fn mem_word(mem: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(mem[at..at + 4].try_into().unwrap())
}

fn hex(b: &[u8]) -> String {
    let mut s = String::with_capacity(b.len() * 2);
    for x in b {
        write!(s, "{x:02x}").unwrap();
    }
    s
}

fn golden(name: &str, got: &str) {
    let path = golden_dir().join(name);
    if bless() {
        fs::write(&path, format!("{got}\n"))
            .unwrap_or_else(|e| panic!("write {}: {e}", path.display()));
        return;
    }
    let want = fs::read_to_string(&path)
        .unwrap_or_else(|e| {
            panic!("read {}: {e} (run with BILISA_BLESS=1 to generate)", path.display())
        })
        .trim()
        .to_string();
    assert_eq!(got, want, "golden {name}");
}

fn check_or_write(path: PathBuf, want: &[u8]) {
    if bless() {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, want).unwrap_or_else(|e| panic!("write {}: {e}", path.display()));
        return;
    }
    let got = fs::read(&path).unwrap_or_else(|e| {
        panic!("read {}: {e} (run with BILISA_BLESS=1 to generate)", path.display())
    });
    assert!(got == want, "{} differs from the Rust oracle's fixture", path.display());
}

fn want_tag(w: Want) -> (u8, ExitReason) {
    match w {
        Want::Halt => (0, ExitReason::Halt),
        Want::Budget => (1, ExitReason::BudgetExceeded),
        Want::Fault(k) => (2, ExitReason::Fault(k)),
    }
}

/// The oracle must agree with the hand-written expectations (independent of the generator).
#[test]
fn gfx_named_cases_match_independent_expectations() {
    for n in named_cases() {
        let row = run_row(&n.case);
        let name = &n.case.name;
        let (tag, exit) = want_tag(n.want);
        assert_eq!(row.res.exit, exit, "{name}: exit");
        assert_eq!(row.tag, tag, "{name}: tag");
        assert_eq!(row.res.cycles, n.cycles, "{name}: cycles");
        for (reg, val) in &n.x {
            assert_eq!(row.x[*reg], *val, "{name}: x{reg}");
        }
        for (at, val) in &n.mem {
            assert_eq!(mem_word(&row.mem, *at), *val, "{name}: mem[{at:#x}]");
        }
    }
}

fn manifest_and_corpus() -> (String, String, Vec<(String, Vec<u8>)>) {
    let mut manifest = String::from(
        "# name init_caps max_cycles max_out_bytes max_pages exit_tag fault_code cycles state_digest\n\
         # XL_GFX (custom-0) under bilisa/2 tariff_id = 1. Generated by\n\
         # tests/bilisa/test_bilisa_xl_gfx_c.rs (BILISA_BLESS=1). Image: <name>.bin;\n\
         # digests: ../golden/<name>.{code,out,artifact}_digest\n",
    );
    let mut bins = Vec::new();
    for n in named_cases() {
        let c = &n.case;
        let row = run_row(c);
        golden(&format!("{}.code_digest", c.name), hex32(&row.res.code_digest).as_str());
        golden(&format!("{}.out_digest", c.name), hex32(&row.res.out_digest).as_str());
        golden(
            &format!("{}.artifact_digest", c.name),
            hex32(&bilisa_artifact_digest(&row.res)).as_str(),
        );
        writeln!(
            manifest,
            "{} {} {} {} {} {} {} {} {}",
            c.name,
            c.caps.as_u8(),
            c.budget.max_cycles,
            c.budget.max_out_bytes,
            c.budget.max_mem_pages,
            row.tag,
            row.fault,
            row.res.cycles,
            row.state
        )
        .unwrap();
        bins.push((format!("{}.bin", c.name), c.code.clone()));
    }

    let mut corpus = String::from(
        "# caps max_cycles max_out pages exit_tag fault_code cycles artifact_digest state_digest code_hex\n\
         # Deterministic XL_GFX corpus (xorshift64*, see test_bilisa_xl_gfx_c.rs); tariff_id = 1.\n",
    );
    let mut kinds = [0usize; 3];
    let mut faults = std::collections::BTreeSet::new();
    let mut nan_results = 0usize;
    for c in corpus_cases() {
        let row = run_row(&c);
        kinds[row.tag as usize] += 1;
        if row.tag == 2 {
            faults.insert(row.fault);
        }
        if row.x.iter().any(|w| *w == NAN_CANON) {
            nan_results += 1;
        }
        writeln!(
            corpus,
            "{} {} {} {} {} {} {} {} {} {}",
            c.caps.as_u8(),
            c.budget.max_cycles,
            c.budget.max_out_bytes,
            c.budget.max_mem_pages,
            row.tag,
            row.fault,
            row.res.cycles,
            hex32(&bilisa_artifact_digest(&row.res)).as_str(),
            row.state,
            hex(&c.code),
        )
        .unwrap();
    }
    // The corpus must actually exercise the XL_GFX semantics, not just fault on step 1.
    assert!(kinds[0] > 40, "corpus halts: {kinds:?}");
    assert!(kinds[1] > 5, "corpus budget exits: {kinds:?}");
    assert!(kinds[2] > 40, "corpus faults: {kinds:?}");
    assert!(faults.len() >= 3, "corpus fault variety: {faults:?}");
    assert!(nan_results > 5, "corpus canonical-NaN results: {nan_results}");
    (manifest, corpus, bins)
}

#[test]
fn c_lockstep_gfx_fixture_files_match_rust_oracle() {
    let dir = fixtures_dir();
    let (manifest, corpus, bins) = manifest_and_corpus();
    assert_eq!(bins.len(), named_cases().len());
    check_or_write(dir.join("manifest_gfx.txt"), manifest.as_bytes());
    check_or_write(dir.join("corpus_gfx.txt"), corpus.as_bytes());
    for (name, code) in bins {
        check_or_write(dir.join(name), &code);
    }
}
