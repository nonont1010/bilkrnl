//! 3A M2 lockstep corpus for the C second body (`softcpu/qemu/bil_bilisa.c`).
//!
//! The Rust oracle is the source of truth. This test:
//! 1. builds every `bilisa/2` case the C body must reproduce — the 7 ported workloads (pass +
//!    fail twins), the 6 M1 exit-path fixtures, and a deterministic random RV32I/custom-3
//!    corpus;
//! 2. runs each through the Rust `BilIsaEnclaveSlot` path and checks it against the frozen
//!    `tests/bilisa/golden/v2_*` digests (named cases) / the pinned corpus digests;
//! 3. checks the committed files under `tests/bilisa/fixtures/` (image bytes + manifest) are
//!    exactly what step 1 generates — so `make -C softcpu/qemu test-bilisa` feeds the C body
//!    the same bytes the oracle ran.
//!
//! `BILISA_BLESS=1 cargo test -p bilkrnl-tests --test test_bilisa_c_fixtures` rewrites the
//! fixture files (never the goldens: those belong to `test_bilisa2_workloads`).

use std::env;
use std::fmt::Write as _;
use std::fs;
use std::path::PathBuf;

use bilkrnl_core::bilisa::digest::bilisa_artifact_digest;
use bilkrnl_core::bilisa::workloads::{run_v2_with, v2_budget, Asm, V2_WORKLOADS};
use bilkrnl_core::bilisa::BilVm;
use bilkrnl_core::digest::sha256;
use bilkrnl_core::budget::ResourceBudget;
use bilkrnl_core::cap::Cap;
use bilkrnl_core::digest::hex32;
use bilkrnl_core::isa::{EnclaveResult, ExitReason};

struct Case {
    name: String,
    code: Vec<u8>,
    caps: Cap,
    budget: ResourceBudget,
}

fn bilisa_dir() -> PathBuf {
    PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR")).join("bilisa")
}

fn bless() -> bool {
    env::var("BILISA_BLESS").is_ok()
}

/// Run through the typed slot lifecycle (what the kernel does) and return the result.
fn run(c: &Case) -> EnclaveResult {
    run_v2_with(0, &c.code, c.budget, c.caps).unwrap_or_else(|e| panic!("{}: init {e:?}", c.name))
}

/// `SHA-256( x[0..32] u32 LE ‖ pc u32 LE ‖ SHA-256(mem) )` — the C twin is
/// `bil_bilisa_state_digest`. Full architectural end-state (pre-dispose).
fn state_digest(vm: &BilVm) -> [u8; 32] {
    let mut b = Vec::with_capacity(32 * 4 + 4 + 32);
    for r in vm.x {
        b.extend_from_slice(&r.to_le_bytes());
    }
    b.extend_from_slice(&vm.pc.to_le_bytes());
    b.extend_from_slice(&sha256(&vm.mem));
    sha256(&b)
}

/// Bare (non-slot) run for the end-state; also asserts it matches the slot result exactly.
fn run_state(c: &Case, slot_result: &EnclaveResult) -> String {
    let mut vm = BilVm::new_v2(&c.code, 0, c.budget, c.caps).expect("new_v2");
    let res = vm.run();
    assert_eq!(&res, slot_result, "{}: slot vs bare result", c.name);
    hex32(&state_digest(&vm)).as_str().to_string()
}

/// (exit_tag, fault_code) as bound by BKART2.
fn exit_codes(res: &EnclaveResult) -> (u8, u16) {
    use bilkrnl_core::bilisa::digest::exit_fault_code;
    let tag = match res.exit {
        ExitReason::Halt => 0,
        ExitReason::BudgetExceeded => 1,
        ExitReason::Fault(_) => 2,
    };
    (tag, exit_fault_code(res.exit))
}

// --- named cases -----------------------------------------------------------------------

fn asm_case(name: &str, caps: Cap, budget: ResourceBudget, build: impl FnOnce(&mut Asm)) -> Case {
    let mut a = Asm::new();
    build(&mut a);
    Case {
        name: format!("v2_fixture_{name}"),
        code: a.finish(),
        caps,
        budget,
    }
}

