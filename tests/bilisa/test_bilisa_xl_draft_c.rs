//! **DRAFT / UNSEALED** lockstep corpus for the XL_SYS draft systolic encodings
//! (`BilTariff::XlDraft`, `tariff_id = 0xD002`; `docs/isa/xl-sys.md` "DRAFT").
//!
//! Rust oracle: `bilisa/xl_sys/draft.rs`. C twin: `softcpu/qemu/bil_bilisa.c`
//! (`BILISA_TARIFF_XL_DRAFT`), replayed by `make -C softcpu/qemu test-bilisa`. There are no sealed
//! goldens here: the draft ids/costs/fixtures may change without a version bump, and nothing
//! about sealed `tariff_id = 2`, `v2_*` goldens or SoftISA is touched.
//!
//! The corpus is a deterministic set of randomly planned tile epochs over the draft ops
//! (`sync_tile`, `zero_tile`, `halt_tile`, `atomic_add_c`, `pulse_run`) plus mutations (deleted /
//! duplicated / swapped ops, corrupted cfg & descriptors) and budget sweeps through every
//! surcharge boundary. Un-mutated "clean" epochs are additionally checked against an independent
//! host int8 matmul read back from guest RAM.
//!
//! `BILISA_BLESS=1 cargo test -p bilkrnl-tests --test test_bilisa_xl_draft_c` rewrites the file.

use std::env;
use std::fmt::Write as _;
use std::fs;
use std::path::PathBuf;

use bilkrnl_core::bilisa::digest::{bilisa_artifact_digest_tariff, exit_fault_code};
use bilkrnl_core::bilisa::{BilTariff, BilVm};
use bilkrnl_core::budget::ResourceBudget;
use bilkrnl_core::cap::Cap;
use bilkrnl_core::digest::{hex32, sha256};
use bilkrnl_core::isa::ExitReason;

// funct7 of the custom-2 ops (docs/isa/xl-sys.md).
const CFG: u32 = 0x41;
const LOAD_ROW: u32 = 0x42;
const LOAD_COL: u32 = 0x43;
const PULSE: u32 = 0x44;
const DRAIN: u32 = 0x45;
const STORE: u32 = 0x46;
const SYNC: u32 = 0x47;
const ZERO: u32 = 0x48;
const HALT: u32 = 0x49;
const ATOMIC: u32 = 0x4a;
const RUN: u32 = 0x4b;

const EBREAK: u32 = 0x0010_0073;

// Guest layout (2 pages): code 0..0x800, cfg, descriptors, A rows, B cols, C.
const CFG_AT: u32 = 0x800;
const DESC_AT: u32 = 0x810;
const A_AT: u32 = 0xb00;
const B_AT: u32 = 0xf00;
const C_AT: u32 = 0x1300;
const MEM_PAGES: u16 = 2;
const MEM_LEN: usize = 0x2000;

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
    fn chance(&mut self, one_in: u32) -> bool {
        self.below(one_in) == 0
    }
}

fn op(f7: u32, rs1: u32) -> u32 {
    (f7 << 25) | (rs1 << 15) | 0x5b
}
/// `lui rd, hi; addi rd, rd, lo` (hi rounded for the sign-extended low 12 bits).
fn li(rd: u32, imm: u32) -> [u32; 2] {
    [((imm >> 12) + ((imm >> 11) & 1)) << 12 | (rd << 7) | 0x37, addi_rs(rd, rd, imm)]
}
fn addi_rs(rd: u32, rs1: u32, imm: u32) -> u32 {
    ((imm & 0xfff) << 20) | (rs1 << 15) | (rd << 7) | 0x13
}

struct Case {
    code: Vec<u8>,
    caps: Cap,
    budget: ResourceBudget,
    /// Expected C (row-major) when this is an un-mutated epoch that must Halt cleanly.
    clean_expect: Option<Vec<i32>>,
}

