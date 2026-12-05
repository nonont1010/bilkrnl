//! **DRAFT / UNSEALED** XL on RV64: XL_GFX (`custom-0`, every tariff) and the XL_SYS int8 tile
//! (`custom-2`, `tariff_id = 2`, and the unsealed systolic draft profile `tariff_id = 0xD002`) on
//! `bilisa64/draft`.
//!
//! 1. **Cross-XLEN lockstep.** Every sealed `bilisa/2` XL fixture (34 named + 320 corpus XL_GFX,
//!    4 named + 552 corpus tile, 400 corpus `0xD002` draft) is replayed on `BilVm64` next to the RV32 `BilVm`, one
//!    instruction at a time. After each step the two must agree on the exit / fault, `pc`, cycles,
//!    every arena byte, and `x64[i] == sext32(x32[i])` (an RV32 value in canonical RV64 form).
//!    The first disagreement is classified by the instruction that caused it:
//!    * an XL op (`custom-0` / `custom-2`) ⇒ **test failure**;
//!    * a base RV32I op whose RV64 meaning differs (64-bit compare / shift / no wrap, an RV32
//!      illegal word that is legal on RV64) ⇒ counted as a base-ISA divergence, not an XL bug.
//!
//!    Cases that agree to the end must also agree on `out`, high-water and caps-at-exit.
//! 2. **RV64-only XL edges** with hand-written expectations: 64-bit descriptor operands are not
//!    truncated (`≥ 2^32` ⇒ `MemOob`), 32-bit results are sign-extended, `custom-2` stays illegal
//!    under the flat tariff, the `0xD002` draft ops (`pulse_run`, `atomic_add_c`, `zero_tile`,
//!    `halt_tile`, `sync_tile`) are illegal outside `tariff_id = 0xD002`.
//! 3. Writes `tests/bilisa64/fixtures/xl.txt` (all of the above, RV64 oracle results) for the C
//!    body (`make -C softcpu/qemu test-bilisa64`). `BILISA_BLESS=1` regenerates.

use std::env;
use std::fmt::Write as _;
use std::fs;
use std::path::PathBuf;

use bilkrnl_core::bilisa::bilisa64::{bilisa64_artifact_digest_tariff, state_digest64, BilVm64};
use bilkrnl_core::bilisa::digest::exit_fault_code;
use bilkrnl_core::bilisa::{BilTariff, BilVm};
use bilkrnl_core::budget::ResourceBudget;
use bilkrnl_core::cap::Cap;
use bilkrnl_core::digest::hex32;
use bilkrnl_core::isa::{ExitReason, FaultKind};

fn root() -> PathBuf {
    PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"))
}

fn bless() -> bool {
    env::var("BILISA_BLESS").is_ok()
}

fn hex(b: &[u8]) -> String {
    let mut s = String::with_capacity(b.len() * 2);
    for x in b {
        write!(s, "{x:02x}").unwrap();
    }
    s
}

fn unhex(s: &str) -> Vec<u8> {
    (0..s.len() / 2).map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap()).collect()
}

fn sext32(v: u32) -> u64 {
    v as i32 as i64 as u64
}

#[derive(Clone)]
struct Case {
    name: String,
    tariff: BilTariff,
    caps: Cap,
    budget: ResourceBudget,
    code: Vec<u8>,
}

// --- sealed bilisa/2 XL fixtures -------------------------------------------------------------

