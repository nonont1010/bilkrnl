//! 3A M3: int8×int8→i32 tensor jobs under `bilisa/2` `tariff_id = 2`.
//!
//! The guest `store_slice_c`s the accumulator tile and emits it with `bil.out_buf`; ratify is
//! `OutPred::Sha256Eq` over those honest bytes. Every expectation is derived from an
//! independent host matmul written in this file (never from a VM run). `tariff_id = 1`, V1 and
//! SoftISA goldens are untouched: new goldens live under `tests/bilisa/golden/v2t2_*`.
//!
//! Regenerate goldens after an intentional contract change:
//! `BILISA_BLESS=1 cargo test -p bilkrnl-tests --test test_bilisa_xl_tensor`.

use std::env;
use std::fmt::Write as _;
use std::fs;
use std::path::PathBuf;

use bilkrnl_core::bilisa::digest::{
    bilisa_artifact_bytes_tariff, bilisa_artifact_digest, bilisa_artifact_digest_tariff,
    bilisa_ratify, bilisa_ratify_tariff,
};
use bilkrnl_core::bilisa::tensor::{
    fixture_s8_tile, glue_cycles, reference_c_bytes, xl_tile_workload, Twin, XlTileWorkload,
    XL_TILE_WORKLOADS,
};
use bilkrnl_core::bilisa::workloads::{run_v2_tariff2_with, run_v2_with};
use bilkrnl_core::bilisa::xl_sys::epoch_cycles;
use bilkrnl_core::bilisa::digest::exit_fault_code;
use bilkrnl_core::bilisa::{BilTariff, BilVm};
use bilkrnl_core::budget::ResourceBudget;
use bilkrnl_core::cap::Cap;
use bilkrnl_core::chamber::{ChamberDecision, ChamberReject, OutPred};
use bilkrnl_core::digest::{hex32, sha256};
use bilkrnl_core::isa::{EnclaveResult, ExitReason, FaultKind};
use bilkrnl_core::{job_by_name, PolicyStore};

fn golden_dir() -> PathBuf {
    PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"))
        .join("bilisa")
        .join("golden")
}

fn bless() -> bool {
    env::var("BILISA_BLESS").is_ok()
}

fn golden(name: &str, got: &str) {
    let path = golden_dir().join(name);
    if bless() {
        fs::write(&path, format!("{got}\n"))
            .unwrap_or_else(|e| panic!("write {}: {e}", path.display()));
        return;
    }
    let want = fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
        .trim()
        .to_string();
    assert_eq!(got, want, "golden {name}");
}

fn golden_result(prefix: &str, res: &EnclaveResult) {
    golden(
        &format!("{prefix}.code_digest"),
        hex32(&res.code_digest).as_str(),
    );
    golden(
        &format!("{prefix}.out_digest"),
        hex32(&res.out_digest).as_str(),
    );
    golden(
        &format!("{prefix}.artifact_digest"),
        hex32(&bilisa_artifact_digest_tariff(res, BilTariff::XlPulse)).as_str(),
    );
}

fn run(w: &XlTileWorkload, twin: Twin) -> (Vec<u8>, EnclaveResult) {
    let (entry, code) = w.image(twin);
    let res = run_v2_tariff2_with(entry, &code, w.budget(), Cap::IoOutBounded).expect(w.job);
    (code, res)
}

/// Independent host matmul (i64 accumulate, i32 result), LE bytes.
fn host_matmul(m: usize, n: usize, k: usize, a: &[i8], b: &[i8]) -> Vec<u8> {
    let mut out = Vec::new();
    for i in 0..m {
        for j in 0..n {
            let mut s = 0i64;
            for l in 0..k {
                s += i64::from(a[i * k + l]) * i64::from(b[l * n + j]);
            }
            out.extend_from_slice(&(s as i32).to_le_bytes());
        }
    }
    out
}

/// Pinned `cycles` (pass, fail) — tile ops `T(M,N,K)` + guest glue `12 + 2(M+N+K)`.
const CYCLES: [(&str, u64); 2] = [("tile_small", 52), ("tile_large", 254)];