fn named_cases() -> Vec<Case> {
    let mut v = Vec::new();
    for w in V2_WORKLOADS {
        for (twin, f) in [("pass", w.pass), ("fail", w.fail)] {
            v.push(Case {
                name: format!("v2_{}_{twin}", w.name),
                code: f().1,
                caps: Cap::IoOutBounded,
                budget: v2_budget(),
            });
        }
    }
    v.push(asm_case(
        "budget_exceeded",
        Cap::IoOutBounded,
        ResourceBudget::new(16, 8, 1),
        |a| {
            let l = a.label();
            a.bind(l);
            a.j(l);
        },
    ));
    v.push(asm_case("ecall", Cap::Compute, v2_budget(), |a| {
        a.addi(1, 0, 7);
        a.ecall();
    }));
    v.push(asm_case("illegal_custom3", Cap::Compute, v2_budget(), |a| {
        a.raw((4u32 << 25) | 0x7b);
        a.ebreak();
    }));
    v.push(asm_case("missing_cap", Cap::IoOutBounded, v2_budget(), |a| {
        a.weaken(Cap::Compute);
        a.addi(5, 0, 0x41);
        a.out(5);
        a.ebreak();
    }));
    v.push(asm_case(
        "out_overflow",
        Cap::IoOutBounded,
        ResourceBudget::new(64, 2, 1),
        |a| {
            for _ in 0..3 {
                a.out(0);
            }
            a.ebreak();
        },
    ));
    v.push(asm_case("out_buf_oob", Cap::IoOutBounded, v2_budget(), |a| {
        a.addi(1, 0, 2047);
        a.addi(1, 1, 2047);
        a.addi(2, 0, 4);
        a.out_buf(1, 2);
        a.ebreak();
    }));
    v
}

fn multipage_cases() -> Vec<Case> {
    vec![
        asm_case(
            "multipage_ok",
            Cap::Compute,
            ResourceBudget::new(64, 8, 2),
            |a| {
                a.lui(6, 1);
                a.addi(7, 0, 0x42);
                a.sb(7, 6, 0);
                a.ebreak();
            },
        ),
        asm_case("multipage_oob", Cap::Compute, v2_budget(), |a| {
            a.lui(6, 1);
            a.addi(7, 0, 0x42);
            a.sb(7, 6, 0);
            a.ebreak();
        }),
    ]
}

fn manifest_multipage() -> (String, Vec<(String, Vec<u8>)>) {
    let mut manifest = String::from(
        "# name init_caps max_cycles max_out_bytes max_pages exit_tag fault_code cycles state_digest\n\
         # Multi-page budget lockstep (M2 gap); generated by test_bilisa_c_fixtures (BILISA_BLESS=1).\n",
    );
    let mut bins = Vec::new();
    for c in multipage_cases() {
        let res = run(&c);
        assert_eq!(
            hex32(&res.code_digest).as_str(),
            read_golden(&c.name, "code_digest"),
            "{}",
            c.name
        );
        assert_eq!(
            hex32(&res.out_digest).as_str(),
            read_golden(&c.name, "out_digest"),
            "{}",
            c.name
        );
        assert_eq!(
            hex32(&bilisa_artifact_digest(&res)).as_str(),
            read_golden(&c.name, "artifact_digest"),
            "{}",
            c.name
        );
        let (tag, fault) = exit_codes(&res);
        let state = run_state(&c, &res);
        writeln!(
            manifest,
            "{} {} {} {} {} {} {} {} {}",
            c.name,
            caps_code(c.caps),
            c.budget.max_cycles,
            c.budget.max_out_bytes,
            c.budget.max_mem_pages,
            tag,
            fault,
            res.cycles,
            state
        )
        .unwrap();
        bins.push((format!("{}.bin", c.name), c.code));
    }
    (manifest, bins)
}

fn read_golden(name: &str, field: &str) -> String {
    let p = bilisa_dir().join("golden").join(format!("{name}.{field}"));
    fs::read_to_string(&p)
        .unwrap_or_else(|e| panic!("read {}: {e}", p.display()))
        .trim()
        .to_string()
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
    fn reg(&mut self) -> u32 {
        self.below(9) // x0..x8
    }
    fn simm(&mut self, bits: u32) -> i32 {
        let span = 1i32 << bits;
        self.below(span as u32) as i32 - span / 2
    }
}