fn rv32_cases() -> Vec<Case> {
    let fx = root().join("bilisa").join("fixtures");
    let read = |f: &str| fs::read_to_string(fx.join(f)).unwrap_or_else(|e| panic!("{f}: {e}"));
    let mut v = Vec::new();
    for (file, tariff, tag) in [("manifest_gfx.txt", BilTariff::Flat1, "gfx"), ("manifest_xl.txt", BilTariff::XlPulse, "xl")] {
        // name init_caps max_cycles max_out_bytes max_pages ...; image <name>.bin
        for l in read(file).lines().filter(|l| !l.starts_with('#') && !l.trim().is_empty()) {
            let f: Vec<&str> = l.split_whitespace().collect();
            let code = fs::read(fx.join(format!("{}.bin", f[0]))).expect("bin");
            v.push(Case {
                name: format!("x32_{tag}_{}", f[0]),
                tariff,
                caps: Cap::from_u8(f[1].parse().unwrap()).unwrap(),
                budget: ResourceBudget::new(f[2].parse().unwrap(), f[3].parse().unwrap(), f[4].parse().unwrap()),
                code,
            });
        }
    }
    for (file, tariff, tag) in [
        ("corpus_gfx.txt", BilTariff::Flat1, "gfxc"),
        ("corpus_xl.txt", BilTariff::XlPulse, "xlc"),
        ("corpus_xl_draft.txt", BilTariff::XlDraft, "xldc"),
    ] {
        // caps max_cycles max_out pages ... code_hex
        for (i, l) in read(file).lines().filter(|l| !l.starts_with('#') && !l.trim().is_empty()).enumerate() {
            let f: Vec<&str> = l.split_whitespace().collect();
            v.push(Case {
                name: format!("x32_{tag}_{i:03}"),
                tariff,
                caps: Cap::from_u8(f[0].parse().unwrap()).unwrap(),
                budget: ResourceBudget::new(f[1].parse().unwrap(), f[2].parse().unwrap(), f[3].parse().unwrap()),
                code: unhex(f[f.len() - 1]),
            });
        }
    }
    v
}

fn vm64(c: &Case) -> BilVm64 {
    match c.tariff {
        BilTariff::Flat1 => BilVm64::new(&c.code, 0, c.budget, c.caps),
        BilTariff::XlPulse => BilVm64::new_tariff2(&c.code, 0, c.budget, c.caps),
        BilTariff::XlDraft => BilVm64::new_xl_draft(&c.code, 0, c.budget, c.caps),
    }
    .expect("BilVm64")
}

fn vm32(c: &Case) -> BilVm {
    match c.tariff {
        BilTariff::Flat1 => BilVm::new_v2(&c.code, 0, c.budget, c.caps),
        BilTariff::XlPulse => BilVm::new_v2_tariff2(&c.code, 0, c.budget, c.caps),
        BilTariff::XlDraft => BilVm::new_v2_xl_draft(&c.code, 0, c.budget, c.caps),
    }
    .expect("BilVm")
}

fn is_xl(word: u32) -> bool {
    matches!(word & 0x7f, 0x0b | 0x5b)
}

enum Lock {
    /// Ran to the same exit; `xl` = XL instructions retired or faulted.
    Agree { xl: u32 },
    /// First disagreement at a non-XL instruction (base RV32I vs RV64I semantics).
    BaseDiverge,
}

fn lockstep(c: &Case) -> Lock {
    let (mut a, mut b) = (vm32(c), vm64(c));
    let mut xl = 0;
    loop {
        let pc = a.pc as usize;
        let word = a.mem.get(pc..pc + 4).map_or(0, |w| u32::from_le_bytes(w.try_into().unwrap()));
        let ra = a.step();
        let rb = b.step();
        let same = ra == rb
            && b.pc == a.pc as u64
            && b.account.cycles == a.account.cycles
            && b.mem == a.mem
            && (0..32).all(|i| b.x[i] == sext32(a.x[i]));
        if !same {
            assert!(
                !is_xl(word),
                "{}: XL op {word:#010x} at pc {pc:#x} diverges RV32 {ra:?} vs RV64 {rb:?}",
                c.name
            );
            return Lock::BaseDiverge;
        }
        xl += is_xl(word) as u32;
        if !matches!(ra, Ok(None)) {
            break;
        }
    }
    assert_eq!(b.out, a.out, "{}: out", c.name);
    assert_eq!(b.account.mem_high_water_pages, a.account.mem_high_water_pages, "{}: hw", c.name);
    assert_eq!(b.caps, a.caps, "{}: caps", c.name);
    Lock::Agree { xl }
}