#[test]
fn small_tile_matches_hand_computed_element_and_independent_matmul() {
    let w = xl_tile_workload("bilisa2_xl_tile_small").unwrap();
    let (a, b) = w.operands(Twin::Pass);
    let want = host_matmul(2, 3, 4, &a, &b);
    assert_eq!(w.expected_out(Twin::Pass), want);
    assert_eq!(reference_c_bytes(2, 3, 4, &a, &b), want);
    // C[0][0] = -128·127 + 127·(-1) + 5·7 + (-3)·3, worked by hand.
    assert_eq!(&want[..4], &(-16357i32).to_le_bytes());
    let (_, res) = run(w, Twin::Pass);
    assert_eq!(res.exit, ExitReason::Halt);
    assert_eq!(res.out, want);
}

#[test]
fn tensor_jobs_ratify_with_sha256eq_pinned_cycles_and_tariff2_bkart2() {
    for (w, (name, cycles)) in XL_TILE_WORKLOADS.iter().zip(CYCLES) {
        assert_eq!(w.name, name);
        let (m, n, k) = (w.m as usize, w.n as usize, w.k as usize);
        let (a, b) = w.operands(Twin::Pass);
        let want = host_matmul(m, n, k, &a, &b);
        let (_, res) = run(w, Twin::Pass);

        assert_eq!(res.exit, ExitReason::Halt, "{}", w.job);
        assert_eq!(res.caps_at_exit, Cap::Compute, "{}", w.job);
        // Honest bil.out_buf bytes: exactly the 4·M·N LE i32 tile.
        assert_eq!(res.out, want, "{}", w.job);
        assert_eq!(res.out.len(), 4 * m * n);
        assert_eq!(res.out_digest, sha256(&want));
        if !bless() {
            assert_eq!(res.cycles, cycles, "{} cycles", w.job);
        } else {
            println!("CYCLES {name}={}", res.cycles);
        }
        assert_eq!(res.cycles, w.expected_cycles(), "closed form T + glue");
        assert_eq!(
            res.cycles,
            epoch_cycles(w.m, w.n, w.k) + glue_cycles(w.m, w.n, w.k)
        );
        assert!(res.cycles <= w.max_cycles);

        let spec = w.spec_pass();
        match &spec.out_predicate {
            OutPred::Sha256Eq(d) => assert_eq!(*d, sha256(&want), "{}", w.job),
            other => panic!("{}: expected Sha256Eq, got {other:?}", w.job),
        }
        match bilisa_ratify_tariff(&res, &spec, BilTariff::XlPulse) {
            ChamberDecision::Ratified { artifact_digest } => {
                assert_eq!(
                    artifact_digest,
                    bilisa_artifact_digest_tariff(&res, BilTariff::XlPulse)
                );
                // tariff_id = 2 is bound into BKART2 …
                let bytes = bilisa_artifact_bytes_tariff(&res, BilTariff::XlPulse);
                assert_eq!(&bytes[13..15], &2u16.to_le_bytes(), "tariff_id field");
                // … so the same result cannot alias a tariff_id = 1 artifact.
                assert_ne!(artifact_digest, bilisa_artifact_digest(&res));
                assert_ne!(
                    bilisa_ratify(&res, &spec),
                    ChamberDecision::Ratified { artifact_digest }
                );
            }
            other => panic!("{}: expected Ratified, got {other:?}", w.job),
        }
        golden_result(&format!("v2t2_{}_pass", w.name), &res);
    }
}

#[test]
fn fail_twin_is_rejected_by_the_pass_spec_and_differs_only_in_sealed_data() {
    for w in XL_TILE_WORKLOADS.iter() {
        let (_, pass_code) = w.image(Twin::Pass);
        let (_, fail_code) = w.image(Twin::Fail);
        assert_eq!(pass_code.len(), fail_code.len());
        assert_eq!(
            pass_code[..0x100],
            fail_code[..0x100],
            "{} code region",
            w.job
        );
        let diff: Vec<usize> = (0..pass_code.len())
            .filter(|&i| pass_code[i] != fail_code[i])
            .collect();
        assert_eq!(
            diff.len(),
            1,
            "{}: exactly one sealed operand byte differs",
            w.job
        );
        assert!(diff[0] >= 0x100);

        let (_, pass) = run(w, Twin::Pass);
        let (_, fail) = run(w, Twin::Fail);
        assert_eq!(fail.exit, ExitReason::Halt);
        assert_eq!(fail.cycles, pass.cycles, "data-independent tariff");
        assert_ne!(fail.out, pass.out);
        assert_ne!(pass.code_digest, fail.code_digest);
        assert_eq!(
            bilisa_ratify_tariff(&fail, &w.spec_pass(), BilTariff::XlPulse),
            ChamberDecision::Reject {
                reason: ChamberReject::OutPredicateFailed
            },
            "{} fail twin vs pass spec",
            w.job
        );
        assert!(matches!(
            bilisa_ratify_tariff(&fail, &w.spec(Twin::Fail), BilTariff::XlPulse),
            ChamberDecision::Ratified { .. }
        ));
        golden_result(&format!("v2t2_{}_fail", w.name), &fail);
    }
}