fn enc_i(op: u32, f3: u32, rd: u32, rs1: u32, imm: i32) -> u32 {
    ((imm as u32 & 0xfff) << 20) | (rs1 << 15) | (f3 << 12) | (rd << 7) | op
}
fn enc_r(f7: u32, f3: u32, rd: u32, rs1: u32, rs2: u32) -> u32 {
    (f7 << 25) | (rs2 << 20) | (rs1 << 15) | (f3 << 12) | (rd << 7) | 0x33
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

/// One pseudo-random instruction word. Never custom-0 / custom-2 (XL ops are not ported to C).
fn rand_word(r: &mut Rng) -> u32 {
    let (rd, rs1, rs2) = (r.reg(), r.reg(), r.reg());
    match r.below(100) {
        0..=17 => enc_i(0x13, [0, 2, 3, 4, 6, 7][r.below(6) as usize], rd, rs1, r.simm(8)),
        18..=22 => {
            // shift-immediate, occasionally with a bad funct7 / shamt
            let f3 = if r.below(2) == 0 { 1 } else { 5 };
            let top = [0x000, 0x400, 0x200, 0x020][r.below(4) as usize];
            enc_i(0x13, f3, rd, rs1, top | r.below(32) as i32)
        }
        23..=40 => enc_r(
            [0x00, 0x00, 0x00, 0x20, 0x01, 0x40][r.below(6) as usize],
            r.below(8),
            rd,
            rs1,
            rs2,
        ),
        41..=46 => (r.below(0x100000) << 12) | (rd << 7) | if r.below(2) == 0 { 0x37 } else { 0x17 },
        47..=56 => enc_i(0x03, r.below(8), rd, rs1, r.simm(9)),
        57..=64 => enc_s(r.below(4), rs1, rs2, r.simm(9)),
        65..=71 => enc_b(r.below(8), rs1, rs2, r.simm(5) & !1),
        72..=74 => {
            // jal rd, small offset (may misalign via odd multiples of 2)
            let off = r.simm(5) & !1;
            let i = off as u32;
            (((i >> 20) & 1) << 31)
                | (((i >> 1) & 0x3ff) << 21)
                | (((i >> 11) & 1) << 20)
                | (((i >> 12) & 0xff) << 12)
                | (rd << 7)
                | 0x6f
        }
        75..=76 => enc_i(0x67, r.below(2), rd, rs1, r.simm(5)),
        77..=80 => {
            // custom-3 Crucible control, sometimes malformed
            let mut w = match r.below(3) {
                0 => (1 << 25) | (r.below(4) << 20) | 0x7b, // weaken <cap 0..3>
                1 => (2 << 25) | (rs1 << 15) | 0x7b,        // out
                _ => (3 << 25) | (rs2 << 20) | (rs1 << 15) | 0x7b, // out_buf
            };
            match r.below(8) {
                0 => w |= 1 << 7,
                1 => w |= 1 << 12,
                2 => w = (r.below(8) << 25) | (w & 0x01ff_ffff),
                _ => {}
            }
            w
        }
        81..=84 => [0x0000_0073, 0x0010_0073, 0x0020_0073, 0x0000_00f3, 0x0000_8073]
            [r.below(5) as usize],
        85..=87 => [0x0ff0_000f, 0x0000_100f, 0x0100_000f, 0x8330_000f][r.below(4) as usize],
        88..=89 => (r.below(1 << 7) << 25) | 0x2b, // custom-1 (always illegal)
        _ => loop {
            let w = r.next();
            if !matches!(w & 0x7f, 0x0b | 0x5b) {
                break w;
            }
        },
    }
}

/// A "tame" instruction: valid encodings that only write x5..x8 (x1..x4 stay in-arena base
/// addresses), so many programs run to `EBREAK` / budget instead of faulting on step 1.
fn tame_word(r: &mut Rng) -> u32 {
    let rd = 5 + r.below(4);
    let (rs1, rs2) = (r.below(9), r.below(9));
    let base = 1 + r.below(4);
    match r.below(15) {
        0..=2 => enc_i(0x13, [0, 4, 6, 7, 2, 3][r.below(6) as usize], rd, rs1, r.simm(8)),
        3..=5 => {
            const OPS: [(u32, u32); 10] = [
                (0x00, 0), (0x20, 0), (0x00, 1), (0x00, 2), (0x00, 3),
                (0x00, 4), (0x00, 5), (0x20, 5), (0x00, 6), (0x00, 7),
            ];
            let (f7, f3) = OPS[r.below(10) as usize];
            enc_r(f7, f3, rd, rs1, rs2)
        }
        6 => (r.below(0x100000) << 12) | (rd << 7) | 0x37,
        7 => enc_i(0x03, [0, 1, 2, 4, 5][r.below(5) as usize], rd, base, r.simm(5)),
        8 => enc_s(r.below(3), base, rs2, r.simm(5)),
        9 => (2 << 25) | (rs1 << 15) | 0x7b, // out
        10 => (3 << 25) | (3 << 20) | (2 << 15) | 0x7b, // out_buf (x2 = ptr, x3 = len 0..9)
        11 => enc_b([0, 1, 4, 5, 6, 7][r.below(6) as usize], rs1, rs2, 8), // forward skip
        12 => {
            // valid shift-immediate with any shamt (exposes high bits / sign extension)
            let (f3, top) = [(1, 0x000), (5, 0x000), (5, 0x400)][r.below(3) as usize];
            enc_i(0x13, f3, rd, rs1, top | r.below(32) as i32)
        }
        // jalr x0, imm(x0): absolute target, low bit sometimes set (cleared by JALR)
        13 if r.below(4) == 0 => enc_i(0x67, 0, 0, 0, (4 * r.below(24)) as i32 + r.below(2) as i32),
        13 => enc_i(0x13, 0, rd, rs1, r.simm(8)),
        _ => enc_i(0x03, r.below(2), rd, base, r.simm(5)), // lb / lh, signed offsets
    }
}

const CORPUS_N: u32 = 256;

fn corpus_cases() -> Vec<(Case, u64)> {
    let mut r = Rng(0x9e37_79b9_7f4a_7c15);
    let mut v = Vec::new();
    for i in 0..CORPUS_N {
        let tame = r.below(10) < 7;
        let mut a = Asm::new();
        // Prelude: seed a few registers with in-arena addresses / small lengths so loads, stores
        // and out_buf are not always out of bounds.
        a.addi(1, 0, 0x80 + (r.below(8) * 4) as i32);
        a.addi(2, 0, 0x100 + r.below(0x40) as i32);
        a.addi(3, 0, r.below(if tame { 4 } else { 10 }) as i32);
        a.addi(4, 0, 0x7f0 + r.below(0x20) as i32);
        for reg in 5..=8 {
            // full-width register values (negative numbers, large shift amounts)
            a.raw((r.below(0x100000) << 12) | (reg << 7) | 0x37);
            a.addi(reg, reg, r.simm(12));
        }
        for _ in 0..(8 + r.below(14)) {
            let w = if tame { tame_word(&mut r) } else { rand_word(&mut r) };
            a.raw(w);
            if tame && r.below(6) == 0 {
                // store a full-width register, reload part of it (lb/lh/lbu/lhu sign rules)
                let (base, off) = (1 + r.below(4), r.simm(4) & !3);
                let src = 5 + r.below(4);
                a.raw(enc_s(2, base, src, off));
                let f3 = [0, 1, 4, 5][r.below(4) as usize];
                a.raw(enc_i(0x03, f3, 5 + r.below(4), base, off + r.below(4) as i32));
            }
        }
        if tame {
            // Mostly EBREAK; sometimes spin forever (`jal x0, 0`) to hit BudgetExceeded.
            if r.below(10) == 0 {
                a.raw(0x0000_006f);
            } else {
                a.ebreak();
            }
        } else if r.below(10) < 7 {
            a.ebreak();
        }
        let caps = if tame {
            [Cap::IoOutBounded, Cap::IoOutBounded, Cap::IoOutBounded, Cap::IoOutBounded, Cap::IoOutBounded, Cap::IoOutBounded, Cap::Compute, Cap::None][r.below(8) as usize]
        } else {
            [Cap::None, Cap::Compute, Cap::IoOutBounded, Cap::IoOutBounded][r.below(4) as usize]
        };
        let max_out = if tame { [8u32, 8, 8, 2][r.below(4) as usize] } else { [0u32, 2, 8, 8][r.below(4) as usize] };
        let max_cycles = [24u64, 64, 64][r.below(3) as usize];
        v.push((
            Case {
                name: format!("corpus_{i:03}"),
                code: a.finish(),
                caps,
                budget: ResourceBudget::new(max_cycles, max_out, 1),
            },
            0,
        ));
    }
    v
}

fn hex(b: &[u8]) -> String {
    let mut s = String::with_capacity(b.len() * 2);
    for x in b {
        write!(s, "{x:02x}").unwrap();
    }
    s
}

fn caps_code(c: Cap) -> u8 {
    c.as_u8()
}

fn manifest_and_corpus() -> (String, String, Vec<(String, Vec<u8>)>) {
    let mut manifest = String::from(
        "# name init_caps max_cycles max_out_bytes max_pages exit_tag fault_code cycles state_digest\n\
         # Generated by tests/bilisa/test_bilisa_c_fixtures.rs (BILISA_BLESS=1). Image: <name>.bin;\n\
         # digests: ../golden/<name>.{code,out,artifact}_digest\n",
    );
    let mut bins = Vec::new();
    for c in named_cases() {
        let res = run(&c);
        let (tag, fault) = exit_codes(&res);
        // The Rust oracle must reproduce the frozen goldens for these exact bytes.
        assert_eq!(hex32(&res.code_digest).as_str(), read_golden(&c.name, "code_digest"), "{}", c.name);
        assert_eq!(hex32(&res.out_digest).as_str(), read_golden(&c.name, "out_digest"), "{}", c.name);
        assert_eq!(
            hex32(&bilisa_artifact_digest(&res)).as_str(),
            read_golden(&c.name, "artifact_digest"),
            "{}",
            c.name
        );
        let state = run_state(&c, &res);
        writeln!(
            manifest,
            "{} {} {} {} {} {} {} {} {}",
            c.name,
            caps_code(c.caps),
            c.budget.max_cycles,
            c.budget.max_out_bytes,
            c.budget.max_mem_pages,
            tag,
            fault,
            res.cycles,
            state
        )
        .unwrap();
        bins.push((format!("{}.bin", c.name), c.code));
    }

    let mut corpus = String::from(
        "# caps max_cycles max_out pages exit_tag fault_code cycles artifact_digest state_digest code_hex\n\
         # Deterministic random RV32I + custom-3 corpus (xorshift64*, see test_bilisa_c_fixtures.rs).\n",
    );
    let mut kinds = [0usize; 3];
    let mut faults = std::collections::BTreeSet::new();
    for (c, _) in corpus_cases() {
        let res = run(&c);
        let (tag, fault) = exit_codes(&res);
        kinds[tag as usize] += 1;
        if tag == 2 {
            faults.insert(fault);
        }
        let state = run_state(&c, &res);
        writeln!(
            corpus,
            "{} {} {} {} {} {} {} {} {} {}",
            caps_code(c.caps),
            c.budget.max_cycles,
            c.budget.max_out_bytes,
            c.budget.max_mem_pages,
            tag,
            fault,
            res.cycles,
            hex32(&bilisa_artifact_digest(&res)).as_str(),
            state,
            hex(&c.code),
        )
        .unwrap();
    }
    // Corpus must actually exercise Halt, BudgetExceeded and many fault kinds.
    assert!(kinds[0] > 20, "corpus halts: {kinds:?}");
    assert!(kinds[1] > 5, "corpus budget exits: {kinds:?}");
    assert!(kinds[2] > 50, "corpus faults: {kinds:?}");
    assert!(faults.len() >= 5, "corpus fault variety: {}", faults.len());
    (manifest, corpus, bins)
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

#[test]
fn c_lockstep_fixture_files_match_rust_oracle() {
    let dir = bilisa_dir().join("fixtures");
    let (manifest, corpus, bins) = manifest_and_corpus();
    assert_eq!(bins.len(), 20, "14 workload twins + 6 exit-path fixtures");
    check_or_write(dir.join("manifest.txt"), manifest.as_bytes());
    check_or_write(dir.join("corpus.txt"), corpus.as_bytes());
    for (name, code) in bins {
        check_or_write(dir.join(name), &code);
    }
}

#[test]
fn c_lockstep_multipage_fixture_files_match_rust_oracle() {
    let dir = bilisa_dir().join("fixtures");
    let (manifest, bins) = manifest_multipage();
    assert_eq!(bins.len(), 2, "multipage ok/oob");
    check_or_write(dir.join("manifest_multipage.txt"), manifest.as_bytes());
    for (name, code) in bins {
        check_or_write(dir.join(name), &code);
    }
}