#[test]
fn bilisa64_xl_matches_rv32_bilisa2() {
    let cases = rv32_cases();
    assert_eq!(cases.len(), 34 + 320 + 4 + 552 + 400, "XL fixture count changed");
    let (mut agree, mut base, mut xl_ops, mut agree_xl_cases) = (0, 0, 0u32, 0);
    let mut by_set = std::collections::BTreeMap::<String, (u32, u32)>::new();
    for c in &cases {
        let set = c.name.split('_').nth(1).unwrap().to_string();
        let e = by_set.entry(set).or_default();
        match lockstep(c) {
            Lock::Agree { xl } => {
                agree += 1;
                e.0 += 1;
                xl_ops += xl;
                agree_xl_cases += (xl > 0) as u32;
            }
            Lock::BaseDiverge => {
                base += 1;
                e.1 += 1;
            }
        }
    }
    eprintln!(
        "cross-XLEN XL: {agree} agree ({agree_xl_cases} executing {xl_ops} XL ops), {base} base-ISA \
         divergences; per set (agree, base) {by_set:?}"
    );
    // Every named fixture is a deliberate XL program: all must agree.
    for c in cases.iter().filter(|c| c.name.starts_with("x32_gfx_") || c.name.starts_with("x32_xl_")) {
        assert!(matches!(lockstep(c), Lock::Agree { .. }), "{}: named XL fixture diverges", c.name);
    }
    assert!(agree_xl_cases >= 600, "too few agreeing cases execute XL: {agree_xl_cases}");
    // Measured 2026-12-04: no sealed XL fixture touches an RV32/RV64 base-ISA difference, so every
    // one must agree end to end. A new divergence here needs a look, not a waiver.
    assert_eq!(base, 0, "base-ISA divergences in sealed XL fixtures: {by_set:?}");
}

// --- RV64-only XL edges ------------------------------------------------------------------

fn addi(rd: u32, rs1: u32, imm: i32) -> u32 {
    ((imm as u32 & 0xfff) << 20) | (rs1 << 15) | (rd << 7) | 0x13
}
fn slli(rd: u32, rs1: u32, sh: u32) -> u32 {
    (sh << 20) | (rs1 << 15) | (1 << 12) | (rd << 7) | 0x13
}
fn or(rd: u32, rs1: u32, rs2: u32) -> u32 {
    (rs2 << 20) | (rs1 << 15) | (6 << 12) | (rd << 7) | 0x33
}
fn custom0(f7: u32, rd: u32, rs1: u32, rs2: u32) -> u32 {
    (f7 << 25) | (rs2 << 20) | (rs1 << 15) | (rd << 7) | 0x0b
}
fn custom2(f7: u32, rs1: u32) -> u32 {
    (f7 << 25) | (rs1 << 15) | 0x5b
}
const EBREAK: u32 = 0x0010_0073;
const DOT4: u32 = 1;
const MADD4: u32 = 2;
const PACK: u32 = 5;
const CFG_TILE: u32 = 0x41;

/// Image: code at 0, descriptors at 0x100 / 0x110 / 0x120, lanes at 0x140 / 0x160 / 0x180,
/// tile cfg at 0x200. `x1 = 0x100`, `x2 = 0x110`, `x3 = 0x120`, `x4 = 0x200` set by the prologue.
fn image(prog: &[u32], a: [f32; 4], b: [f32; 4], c: [f32; 4]) -> Vec<u8> {
    let mut m = vec![0u8; 0x220];
    let pro = [addi(1, 0, 0x100), addi(2, 0, 0x110), addi(3, 0, 0x120), addi(4, 0, 0x200)];
    for (i, w) in pro.iter().chain(prog).enumerate() {
        m[4 * i..4 * i + 4].copy_from_slice(&w.to_le_bytes());
    }
    let put = |m: &mut Vec<u8>, at: usize, w: &[u32]| {
        for (i, x) in w.iter().enumerate() {
            m[at + 4 * i..at + 4 * i + 4].copy_from_slice(&x.to_le_bytes());
        }
    };
    for (d, l, v) in [(0x100, 0x140, a), (0x110, 0x160, b), (0x120, 0x180, c)] {
        put(&mut m, d, &[l, 4, 0, 4]);
        put(&mut m, l as usize, &v.map(f32::to_bits));
    }
    // valid 2x2x4 tile cfg (dims, k | accum<<16, operand kind, 0)
    put(&mut m, 0x200, &[2 | (2 << 16), 4 | (32 << 16), 1, 0]);
    m
}

fn edge(name: &str, tariff: BilTariff, code: Vec<u8>) -> Case {
    Case { name: name.into(), tariff, caps: Cap::Compute, budget: ResourceBudget::new(64, 8, 1), code }
}