#[test]
fn one_flipped_output_bit_is_rejected_by_sha256eq() {
    let w = xl_tile_workload("bilisa2_xl_tile_small").unwrap();
    let (_, mut res) = run(w, Twin::Pass);
    let spec = w.spec_pass();
    assert!(matches!(
        bilisa_ratify_tariff(&res, &spec, BilTariff::XlPulse),
        ChamberDecision::Ratified { .. }
    ));
    res.out[9] ^= 0x01;
    assert_eq!(
        bilisa_ratify_tariff(&res, &spec, BilTariff::XlPulse),
        ChamberDecision::Reject {
            reason: ChamberReject::OutPredicateFailed
        }
    );
}

#[test]
fn same_image_under_tariff1_faults_instead_of_aliasing() {
    for w in XL_TILE_WORKLOADS.iter() {
        let (entry, code) = w.image(Twin::Pass);
        let res = run_v2_with(entry, &code, w.budget(), Cap::IoOutBounded).unwrap();
        // Under tariff 1 the tile funct7s are not scalar-stub ops: the image faults, never
        // producing a tensor.
        assert!(
            matches!(res.exit, ExitReason::Fault(FaultKind::IllegalInsn(_))),
            "{}",
            w.job
        );
        assert!(res.out.is_empty());
        assert_eq!(
            bilisa_ratify(&res, &w.spec_pass()),
            ChamberDecision::Reject {
                reason: ChamberReject::ExitNotAllowed
            }
        );
    }
}

#[test]
fn surcharge_budget_and_out_budget_edges() {
    let w = xl_tile_workload("bilisa2_xl_tile_small").unwrap();
    let (entry, code) = w.image(Twin::Pass);
    let exact = w.expected_cycles();
    let run_with = |max_cycles: u64, max_out: u32| {
        run_v2_tariff2_with(
            entry,
            &code,
            ResourceBudget::new(max_cycles, max_out, 1),
            Cap::IoOutBounded,
        )
        .unwrap()
    };
    assert_eq!(run_with(exact, 24).exit, ExitReason::Halt);
    // One cycle short: the final instruction (EBREAK) trips the base charge.
    let short = run_with(exact - 1, 24);
    assert_eq!(short.exit, ExitReason::BudgetExceeded);
    // Mid-tile budget exhaustion through a *surcharge* (not the base charge): the budget ends
    // inside the pulse loop, where a flat-1 tariff would still have headroom.
    let mid = run_with(30, 24);
    assert_eq!(mid.exit, ExitReason::BudgetExceeded);
    assert!(mid.out.is_empty());
    // out budget one byte short of the tile: OutOverflow, nothing emitted.
    let over = run_with(64, 23);
    assert_eq!(over.exit, ExitReason::Fault(FaultKind::OutOverflow));
    assert!(over.out.is_empty());
    // Without IoOutBounded the guest cannot emit the tensor.
    let nocap = run_v2_tariff2_with(entry, &code, w.budget(), Cap::Compute).unwrap();
    assert_eq!(nocap.exit, ExitReason::Fault(FaultKind::MissingCap));
    assert!(nocap.out.is_empty());
}

#[test]
fn registry_policy_store_and_job_list_carry_the_tensor_jobs() {
    for (i, w) in XL_TILE_WORKLOADS.iter().enumerate() {
        let e = PolicyStore::lookup(w.job).unwrap_or_else(|| panic!("policy {}", w.job));
        assert_eq!(e.name, w.job);
        assert_eq!(e.spec.max_cycles, w.max_cycles);
        assert_eq!(e.spec.max_out_bytes, w.max_out_bytes());
        assert!(
            matches!(e.spec.out_predicate, OutPred::Sha256Eq(_)),
            "{}",
            w.job
        );
        assert_eq!(e.spec.out_predicate, w.spec_pass().out_predicate);
        let j = job_by_name(w.job).unwrap_or_else(|| panic!("job {}", w.job));
        assert_eq!(j.id as usize, 17 + i);
        let (_, code) = w.image(Twin::Pass);
        assert_eq!(j.image_digest, sha256(&code));
    }
    assert!(xl_tile_workload("bilisa2_policy").is_none());
}