fn host_matmul(m: usize, n: usize, k: usize, a: &[i8], b: &[i8]) -> Vec<i32> {
    let mut c = vec![0i32; m * n];
    for mi in 0..m {
        for ni in 0..n {
            c[mi * n + ni] = (0..k).map(|ki| a[mi * k + ki] as i32 * b[ni * k + ki] as i32).sum();
        }
    }
    c
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Step {
    Cfg,
    Row(u32),
    Col(u32),
    Pulse,
    Run,
    Zero,
    Sync,
    Halt,
    Store,
    Atomic,
    Drain,
}

fn step_word(s: Step, m: u32, n: u32) -> Vec<u32> {
    let desc = |i: u32| DESC_AT + 16 * i;
    match s {
        Step::Cfg => vec![op(CFG, 1)],
        Step::Row(i) => { let [a, b] = li(2, desc(i)); vec![a, b, op(LOAD_ROW, 2)] },
        Step::Col(i) => { let [a, b] = li(2, desc(m + i)); vec![a, b, op(LOAD_COL, 2)] },
        Step::Pulse => vec![op(PULSE, 0)],
        Step::Run => vec![op(RUN, 0)],
        Step::Zero => vec![op(ZERO, 0)],
        Step::Sync => vec![op(SYNC, 0)],
        Step::Halt => vec![op(HALT, 0)],
        Step::Store => { let [a, b] = li(3, desc(m + n)); vec![a, b, op(STORE, 3)] },
        Step::Atomic => { let [a, b] = li(3, desc(m + n)); vec![a, b, op(ATOMIC, 3)] },
        Step::Drain => vec![op(DRAIN, 0)],
    }
}

fn put32(mem: &mut [u8], at: u32, v: u32) {
    mem[at as usize..at as usize + 4].copy_from_slice(&v.to_le_bytes());
}

fn rand_i8(r: &mut Rng) -> i8 {
    match r.below(8) {
        0 => -128,
        1 => 127,
        2 => 0,
        _ => r.next() as u8 as i8,
    }
}

/// One planned epoch (possibly mutated). `budget_tweak` picks a cycle ceiling relative to the
/// un-limited run.
fn plan_case(r: &mut Rng, force_clean: bool) -> Case {
    let big = r.chance(10);
    let (m, n, k) = if big {
        (1 + r.below(16), 1 + r.below(16), 1 + r.below(64))
    } else {
        (1 + r.below(6), 1 + r.below(6), 1 + r.below(12))
    };
    let (mu, nu, ku) = (m as usize, n as usize, k as usize);

    // data
    let a: Vec<i8> = (0..mu * ku).map(|_| rand_i8(r)).collect();
    let b: Vec<i8> = (0..nu * ku).map(|_| rand_i8(r)).collect();
    let c_init: Vec<i32> = (0..mu * nu).map(|_| if r.chance(3) { 0 } else { r.next() as i32 }).collect();

    // plan
    let mut plan = vec![Step::Cfg];
    // Random interleaving of ingests; rows (and cols) keep their relative order because the slot
    // index advances per ingest, not per descriptor.
    let (mut ri, mut ci) = (0, 0);
    let mut loads: Vec<Step> = Vec::new();
    while ri < m || ci < n {
        if ci >= n || (ri < m && r.chance(2)) {
            loads.push(Step::Row(ri));
            ri += 1;
        } else {
            loads.push(Step::Col(ci));
            ci += 1;
        }
    }
    plan.extend(loads);
    let mut clean = true;
    if r.chance(4) {
        plan.push(Step::Sync);
    }
    // pulse phase
    let split = if r.chance(3) { r.below(k) } else { 0 };
    let manual = if ku <= 8 && r.chance(2) { ku } else { split as usize };
    for _ in 0..manual.min(ku) {
        plan.push(Step::Pulse);
    }
    if manual < ku {
        plan.push(Step::Run);
    }
    if r.chance(4) {
        // zero + redo (staging is retained, result must be identical)
        plan.push(Step::Zero);
        if ku <= 8 && r.chance(2) {
            plan.extend(std::iter::repeat(Step::Pulse).take(ku));
        } else {
            plan.push(Step::Run);
        }
    }
    if r.chance(4) {
        plan.push(Step::Sync);
    }
    let atomic = r.chance(2);
    plan.push(if atomic { Step::Atomic } else { Step::Store });
    if !atomic && r.chance(3) {
        plan.push(Step::Atomic); // C = A·B, then C = 2·A·B
    }
    let double = !atomic && plan.last() == Some(&Step::Atomic);
    let halted = r.chance(5);
    if halted {
        plan.push(Step::Halt);
        if r.chance(2) {
            plan.push([Step::Sync, Step::Store, Step::Run, Step::Cfg][r.below(4) as usize]);
            clean = false;
        }
    }

    // mutations
    let mut mutated = false;
    if !force_clean && r.chance(2) {
        for _ in 0..1 + r.below(2) {
            mutated = true;
            let at = r.below(plan.len() as u32) as usize;
            match r.below(6) {
                0 => {
                    plan.remove(at);
                }
                1 => plan.insert(at, plan[at]),
                2 => {
                    let to = r.below(plan.len() as u32) as usize;
                    plan.swap(at, to);
                }
                3 => plan.insert(
                    at,
                    [Step::Sync, Step::Zero, Step::Halt, Step::Atomic, Step::Run, Step::Drain, Step::Pulse]
                        [r.below(7) as usize],
                ),
                4 => plan.insert(at, [Step::Row(m), Step::Col(n), Step::Row(0), Step::Col(0)][r.below(4) as usize]),
                _ => plan.truncate(at.max(1)),
            }
        }
    }
    // image
    let mut mem = vec![0u8; MEM_LEN];
    // prelude: x1 = cfg pointer
    let mut words: Vec<u32> = li(1, CFG_AT).to_vec();
    for s in &plan {
        words.extend(step_word(*s, m, n));
    }
    words.push(EBREAK);
    assert!(words.len() * 4 <= 0x800, "code too long: {}", words.len());
    for (i, w) in words.iter().enumerate() {
        mem[4 * i..4 * i + 4].copy_from_slice(&w.to_le_bytes());
    }
    // cfg (sometimes corrupted)
    let mut cfg = [m | (n << 16), k | (32 << 16), 1, 0];
    if !force_clean && r.chance(14) {
        mutated = true;
        let w = r.below(4) as usize;
        cfg[w] = [0, 1, 0x11_0001, 0x41_0000, 0xffff_ffff, 2][r.below(6) as usize];
    }
    for (i, w) in cfg.iter().enumerate() {
        put32(&mut mem, CFG_AT + 4 * i as u32, *w);
    }
    // descriptors: rows, cols, C
    let mut desc = |idx: u32, base: u32, len: u32, stride: u32, width: u32, r: &mut Rng| {
        let mut d = [base, len, stride, width];
        if !force_clean && r.chance(30) {
            mutated = true;
            let w = r.below(4) as usize;
            d[w] = [0, 1, 3, 0x7fff_ffff, 0xffff_ffff, 0x2000, 4][r.below(7) as usize];
        }
        for (i, w) in d.iter().enumerate() {
            put32(&mut mem, DESC_AT + 16 * idx + 4 * i as u32, *w);
        }
    };
    for i in 0..m {
        desc(i, A_AT + 64 * i, k, 0, 1, r);
    }
    for i in 0..n {
        desc(m + i, B_AT + 64 * i, k, 0, 1, r);
    }
    desc(m + n, C_AT, m * n, 0, 4, r);
    // out-of-plan indices (Row(m) etc. from mutation) point at zeroed descriptor slots: fine.
    for i in 0..mu {
        for j in 0..ku {
            mem[(A_AT as usize) + 64 * i + j] = a[i * ku + j] as u8;
        }
    }
    for i in 0..nu {
        for j in 0..ku {
            mem[(B_AT as usize) + 64 * i + j] = b[i * ku + j] as u8;
        }
    }
    for (i, v) in c_init.iter().enumerate() {
        mem[C_AT as usize + 4 * i..C_AT as usize + 4 * i + 4].copy_from_slice(&v.to_le_bytes());
    }
    // trim trailing zeros (guest RAM is zero-initialised); keep word alignment.
    while mem.len() > 4 && mem[mem.len() - 1] == 0 {
        mem.pop();
    }
    while mem.len() % 4 != 0 {
        mem.push(0);
    }

    let caps = match r.below(12) {
        0 => Cap::None,
        1 => Cap::IoOutBounded,
        _ => Cap::Compute,
    };
    let mutated_caps = caps == Cap::None;
    let clean_expect = (clean && !mutated && !mutated_caps).then(|| {
        let ab = host_matmul(mu, nu, ku, &a, &b);
        if atomic {
            ab.iter().zip(&c_init).map(|(x, y)| y.wrapping_add(*x)).collect()
        } else if double {
            ab.iter().map(|x| x.wrapping_mul(2)).collect()
        } else {
            ab
        }
    });
    Case {
        code: mem,
        caps,
        budget: ResourceBudget::new(100_000, 8, MEM_PAGES),
        clean_expect,
    }
}

struct Row {
    tag: u8,
    fault: u16,
    cycles: u64,
    art: String,
    state: String,
}

fn state_digest(vm: &BilVm) -> [u8; 32] {
    let mut b = Vec::new();
    for r in vm.x {
        b.extend_from_slice(&r.to_le_bytes());
    }
    b.extend_from_slice(&vm.pc.to_le_bytes());
    b.extend_from_slice(&sha256(&vm.mem));
    sha256(&b)
}

fn run_row(c: &Case, budget: ResourceBudget) -> (Row, BilVm) {
    let mut vm = BilVm::new_v2_xl_draft(&c.code, 0, budget, c.caps).expect("init");
    let res = vm.run();
    let tag = match res.exit {
        ExitReason::Halt => 0,
        ExitReason::BudgetExceeded => 1,
        ExitReason::Fault(_) => 2,
    };
    let row = Row {
        tag,
        fault: exit_fault_code(res.exit),
        cycles: res.cycles,
        art: hex32(&bilisa_artifact_digest_tariff(&res, BilTariff::XlDraft)).as_str().to_string(),
        state: hex32(&state_digest(&vm)).as_str().to_string(),
    };
    (row, vm)
}

fn hex(b: &[u8]) -> String {
    let mut s = String::with_capacity(b.len() * 2);
    for x in b {
        write!(s, "{x:02x}").unwrap();
    }
    s
}

const CORPUS_N: u32 = 400;

fn corpus() -> String {
    let mut r = Rng(0xd4af_7512_0bad_f00d);
    let mut out = String::from(
        "# DRAFT XL_SYS (tariff_id = 0xD002) deterministic corpus; unsealed, may change.\n\
         # caps max_cycles max_out pages exit_tag fault_code cycles artifact_digest state_digest code_hex\n",
    );
    let mut kinds = [0usize; 3];
    let mut faults = std::collections::BTreeSet::new();
    let mut clean_checked = 0;
    for i in 0..CORPUS_N {
        let mut c = plan_case(&mut r, i < 120);
        let (row, vm) = run_row(&c, c.budget);
        if let Some(want) = &c.clean_expect {
            assert_eq!(row.tag, 0, "clean epoch {i} must halt (fault {})", row.fault);
            let got: Vec<i32> = (0..want.len())
                .map(|j| {
                    let at = C_AT as usize + 4 * j;
                    i32::from_le_bytes(vm.mem[at..at + 4].try_into().unwrap())
                })
                .collect();
            assert_eq!(&got, want, "clean epoch {i}: C vs independent host matmul");
            clean_checked += 1;
        }
        // Re-run under a tighter cycle ceiling in ~1/3 of cases (sweeps surcharge boundaries).
        let (row, max_cycles) = if r.chance(3) && row.cycles > 2 {
            let ceil = 1 + r.below(row.cycles as u32 + 1) as u64;
            c.budget = ResourceBudget::new(ceil, 8, MEM_PAGES);
            (run_row(&c, c.budget).0, ceil)
        } else {
            (row, c.budget.max_cycles)
        };
        kinds[row.tag as usize] += 1;
        if row.tag == 2 {
            faults.insert(row.fault);
        }
        writeln!(
            out,
            "{} {} {} {} {} {} {} {} {} {}",
            c.caps.as_u8(),
            max_cycles,
            c.budget.max_out_bytes,
            c.budget.max_mem_pages,
            row.tag,
            row.fault,
            row.cycles,
            row.art,
            row.state,
            hex(&c.code),
        )
        .unwrap();
    }
    assert!(clean_checked >= 60, "clean epochs verified against host matmul: {clean_checked}");
    assert!(kinds[0] > 100, "halts: {kinds:?}");
    assert!(kinds[1] > 20, "budget exits: {kinds:?}");
    assert!(kinds[2] > 40, "faults: {kinds:?}");
    assert!(faults.len() >= 3, "fault variety: {faults:?}");
    out
}

fn fixture_path() -> PathBuf {
    PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"))
        .join("bilisa")
        .join("fixtures")
        .join("corpus_xl_draft.txt")
}

#[test]
fn c_lockstep_xl_draft_fixture_matches_rust_oracle() {
    let want = corpus();
    let path = fixture_path();
    if env::var("BILISA_BLESS").is_ok() {
        fs::write(&path, &want).unwrap_or_else(|e| panic!("write {}: {e}", path.display()));
        return;
    }
    let got = fs::read_to_string(&path).unwrap_or_else(|e| {
        panic!("read {}: {e} (BILISA_BLESS=1 to generate)", path.display())
    });
    assert!(got == want, "{} is stale vs the Rust draft oracle; BILISA_BLESS=1 to regenerate", path.display());
}

/// The draft corpus can never be replayed as sealed tariff-2: same bytes, different tariff id.
#[test]
fn draft_artifacts_differ_from_tariff2_for_the_same_image() {
    let mut r = Rng(7);
    let c = plan_case(&mut r, true);
    let mut vm = BilVm::new_v2_xl_draft(&c.code, 0, c.budget, c.caps).unwrap();
    let res = vm.run();
    assert_ne!(
        bilisa_artifact_digest_tariff(&res, BilTariff::XlDraft),
        bilisa_artifact_digest_tariff(&res, BilTariff::XlPulse)
    );
}