/// `(case, expected exit, expected x5 if halted)`, expectations written by hand.
fn rv64_edges() -> Vec<(Case, ExitReason, Option<u64>)> {
    let one = [1.0f32; 4];
    let neg = [-1.0, 0.0, 0.0, 0.0];
    let hi = |r: u32| [addi(9, 0, 1), slli(9, 9, 32), or(r, r, 9)]; // r |= 1 << 32
    let mut v = Vec::new();
    // dot4 = -1.0 (0xbf800000): RV64 sign-extends the f32 bits.
    v.push((
        edge("d64x_dot4_sext", BilTariff::Flat1, image(&[custom0(DOT4, 5, 1, 2), EBREAK], neg, one, one)),
        ExitReason::Halt,
        Some(0xffff_ffff_bf80_0000),
    ));
    // dot4 = +4.0 (0x40800000): positive bits, upper half zero.
    v.push((
        edge("d64x_dot4_pos", BilTariff::Flat1, image(&[custom0(DOT4, 5, 1, 2), EBREAK], one, one, one)),
        ExitReason::Halt,
        Some(0x4080_0000),
    ));
    // pack_rgba8 of 1.0 ×4 = 0xffffffff ⇒ all ones after sign extension.
    v.push((
        edge("d64x_pack_sext", BilTariff::Flat1, image(&[custom0(PACK, 5, 1, 0), EBREAK], one, one, one)),
        ExitReason::Halt,
        Some(u64::MAX),
    ));
    // Untruncated operands: low 32 bits are a valid descriptor, bit 32 set ⇒ MemOob.
    let mut p = hi(1).to_vec();
    p.extend([custom0(DOT4, 5, 1, 2), EBREAK]);
    v.push((edge("d64x_dot4_rs1_hi", BilTariff::Flat1, image(&p, one, one, one)), ExitReason::Fault(FaultKind::MemOob), None));
    let mut p = hi(2).to_vec();
    p.extend([custom0(PACK, 5, 2, 0), EBREAK]);
    v.push((edge("d64x_pack_rs1_hi", BilTariff::Flat1, image(&p, one, one, one)), ExitReason::Fault(FaultKind::MemOob), None));
    // madd4 destination register with bit 32: MemOob, and no lane is written (all-or-nothing).
    let mut p = hi(3).to_vec();
    p.extend([custom0(MADD4, 3, 1, 2), EBREAK]);
    v.push((edge("d64x_madd4_rd_hi", BilTariff::Flat1, image(&p, one, one, one)), ExitReason::Fault(FaultKind::MemOob), None));
    // madd4 happy path on RV64 (x3 holds a clean 64-bit address).
    v.push((
        edge("d64x_madd4_ok", BilTariff::Flat1, image(&[custom0(MADD4, 3, 1, 2), addi(5, 0, 7), EBREAK], one, one, one)),
        ExitReason::Halt,
        Some(7),
    ));
    // custom-0 bad funct7 / funct3 ⇒ IllegalInsn(word).
    let bad7 = custom0(3, 5, 1, 2);
    v.push((edge("d64x_gfx_bad_funct7", BilTariff::Flat1, image(&[bad7, EBREAK], one, one, one)), ExitReason::Fault(FaultKind::IllegalInsn(bad7)), None));
    let bad3 = custom0(DOT4, 5, 1, 2) | (1 << 12);
    v.push((edge("d64x_gfx_bad_funct3", BilTariff::Flat1, image(&[bad3, EBREAK], one, one, one)), ExitReason::Fault(FaultKind::IllegalInsn(bad3)), None));
    // custom-2 under the flat tariff is illegal on RV64 (no scalar stub).
    let cfg = custom2(CFG_TILE, 4);
    v.push((edge("d64x_sys_flat_illegal", BilTariff::Flat1, image(&[cfg, EBREAK], one, one, one)), ExitReason::Fault(FaultKind::IllegalInsn(cfg)), None));
    // tariff 2: cfg_tile through a clean register halts; through bit 32 faults MemOob.
    v.push((
        edge("d64x_sys_cfg_ok", BilTariff::XlPulse, image(&[cfg, addi(5, 0, 1), EBREAK], one, one, one)),
        ExitReason::Halt,
        Some(1),
    ));
    let mut p = hi(4).to_vec();
    p.extend([cfg, EBREAK]);
    v.push((edge("d64x_sys_cfg_hi", BilTariff::XlPulse, image(&p, one, one, one)), ExitReason::Fault(FaultKind::MemOob), None));
    // pulse before ingest ⇒ IllegalInsn(word).
    let pulse = custom2(0x44, 0);
    v.push((edge("d64x_sys_pulse_unstaged", BilTariff::XlPulse, image(&[cfg, pulse, EBREAK], one, one, one)), ExitReason::Fault(FaultKind::IllegalInsn(pulse)), None));

    // --- DRAFT `tariff_id = 0xD002` (1x1x1 tile, see `draft_image`) ---
    let (row, col) = (custom2(LOAD_ROW_A, 6), custom2(LOAD_COL_B, 7));
    let (run, atomic) = (custom2(PULSE_RUN, 0), custom2(ATOMIC_ADD_C, 8));
    let sync = custom2(SYNC_TILE, 0);
    // A draft op is illegal under tariff 2 and under the flat tariff on RV64, as on bilisa/2.
    v.push((edge("d64x_draft_sync_t2_illegal", BilTariff::XlPulse, draft_image(&[cfg, sync, EBREAK])), ExitReason::Fault(FaultKind::IllegalInsn(sync)), None));
    v.push((edge("d64x_draft_sync_flat_illegal", BilTariff::Flat1, draft_image(&[sync, EBREAK])), ExitReason::Fault(FaultKind::IllegalInsn(sync)), None));
    // Full epoch: A = 3, B = -5 (0xfb), pulse_run, atomic_add_c onto C = 100 ⇒ 85; `lw` sign-extends.
    v.push((
        edge("d64x_draft_atomic_ok", BilTariff::XlDraft, draft_image(&[cfg, row, col, run, sync, atomic, lw(5, 0, 0x1f0), EBREAK])),
        ExitReason::Halt,
        Some(85),
    ));
    // Twice into the same C: 100 - 15 - 15 = 70 (zero_tile keeps staging, re-run, add again).
    v.push((
        edge(
            "d64x_draft_zero_rerun",
            BilTariff::XlDraft,
            draft_image(&[cfg, row, col, run, atomic, custom2(ZERO_TILE, 0), run, atomic, lw(5, 0, 0x1f0), EBREAK]),
        ),
        ExitReason::Halt,
        Some(70),
    ));
    // atomic_add_c through a descriptor register with bit 32 set ⇒ MemOob, C untouched.
    let mut p = vec![cfg, row, col, run];
    p.extend(hi(8));
    p.extend([atomic, EBREAK]);
    v.push((edge("d64x_draft_atomic_hi", BilTariff::XlDraft, draft_image(&p)), ExitReason::Fault(FaultKind::MemOob), None));
    // halt_tile latches: pulse_run is then illegal until a fresh cfg_tile.
    v.push((
        edge("d64x_draft_halted_run", BilTariff::XlDraft, draft_image(&[cfg, row, col, custom2(HALT_TILE, 0), run, EBREAK])),
        ExitReason::Fault(FaultKind::IllegalInsn(run)),
        None,
    ));
    v.push((
        edge(
            "d64x_draft_halt_recfg",
            BilTariff::XlDraft,
            draft_image(&[cfg, custom2(HALT_TILE, 0), cfg, row, col, run, atomic, lw(5, 0, 0x1f0), EBREAK]),
        ),
        ExitReason::Halt,
        Some(85),
    ));
    v
}