#[test]
fn fixture_builder_layout_and_operand_checks() {
    // 1×1×1: smallest legal tile, hand-checked (-128 · -128 = 16384).
    let (entry, code) = fixture_s8_tile(1, 1, 1, &[-128], &[-128]);
    assert_eq!(entry, 0);
    let res = run_v2_tariff2_with(
        entry,
        &code,
        ResourceBudget::new(64, 4, 1),
        Cap::IoOutBounded,
    )
    .unwrap();
    assert_eq!(res.exit, ExitReason::Halt);
    assert_eq!(res.out, 16384i32.to_le_bytes());
    assert_eq!(res.cycles, epoch_cycles(1, 1, 1) + glue_cycles(1, 1, 1));
}

// --- C lockstep fixtures (softcpu/qemu/bil_bilisa.c, `make test-bilisa`) -----------------------

fn fixtures_dir() -> PathBuf {
    PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"))
        .join("bilisa")
        .join("fixtures")
}

fn hex(b: &[u8]) -> String {
    let mut s = String::with_capacity(b.len() * 2);
    for x in b {
        write!(s, "{x:02x}").unwrap();
    }
    s
}

/// `SHA-256( x[0..32] u32 LE ‖ pc u32 LE ‖ SHA-256(mem) )` — twin of `bil_bilisa_state_digest`.
fn state_digest(vm: &BilVm) -> [u8; 32] {
    let mut b = Vec::new();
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
}

/// Bare (non-slot) tariff-2 run for the end state; asserts it equals the slot result.
fn run_row(code: &[u8], caps: Cap, budget: ResourceBudget) -> Option<Row> {
    let mut vm = BilVm::new_v2_tariff2(code, 0, budget, caps).ok()?;
    let res = vm.run();
    let slot = run_v2_tariff2_with(0, code, budget, caps).expect("slot init");
    assert_eq!(res, slot, "bare vs slot");
    let tag = match res.exit {
        ExitReason::Halt => 0,
        ExitReason::BudgetExceeded => 1,
        ExitReason::Fault(_) => 2,
    };
    let fault = exit_fault_code(res.exit);
    let state = hex32(&state_digest(&vm)).as_str().to_string();
    Some(Row {
        res,
        tag,
        fault,
        state,
    })
}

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
}

const EBREAK_WORD: u32 = 0x0010_0073;

struct XCase {
    code: Vec<u8>,
    caps: Cap,
    budget: ResourceBudget,
}

/// Deterministic edge/mutation corpus around the tile jobs: budget sweeps through every
/// surcharge boundary, out-budget edges, then mutated cfg / descriptors / opcodes.
fn xl_corpus_cases() -> Vec<XCase> {
    let small = xl_tile_workload("bilisa2_xl_tile_small").unwrap();
    let large = xl_tile_workload("bilisa2_xl_tile_large").unwrap();
    let (_, small_img) = small.image(Twin::Pass);
    let (_, large_img) = large.image(Twin::Pass);
    let mut v = Vec::new();
    let case = |code: &[u8], max_cycles: u64, max_out: u32, caps: Cap| XCase {
        code: code.to_vec(),
        caps,
        budget: ResourceBudget::new(max_cycles, max_out, 1),
    };
    // Every cycle ceiling around the whole small job (hits each surcharge boundary).
    for c in 1..=small.expected_cycles() + 1 {
        v.push(case(&small_img, c, 24, Cap::IoOutBounded));
    }
    for c in [1, 40, 100, 177, 178, 179, 200, 253, 254, 255] {
        v.push(case(&large_img, c, 256, Cap::IoOutBounded));
    }
    for o in [0, 1, 4, 23, 24] {
        v.push(case(&small_img, 64, o, Cap::IoOutBounded));
    }
    v.push(case(&small_img, 64, 24, Cap::Compute));

    // Systematic field sweeps on the small job: every cfg / descriptor word at its edge values.
    let patch = |off: usize, w: u32| {
        let mut c = small_img.clone();
        c[off..off + 4].copy_from_slice(&w.to_le_bytes());
        c
    };
    for (off, vals) in [
        (0x100usize, [0x0003_0000u32, 0x0000_0002, 0x0011_0002, 0x0002_0011, 0x0001_0001]),
        (0x104, [0x0020_0000, 0x0020_0041, 0x0010_0004, 0x0021_0004, 0x0020_0040]),
        (0x108, [0, 2, 0x8000_0001, 0xffff_ffff, 1]),
        (0x10c, [1, 0xffff_ffff, 0x8000_0000, 0x100, 0]),
    ] {
        for w in vals {
            v.push(case(&patch(off, w), 400, 24, Cap::IoOutBounded));
        }
    }
    // Row 0 desc @0x120, col 0 desc @0x130 (small is 2x3x4: 2 rows + 3 cols), C desc @0x110.
    for base in [0x120usize, 0x150, 0x110] {
        for word in 0..4 {
            for w in [0u32, 1, 3, 4, 12, 24, 0x7fff_ffff, 0x8000_0000, 0xffff_ffff] {
                v.push(case(&patch(base + 4 * word, w), 400, 24, Cap::IoOutBounded));
            }
        }
    }
    // funct3 != 0 on every custom-2 word.
    for i in 0..small_img.len() / 4 {
        let o = 4 * i;
        let word = u32::from_le_bytes(small_img[o..o + 4].try_into().unwrap());
        if o < 0x100 && word & 0x7f == 0x5b {
            for f3 in [1u32, 7] {
                v.push(case(&patch(o, word | f3 << 12), 400, 24, Cap::IoOutBounded));
            }
        }
    }

    // Op-substitution sweep: every custom-2 code word replaced by every tile op (incl. the
    // illegal drain_acc 0x45) with rs1 in {0, 1, 2}: port conflicts, early store, double cfg…
    for i in 0..0x100 / 4 {
        let o = 4 * i;
        let word = u32::from_le_bytes(small_img[o..o + 4].try_into().unwrap());
        if word & 0x7f != 0x5b {
            continue;
        }
        for f7 in [0x41u32, 0x42, 0x43, 0x44, 0x45, 0x46] {
            for rs1 in [0u32, 1, 2] {
                if (word >> 25, (word >> 15) & 31) == (f7, rs1) {
                    continue;
                }
                v.push(case(&patch(o, f7 << 25 | rs1 << 15 | 0x5b), 400, 24, Cap::IoOutBounded));
            }
        }
    }

    let mut rng = Rng(0x4d33_5f58_4c5f_434f);
    // Benign mutations: scrambled operand bytes (different tensors, same control flow => Halt).
    for i in 0..40u32 {
        let (img, w) = if i % 2 == 1 { (&large_img, large) } else { (&small_img, small) };
        let mut code = img.clone();
        let lo = 0x120 + 16 * (w.m as usize + w.n as usize);
        let hi = lo + (w.m as usize + w.n as usize) * w.k as usize;
        for _ in 0..1 + rng.below(6) {
            let at = lo + rng.below((hi - lo) as u32) as usize;
            code[at] = rng.next() as u8;
        }
        v.push(case(&code, 400, 256, Cap::IoOutBounded));
    }
    let pool_f7: Vec<u32> = (0x40..=0x4f).chain([0x00, 0x01, 0x7f]).collect();
    for i in 0..220u32 {
        let (img, w) = if i % 4 == 3 {
            (&large_img, large)
        } else {
            (&small_img, small)
        };
        let mut code = img.clone();
        let ebreak_at = code
            .chunks_exact(4)
            .position(|c| u32::from_le_bytes(c.try_into().unwrap()) == EBREAK_WORD)
            .expect("ebreak");
        let data_end = 0x120 + 16 * (w.m as usize + w.n as usize);
        for _ in 0..1 + rng.below(3) {
            match rng.below(3) {
                0 => {
                    // poke a cfg / descriptor byte
                    let at = 0x100 + rng.below((data_end - 0x100) as u32) as usize;
                    code[at] = [0, 1, 2, 3, 4, 0x7f, 0x80, 0xff][rng.below(8) as usize];
                }
                1 => {
                    // push a descriptor/cfg word out of range
                    let at = 0x100 + 4 * rng.below(((data_end - 0x100) / 4) as u32) as usize;
                    code[at + 3] = 0xff;
                }
                _ => {
                    // swap one code word for a tile op / control word
                    let at = 4 * rng.below(ebreak_at as u32 + 1) as usize;
                    let word = match rng.below(6) {
                        0 => 0x0000_0073, // ecall
                        1 => 0x0000_0013, // nop
                        2 => (pool_f7[rng.below(pool_f7.len() as u32) as usize] << 25)
                            | (rng.below(4) << 15)
                            | (rng.below(2) << 12)
                            | 0x5b,
                        _ => {
                            (pool_f7[rng.below(pool_f7.len() as u32 - 3) as usize] << 25)
                                | (rng.below(4) << 15)
                                | 0x5b
                        }
                    };
                    code[at..at + 4].copy_from_slice(&word.to_le_bytes());
                }
            }
        }
        let max_cycles = match rng.below(4) {
            0 => rng.below(w.expected_cycles() as u32 + 2) as u64,
            _ => 400,
        };
        let max_out = [4, 24, 64, 256][rng.below(4) as usize];
        let caps = if rng.below(8) == 0 { Cap::Compute } else { Cap::IoOutBounded };
        v.push(case(&code, max_cycles, max_out, caps));
    }
    v
}