const LOAD_ROW_A: u32 = 0x42;
const LOAD_COL_B: u32 = 0x43;
const SYNC_TILE: u32 = 0x47;
const ZERO_TILE: u32 = 0x48;
const HALT_TILE: u32 = 0x49;
const ATOMIC_ADD_C: u32 = 0x4a;
const PULSE_RUN: u32 = 0x4b;

fn lw(rd: u32, rs1: u32, imm: i32) -> u32 {
    (((imm as u32) & 0xfff) << 20) | (rs1 << 15) | (2 << 12) | (rd << 7) | 0x03
}

/// 1x1x1 draft tile: cfg at 0x200 (`x4`), A desc at 0x1c0 (`x6`, byte 3 at 0x1e0), B desc at
/// 0x1d0 (`x7`, byte -5 at 0x1e8), C desc at 0x1b0 (`x8`, word 100 at 0x1f0).
fn draft_image(prog: &[u32]) -> Vec<u8> {
    let mut m = vec![0u8; 0x220];
    let pro = [addi(4, 0, 0x200), addi(6, 0, 0x1c0), addi(7, 0, 0x1d0), addi(8, 0, 0x1b0)];
    for (i, w) in pro.iter().chain(prog).enumerate() {
        m[4 * i..4 * i + 4].copy_from_slice(&w.to_le_bytes());
    }
    let put = |m: &mut Vec<u8>, at: usize, w: &[u32]| {
        for (i, x) in w.iter().enumerate() {
            m[at + 4 * i..at + 4 * i + 4].copy_from_slice(&x.to_le_bytes());
        }
    };
    put(&mut m, 0x200, &[1 | (1 << 16), 1 | (32 << 16), 1, 0]);
    put(&mut m, 0x1c0, &[0x1e0, 1, 0, 1]);
    put(&mut m, 0x1d0, &[0x1e8, 1, 0, 1]);
    put(&mut m, 0x1b0, &[0x1f0, 1, 0, 4]);
    m[0x1e0] = 3;
    m[0x1e8] = (-5i8) as u8;
    put(&mut m, 0x1f0, &[100]);
    m
}

#[test]
fn bilisa64_xl_rv64_edges() {
    for (c, exit, x5) in rv64_edges() {
        let mut vm = vm64(&c);
        let before = vm.mem.clone();
        let r = vm.run();
        assert_eq!(r.exit, exit, "{}", c.name);
        if let Some(x5) = x5 {
            assert_eq!(vm.x[5], x5, "{}: x5", c.name);
        }
        if c.name == "d64x_madd4_rd_hi" {
            assert_eq!(vm.mem[0x180..0x190], before[0x180..0x190], "madd4: no partial store");
        }
        if c.name == "d64x_draft_atomic_hi" {
            assert_eq!(vm.mem[0x1f0..0x1f4], before[0x1f0..0x1f4], "atomic_add_c: C untouched");
        }
        if c.name == "d64x_draft_atomic_ok" {
            // 4 prologue + 8 base (cfg..EBREAK) + ingest 1 + 1 + pulse_run 1·(1+1)−1 + atomic 2·1.
            assert_eq!(vm.account.cycles, 4 + 8 + 1 + 1 + 1 + 2, "draft cycle tariff");
        }
        if c.name == "d64x_madd4_ok" {
            let lane = f32::from_le_bytes(vm.mem[0x180..0x184].try_into().unwrap());
            assert_eq!(lane, 2.0, "madd4 1*1+1");
        }
    }
}

// --- C lockstep fixture ---------------------------------------------------------------------

fn row(c: &Case) -> String {
    let mut vm = vm64(c);
    let r = vm.run();
    let tag = match r.exit {
        ExitReason::Halt => 0u8,
        ExitReason::BudgetExceeded => 1,
        ExitReason::Fault(_) => 2,
    };
    format!(
        "{} {} {} {} {} {} {} {} {} {} {} {} {} {}",
        c.name,
        c.tariff.id(),
        c.caps.as_u8(),
        c.budget.max_cycles,
        c.budget.max_out_bytes,
        c.budget.max_mem_pages,
        tag,
        exit_fault_code(r.exit),
        r.cycles,
        r.mem_high_water,
        r.caps_at_exit.as_u8(),
        hex32(&bilisa64_artifact_digest_tariff(&r, c.tariff)).as_str(),
        hex32(&state_digest64(&vm)).as_str(),
        hex(&c.code),
    )
}

#[test]
fn bilisa64_xl_c_fixture_matches_rust_oracle() {
    let mut s = String::from(
        "# DRAFT bilisa64/draft XL (custom-0 XL_GFX, custom-2 int8 tile under tariff_id 2 / 0xD002); unsealed.\n\
         # Generated by tests/bilisa/test_bilisa64_xl.rs (BILISA_BLESS=1). x32_* = sealed bilisa/2 XL\n\
         # fixtures replayed on RV64; d64x_* = RV64-only edges. All start at entry 0.\n\
         # name tariff_id caps max_cycles max_out pages exit_tag fault_code cycles mem_hw caps_exit artifact_digest state_digest code_hex\n",
    );
    for (c, _, _) in rv64_edges() {
        writeln!(s, "{}", row(&c)).unwrap();
    }
    for c in rv32_cases() {
        writeln!(s, "{}", row(&c)).unwrap();
    }
    let path = root().join("bilisa64").join("fixtures").join("xl.txt");
    if bless() {
        fs::write(&path, &s).unwrap();
        return;
    }
    let have = fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("read {} ({e}); BILISA_BLESS=1 to generate", path.display()));
    assert_eq!(have, s, "{} is stale; BILISA_BLESS=1 to regenerate", path.display());
}