fn xl_manifest_and_corpus() -> (String, String, Vec<(String, Vec<u8>)>) {
    let mut manifest = String::from(
        "# name init_caps max_cycles max_out_bytes max_pages exit_tag fault_code cycles state_digest\n\
         # tariff_id = 2 (XL pulse). Generated by tests/bilisa/test_bilisa_xl_tensor.rs (BILISA_BLESS=1).\n\
         # Image: <name>.bin; digests: ../golden/<name>.{code,out,artifact}_digest\n",
    );
    let mut bins = Vec::new();
    for w in XL_TILE_WORKLOADS.iter() {
        for (twin, tag_name) in [(Twin::Pass, "pass"), (Twin::Fail, "fail")] {
            let (_, code) = w.image(twin);
            let name = format!("v2t2_{}_{tag_name}", w.name);
            let row = run_row(&code, Cap::IoOutBounded, w.budget()).expect("init");
            assert_eq!(row.tag, 0, "{name}");
            writeln!(
                manifest,
                "{name} {} {} {} {} {} {} {} {}",
                Cap::IoOutBounded.as_u8(),
                w.budget().max_cycles,
                w.budget().max_out_bytes,
                w.budget().max_mem_pages,
                row.tag,
                row.fault,
                row.res.cycles,
                row.state
            )
            .unwrap();
            bins.push((format!("{name}.bin"), code));
        }
    }

    let mut corpus = String::from(
        "# caps max_cycles max_out pages exit_tag fault_code cycles artifact_digest state_digest code_hex\n\
         # tariff_id = 2 edge/mutation corpus (budget sweeps + mutated tile jobs; xorshift64*).\n",
    );
    let mut kinds = [0usize; 3];
    let mut faults = std::collections::BTreeSet::new();
    for c in xl_corpus_cases() {
        let Some(row) = run_row(&c.code, c.caps, c.budget) else {
            continue;
        };
        kinds[row.tag as usize] += 1;
        if row.tag == 2 {
            faults.insert(row.fault);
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
            hex32(&bilisa_artifact_digest_tariff(&row.res, BilTariff::XlPulse)).as_str(),
            row.state,
            hex(&c.code),
        )
        .unwrap();
    }
    assert!(kinds[0] > 15, "corpus halts: {kinds:?}");
    assert!(kinds[1] > 30, "corpus budget exits: {kinds:?}");
    assert!(kinds[2] > 50, "corpus faults: {kinds:?}");
    assert!(faults.len() >= 3, "corpus fault variety: {faults:?}");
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
fn c_lockstep_xl_fixture_files_match_rust_oracle() {
    let dir = fixtures_dir();
    let (manifest, corpus, bins) = xl_manifest_and_corpus();
    assert_eq!(bins.len(), 4, "2 tile jobs x pass/fail twins");
    check_or_write(dir.join("manifest_xl.txt"), manifest.as_bytes());
    check_or_write(dir.join("corpus_xl.txt"), corpus.as_bytes());
    for (name, code) in bins {
        check_or_write(dir.join(name), &code);
    }
}
