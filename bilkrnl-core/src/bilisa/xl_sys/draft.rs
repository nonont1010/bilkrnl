//! **DRAFT / UNSEALED** XL_SYS systolic encodings, `bilisa/2` `tariff_id = 0xD002`
//! ([`BilTariff::XlDraft`](crate::bilisa::BilTariff::XlDraft)).
//!
//! Nothing here is frozen: funct7 values, preconditions, surcharges and fault mapping may change
//! without a version bump, and no `v2_*` golden pins them. The profile is a strict **superset** of
//! the sealed `tariff_id = 2` int8 tile (every tile-v2 op is delegated unchanged to [`super::tile`]),
//! so the sealed `tariff_id = 2` semantics, costs and digests are untouched; the BKART2
//! `tariff_id` field (`0xD002`) means a draft artifact can never alias a sealed one.
//!
//! The ops fill the `TBD` rows of `docs/isa/xl-sys.md` (`sync_tile`, `zero_tile`, `halt_tile`,
//! `atomic_add_c`; funct7 `0b1000111..=0b1001010`) plus one new draft encoding (`pulse_run`,
//! `0b1001011`, op id 11). custom-1 is not touched (stays unallocated). All ops need only
//! `caps ≥ Compute` (the base gate); none touch `out`.
//!
//! | op | preconditions (else `IllegalOpcode(0x5b)`) | surcharge `S` | effect |
//! |----|---|---|---|
//! | `sync_tile` | configured | `0` | `sync_gen += 1` (single-tile barrier ⇒ counted no-op) |
//! | `zero_tile` | configured | `0` | `acc ← 0`, `k_ctr = pulse_ctr = 0`; **staging, dims, rows/cols retained** |
//! | `halt_tile` | configured | `0` | latch `halted`; until the next `cfg_tile` every other XL_SYS op is illegal |
//! | `atomic_add_c` | configured; `k_ctr == K` | `2·⌈M·N/4⌉` | desc (`len == M·N`, `width == 4`); for `i` in order: `C[i] ← C[i] +₃₂ acc[i]` (load then store) |
//! | `pulse_run` | as `pulse_mac` | `r·(1+⌈M·N/16⌉) − 1`, `r = K − k_ctr` | all remaining `r` MAC pulses in one op |
//!
//! `pulse_run` is cycle-identical to `r` separate `pulse_mac`s when the budget suffices (total
//! `r·(1+⌈M·N/16⌉)`); on a budget overrun it ends `BudgetExceeded` with **no** pulse performed
//! (separate pulses would have completed a prefix). `atomic_add_c` makes K-tiling (`K > 64`) and
//! output accumulation across epochs expressible: the "atomic" is trivially so on a single tile.

use super::super::xl_host::XlHost;
use super::tile::{self, elem_addr, illegal, read_desc, surcharge, store_surcharge, pulse_surcharge};
use crate::isa::{ExitReason, FaultKind};

pub const SYNC_TILE: u32 = 0b1000111;
pub const ZERO_TILE: u32 = 0b1001000;
pub const HALT_TILE: u32 = 0b1001001;
pub const ATOMIC_ADD_C: u32 = 0b1001010;
/// DRAFT-only new encoding (op id 11; not in the V1 funct table).
pub const PULSE_RUN: u32 = 0b1001011;

/// Extra cycles of `atomic_add_c` on an `m×n` tile: read + write beat per 4 words.
pub const fn atomic_add_surcharge(m: u16, n: u16) -> u64 {
    2 * store_surcharge(m, n)
}

/// Extra cycles of `pulse_run` completing `r ≥ 1` remaining pulses on an `m×n` tile.
pub const fn pulse_run_surcharge(m: u16, n: u16, r: u16) -> u64 {
    r as u64 * (1 + pulse_surcharge(m, n)) - 1
}

/// Shared by `bilisa/2` ([`crate::bilisa::BilVm`]) and the DRAFT RV64 guest through [`XlHost`].
pub(super) fn step<H: XlHost>(
    vm: &mut H,
    funct7: u32,
    rs1: usize,
) -> Result<Option<ExitReason>, FaultKind> {
    // A halted tile only accepts a fresh `cfg_tile` (which wipes the latch).
    if vm.xl_sys().halted && funct7 != tile::CFG_TILE {
        return Err(illegal());
    }
    match funct7 {
        SYNC_TILE => {
            let st = vm.xl_sys();
            if !st.configured {
                return Err(illegal());
            }
            st.sync_gen = st.sync_gen.wrapping_add(1);
            Ok(None)
        }
        ZERO_TILE => {
            let st = vm.xl_sys();
            if !st.configured {
                return Err(illegal());
            }
            st.tile_acc.fill(0);
            st.k_ctr = 0;
            st.pulse_ctr = 0;
            Ok(None)
        }
        HALT_TILE => {
            let st = vm.xl_sys();
            if !st.configured {
                return Err(illegal());
            }
            st.halted = true;
            Ok(None)
        }
        ATOMIC_ADD_C => atomic_add_c(vm, rs1),
        PULSE_RUN => pulse_run(vm),
        // Everything else is the sealed tile-v2 behavior, unchanged.
        _ => tile::step(vm, funct7, rs1),
    }
}

fn atomic_add_c<H: XlHost>(vm: &mut H, rs1: usize) -> Result<Option<ExitReason>, FaultKind> {
    let st = vm.xl_sys();
    if !st.configured || st.k_ctr != st.k {
        return Err(illegal());
    }
    let (m, n) = (st.m, st.n);
    if let Some(exit) = surcharge(vm, atomic_add_surcharge(m, n)) {
        return Ok(Some(exit));
    }
    let desc = read_desc(vm, vm.xl_reg(rs1))?;
    let count = m as u32 * n as u32;
    if desc.len_elems != count || desc.width_bytes != 4 {
        return Err(FaultKind::MemOob);
    }
    let stride = if desc.stride_bytes == 0 { 4 } else { desc.stride_bytes };
    for i in 0..count {
        let a = elem_addr(desc.base, i, stride)?;
        let old = vm.xl_load_u32(a as u64)?;
        let new = old.wrapping_add(vm.xl_sys().tile_acc[i as usize] as u32);
        vm.xl_store(a as u64, &new.to_le_bytes())?;
    }
    Ok(None)
}

fn pulse_run<H: XlHost>(vm: &mut H) -> Result<Option<ExitReason>, FaultKind> {
    let st = vm.xl_sys();
    if !st.configured || st.rows != st.m || st.cols != st.n || st.k_ctr >= st.k {
        return Err(illegal());
    }
    let (m, n, r) = (st.m, st.n, st.k - st.k_ctr);
    if let Some(exit) = surcharge(vm, pulse_run_surcharge(m, n, r)) {
        return Ok(Some(exit));
    }
    for _ in 0..r {
        tile::mac_one(vm.xl_sys());
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::super::tile::{epoch_cycles, K_MAX};
    use super::super::XlSysState;
    use super::*;
    use crate::bilisa::digest::{bilisa_artifact_digest_tariff, TARIFF_ID_XL_DRAFT};
    use crate::bilisa::{BilTariff, BilVm};
    use crate::budget::ResourceBudget;
    use crate::cap::Cap;
    use alloc::vec::Vec;

    const OP: u32 = 0x5b;
    const CFG_TILE: u32 = tile::CFG_TILE;
    const LOAD_ROW_A: u32 = tile::LOAD_ROW_A;
    const LOAD_COL_B: u32 = tile::LOAD_COL_B;
    const PULSE_MAC: u32 = tile::PULSE_MAC;
    const STORE_SLICE_C: u32 = tile::STORE_SLICE_C;
    const EBREAK: u32 = 0x0010_0073;

    const CFG: usize = 0x200;
    const DESC: usize = 0x240;
    const A: usize = 0x300;
    const B: usize = 0x400;
    const C: usize = 0x500;

    fn insn(funct7: u32, rs1: u32) -> u32 {
        (funct7 << 25) | (rs1 << 15) | OP
    }

    fn big() -> ResourceBudget {
        ResourceBudget::new(100_000, 8, 1)
    }

    fn draft_vm(prog: &[u32], budget: ResourceBudget) -> BilVm {
        let code: Vec<u8> = prog.iter().flat_map(|w| w.to_le_bytes()).collect();
        let mut vm = BilVm::new_v2_xl_draft(&code, 0, budget, Cap::Compute).expect("new");
        vm.x[1] = CFG as u32;
        vm.x[2] = DESC as u32;
        vm
    }

    fn put32(vm: &mut BilVm, at: usize, v: u32) {
        vm.mem[at..at + 4].copy_from_slice(&v.to_le_bytes());
    }

    fn put_cfg(vm: &mut BilVm, m: u16, n: u16, k: u16) {
        put32(vm, CFG, m as u32 | (n as u32) << 16);
        put32(vm, CFG + 4, k as u32 | 32 << 16);
        put32(vm, CFG + 8, 1);
        put32(vm, CFG + 12, 0);
    }

    fn put_desc(vm: &mut BilVm, base: u32, len: u32, stride: u32, width: u32) {
        for (i, v) in [base, len, stride, width].into_iter().enumerate() {
            put32(vm, DESC + 4 * i, v);
        }
    }

    fn step_ok(vm: &mut BilVm) {
        assert_eq!(vm.step(), Ok(None));
    }

    fn assert_illegal(vm: &mut BilVm, what: &str) {
        let word = vm.fetch_insn().expect("fetch");
        let pc = vm.pc;
        assert_eq!(vm.step(), Err(FaultKind::IllegalInsn(word)), "{what}");
        assert_eq!(vm.pc, pc);
    }

    /// Independent host int8 matmul reference (never from a VM run): `C[m][n] = Σ_k a[m][k]·b[n][k]`.
    fn host_matmul(m: usize, n: usize, k: usize, a: &[i8], b: &[i8]) -> Vec<i32> {
        let mut c = alloc::vec![0i32; m * n];
        for mi in 0..m {
            for ni in 0..n {
                let mut s = 0i32;
                for ki in 0..k {
                    s += a[mi * k + ki] as i32 * b[ni * k + ki] as i32;
                }
                c[mi * n + ni] = s;
            }
        }
        c
    }

    fn read_c(vm: &BilVm, count: usize) -> Vec<i32> {
        (0..count)
            .map(|i| i32::from_le_bytes(vm.mem[C + 4 * i..C + 4 * i + 4].try_into().unwrap()))
            .collect()
    }

    /// Load row `r` (A) / column `c` (B) data by writing descriptors + data then stepping.
    fn ingest(vm: &mut BilVm, is_row: bool, idx: usize, k: usize, data: &[i8]) {
        let region = if is_row { A } else { B } + idx * 0x40;
        for (i, v) in data.iter().enumerate() {
            vm.mem[region + i] = *v as u8;
        }
        put_desc(vm, region as u32, k as u32, 0, 1);
        step_ok(vm);
    }

    /// Program prefix: cfg, M rows, N cols (in that order). Returns a VM stopped before pulses.
    fn staged_vm(m: usize, n: usize, k: usize, a: &[i8], b: &[i8], tail: &[u32], budget: ResourceBudget) -> BilVm {
        let mut prog = alloc::vec![insn(CFG_TILE, 1)];
        prog.extend(core::iter::repeat(insn(LOAD_ROW_A, 2)).take(m));
        prog.extend(core::iter::repeat(insn(LOAD_COL_B, 2)).take(n));
        prog.extend_from_slice(tail);
        let mut vm = draft_vm(&prog, budget);
        put_cfg(&mut vm, m as u16, n as u16, k as u16);
        step_ok(&mut vm);
        for r in 0..m {
            ingest(&mut vm, true, r, k, &a[r * k..(r + 1) * k]);
        }
        for c in 0..n {
            ingest(&mut vm, false, c, k, &b[c * k..(c + 1) * k]);
        }
        vm
    }

    fn pattern(len: usize, seed: i32) -> Vec<i8> {
        (0..len as i32)
            .map(|i| ((i * 37 + seed * 11 + (i / 5) * 53) % 251 - 125) as i8)
            .collect()
    }

    #[test]
    fn draft_tariff_id_is_distinct_and_never_aliases_sealed_artifacts() {
        assert_eq!(BilTariff::XlDraft.id(), 0xD002);
        assert_eq!(TARIFF_ID_XL_DRAFT, 0xD002);
        assert_ne!(BilTariff::XlDraft.id(), BilTariff::XlPulse.id());
        assert_ne!(BilTariff::XlDraft.id(), BilTariff::Flat1.id());
        let mut vm = BilVm::new_v2_xl_draft(&EBREAK.to_le_bytes(), 0, big(), Cap::Compute).unwrap();
        let r = vm.run();
        let d = bilisa_artifact_digest_tariff(&r, BilTariff::XlDraft);
        assert_ne!(d, bilisa_artifact_digest_tariff(&r, BilTariff::XlPulse));
        assert_ne!(d, bilisa_artifact_digest_tariff(&r, BilTariff::Flat1));
    }

    #[test]
    fn draft_is_a_superset_of_tariff2_for_a_full_epoch() {
        let (m, n, k) = (3usize, 4usize, 9usize);
        let (a, b) = (pattern(m * k, 1), pattern(n * k, 2));
        let tail: Vec<u32> = core::iter::repeat(insn(PULSE_MAC, 0))
            .take(k)
            .chain([insn(STORE_SLICE_C, 2)])
            .collect();
        let mut vm = staged_vm(m, n, k, &a, &b, &tail, big());
        let before = vm.account.cycles;
        for _ in 0..k {
            step_ok(&mut vm);
        }
        put_desc(&mut vm, C as u32, (m * n) as u32, 0, 4);
        step_ok(&mut vm);
        assert_eq!(read_c(&vm, m * n), host_matmul(m, n, k, &a, &b));
        let rest = epoch_cycles(m as u16, n as u16, k as u16);
        // cfg + ingests were before `before`; account the whole epoch.
        assert_eq!(vm.account.cycles, rest);
        assert!(before < vm.account.cycles);
    }

    #[test]
    fn sealed_encodings_stay_illegal_outside_the_draft_tariff() {
        // The draft funct7s (incl. pulse_run) are illegal under tariff 1 and tariff 2.
        for f7 in [SYNC_TILE, ZERO_TILE, HALT_TILE, ATOMIC_ADD_C, PULSE_RUN] {
            for tariff2 in [false, true] {
                let code = insn(f7, 0).to_le_bytes();
                let mut vm = if tariff2 {
                    BilVm::new_v2_tariff2(&code, 0, big(), Cap::Compute).unwrap()
                } else {
                    BilVm::new_v2(&code, 0, big(), Cap::Compute).unwrap()
                };
                assert_illegal(&mut vm, "draft op outside draft tariff");
            }
        }
        // drain_acc stays illegal under the draft profile too (inherited from tile v2).
        let mut vm = draft_vm(&[insn(0b1000101, 0)], big());
        assert_illegal(&mut vm, "drain_acc");
        // Unknown funct7 is still illegal.
        let mut vm = draft_vm(&[insn(0b1001100, 0)], big());
        assert_illegal(&mut vm, "op id 12");
    }

    #[test]
    fn draft_ops_before_cfg_are_illegal() {
        for f7 in [SYNC_TILE, ZERO_TILE, HALT_TILE, ATOMIC_ADD_C, PULSE_RUN] {
            let mut vm = draft_vm(&[insn(f7, 2)], big());
            assert_illegal(&mut vm, "unconfigured");
            assert_eq!(vm.account.cycles, 1, "only the base cycle is paid");
        }
    }

    #[test]
    fn sync_tile_counts_generations_and_cfg_resets() {
        let prog = [insn(CFG_TILE, 1), insn(SYNC_TILE, 0), insn(SYNC_TILE, 0), insn(CFG_TILE, 1)];
        let mut vm = draft_vm(&prog, big());
        put_cfg(&mut vm, 1, 1, 1);
        step_ok(&mut vm);
        step_ok(&mut vm);
        step_ok(&mut vm);
        assert_eq!(vm.xl_sys.sync_gen, 2);
        assert_eq!(vm.account.cycles, 3, "sync_tile has no surcharge");
        step_ok(&mut vm);
        assert_eq!(vm.xl_sys.sync_gen, 0, "a fresh epoch resets the generation");
    }

    #[test]
    fn zero_tile_resets_acc_keeps_staging_and_allows_rerun() {
        let (m, n, k) = (2usize, 3usize, 5usize);
        let (a, b) = (pattern(m * k, 3), pattern(n * k, 4));
        let mut tail: Vec<u32> = core::iter::repeat(insn(PULSE_MAC, 0)).take(k).collect();
        tail.extend([insn(ZERO_TILE, 0)]);
        tail.extend(core::iter::repeat(insn(PULSE_MAC, 0)).take(k));
        tail.push(insn(STORE_SLICE_C, 2));
        let mut vm = staged_vm(m, n, k, &a, &b, &tail, big());
        for _ in 0..k {
            step_ok(&mut vm);
        }
        let first = vm.xl_sys.tile_acc.clone();
        assert_eq!(first, host_matmul(m, n, k, &a, &b));
        let c0 = vm.account.cycles;
        step_ok(&mut vm); // zero_tile
        assert_eq!(vm.account.cycles - c0, 1);
        assert!(vm.xl_sys.tile_acc.iter().all(|&v| v == 0));
        assert_eq!((vm.xl_sys.k_ctr, vm.xl_sys.pulse_ctr), (0, 0));
        assert_eq!((vm.xl_sys.rows, vm.xl_sys.cols), (m as u16, n as u16), "staging retained");
        for _ in 0..k {
            step_ok(&mut vm);
        }
        assert_eq!(vm.xl_sys.tile_acc, first, "same staging ⇒ same result after rerun");
        put_desc(&mut vm, C as u32, (m * n) as u32, 0, 4);
        step_ok(&mut vm);
        assert_eq!(read_c(&vm, m * n), first);
    }

    #[test]
    fn halt_tile_latches_until_cfg() {
        for f7 in [
            SYNC_TILE, ZERO_TILE, HALT_TILE, ATOMIC_ADD_C, PULSE_RUN, PULSE_MAC, LOAD_ROW_A,
            LOAD_COL_B, STORE_SLICE_C,
        ] {
            let prog = [insn(CFG_TILE, 1), insn(HALT_TILE, 0), insn(f7, 2)];
            let mut vm = draft_vm(&prog, big());
            put_cfg(&mut vm, 1, 1, 1);
            step_ok(&mut vm);
            step_ok(&mut vm);
            assert!(vm.xl_sys.halted);
            assert_illegal(&mut vm, "op after halt_tile");
        }
        // cfg_tile re-arms the tile.
        let prog = [insn(CFG_TILE, 1), insn(HALT_TILE, 0), insn(CFG_TILE, 1), insn(SYNC_TILE, 0)];
        let mut vm = draft_vm(&prog, big());
        put_cfg(&mut vm, 1, 1, 1);
        for _ in 0..4 {
            step_ok(&mut vm);
        }
        assert!(!vm.xl_sys.halted);
        assert_eq!(vm.xl_sys.sync_gen, 1);
    }

    #[test]
    fn pulse_run_equals_k_pulses_in_state_and_cycles() {
        for (m, n, k) in [(1usize, 1usize, 1usize), (2, 3, 4), (5, 7, 9), (16, 16, 64)] {
            let (a, b) = (pattern(m * k, 5), pattern(n * k, 6));
            // reference: K separate pulses
            let pulses: Vec<u32> = core::iter::repeat(insn(PULSE_MAC, 0)).take(k).collect();
            let mut r = staged_vm(m, n, k, &a, &b, &pulses, big());
            let c_r0 = r.account.cycles;
            for _ in 0..k {
                step_ok(&mut r);
            }
            // pulse_run
            let mut p = staged_vm(m, n, k, &a, &b, &[insn(PULSE_RUN, 0)], big());
            let c_p0 = p.account.cycles;
            step_ok(&mut p);
            assert_eq!(p.xl_sys.tile_acc, r.xl_sys.tile_acc, "{m}x{n}x{k}");
            assert_eq!(p.xl_sys.tile_acc, host_matmul(m, n, k, &a, &b));
            assert_eq!((p.xl_sys.k_ctr, p.xl_sys.pulse_ctr), (k as u16, k as u64));
            assert_eq!(
                p.account.cycles - c_p0,
                r.account.cycles - c_r0,
                "pulse_run is cycle-identical to {k} pulse_macs"
            );
            assert_eq!(p.account.cycles - c_p0, k as u64 * (1 + pulse_surcharge(m as u16, n as u16)));
        }
    }

    #[test]
    fn pulse_run_completes_the_remainder_and_rejects_when_done() {
        let (m, n, k) = (2usize, 2usize, 6usize);
        let (a, b) = (pattern(m * k, 7), pattern(n * k, 8));
        let tail = [insn(PULSE_MAC, 0), insn(PULSE_MAC, 0), insn(PULSE_RUN, 0), insn(PULSE_RUN, 0)];
        let mut vm = staged_vm(m, n, k, &a, &b, &tail, big());
        step_ok(&mut vm);
        step_ok(&mut vm);
        let c0 = vm.account.cycles;
        step_ok(&mut vm); // 4 remaining pulses at 1 + ⌈4/16⌉ = 2 each
        assert_eq!(vm.account.cycles - c0, 4 * 2);
        assert_eq!(vm.xl_sys.tile_acc, host_matmul(m, n, k, &a, &b));
        assert_illegal(&mut vm, "pulse_run with k_ctr == K");
    }

    #[test]
    fn pulse_run_budget_overrun_performs_no_pulse() {
        let (m, n, k) = (2usize, 2usize, 4usize);
        let (a, b) = (pattern(m * k, 9), pattern(n * k, 10));
        let mut probe = staged_vm(m, n, k, &a, &b, &[insn(PULSE_RUN, 0)], big());
        let used = probe.account.cycles;
        // pulse_run costs 4 · (1 + 1) = 8; allow only 7 beyond what staging used.
        let mut vm = staged_vm(m, n, k, &a, &b, &[insn(PULSE_RUN, 0)], ResourceBudget::new(used + 7, 8, 1));
        let pc = vm.pc;
        assert_eq!(vm.step(), Ok(Some(ExitReason::BudgetExceeded)));
        assert_eq!(vm.pc, pc, "pc unchanged");
        assert_eq!(vm.xl_sys.k_ctr, 0, "no pulse performed");
        assert!(vm.xl_sys.tile_acc.iter().all(|&v| v == 0));
        assert_eq!(vm.account.cycles, used + 8, "over-limit total kept, as for every surcharge");
        // Exactly enough runs.
        step_ok(&mut probe);
        assert_eq!(probe.account.cycles, used + 8);
    }

    #[test]
    fn atomic_add_c_accumulates_into_ram_and_k_tiles_past_k_max() {
        // K = 96 > K_MAX (64): two epochs of 48, accumulated into C with atomic_add_c.
        let (m, n, k_total, k_tile) = (3usize, 5usize, 96usize, 48usize);
        assert!(k_total > K_MAX as usize);
        let (a, b) = (pattern(m * k_total, 11), pattern(n * k_total, 12));
        let want = host_matmul(m, n, k_total, &a, &b);

        // Seed C with a nonzero base to prove it is read-modify-write.
        let base: Vec<i32> = (0..(m * n) as i32).map(|i| i * 1000 - 7000).collect();
        let mut got_from_vm: Option<Vec<i32>> = None;
        let mut carried_mem: Option<Vec<u8>> = None;
        for half in 0..2usize {
            let ak: Vec<i8> = (0..m)
                .flat_map(|r| a[r * k_total + half * k_tile..r * k_total + (half + 1) * k_tile].to_vec())
                .collect();
            let bk: Vec<i8> = (0..n)
                .flat_map(|c| b[c * k_total + half * k_tile..c * k_total + (half + 1) * k_tile].to_vec())
                .collect();
            let tail = [insn(PULSE_RUN, 0), insn(ATOMIC_ADD_C, 2)];
            let mut vm = staged_vm(m, n, k_tile, &ak, &bk, &tail, big());
            // C carries over between epochs (same guest RAM image in a real two-epoch program).
            match &carried_mem {
                None => {
                    for (i, v) in base.iter().enumerate() {
                        vm.mem[C + 4 * i..C + 4 * i + 4].copy_from_slice(&v.to_le_bytes());
                    }
                }
                Some(prev) => vm.mem[C..C + 4 * m * n].copy_from_slice(&prev[..4 * m * n]),
            }
            step_ok(&mut vm); // pulse_run
            put_desc(&mut vm, C as u32, (m * n) as u32, 0, 4);
            let c0 = vm.account.cycles;
            step_ok(&mut vm); // atomic_add_c
            assert_eq!(vm.account.cycles - c0, 1 + atomic_add_surcharge(m as u16, n as u16));
            assert_eq!(atomic_add_surcharge(m as u16, n as u16), 2 * (15u64).div_ceil(4));
            let c = read_c(&vm, m * n);
            carried_mem = Some(vm.mem[C..C + 4 * m * n].to_vec());
            got_from_vm = Some(c);
        }
        let got = got_from_vm.unwrap();
        let expect: Vec<i32> = want.iter().zip(&base).map(|(w, b0)| w + b0).collect();
        assert_eq!(got, expect, "C = base + A·B over K = 96 via two K=48 epochs");
    }

    #[test]
    fn atomic_add_c_wraps_and_validates_descriptor() {
        let tail = [insn(PULSE_MAC, 0), insn(ATOMIC_ADD_C, 2)];
        let (a, b) = (alloc::vec![3i8], alloc::vec![5i8]);
        // wrapping add: C[0] = i32::MAX; + 15
        let mut vm = staged_vm(1, 1, 1, &a, &b, &tail, big());
        step_ok(&mut vm);
        vm.mem[C..C + 4].copy_from_slice(&i32::MAX.to_le_bytes());
        put_desc(&mut vm, C as u32, 1, 0, 4);
        step_ok(&mut vm);
        assert_eq!(read_c(&vm, 1), alloc::vec![i32::MAX.wrapping_add(15)]);
        // bad descriptors ⇒ MemOob; preconditions ⇒ illegal.
        for (len, width, base) in [(2u32, 4u32, C as u32), (1, 1, C as u32), (1, 4, 4094), (1, 4, 0xffff_fffe)] {
            let mut vm = staged_vm(1, 1, 1, &a, &b, &tail, big());
            step_ok(&mut vm);
            put_desc(&mut vm, base, len, 0, width);
            assert_eq!(vm.step(), Err(FaultKind::MemOob), "{len},{width},{base:#x}");
        }
        let mut vm = staged_vm(1, 1, 1, &a, &b, &[insn(ATOMIC_ADD_C, 2)], big());
        put_desc(&mut vm, C as u32, 1, 0, 4);
        assert_illegal(&mut vm, "atomic_add_c before all pulses");
    }

    #[test]
    fn atomic_add_c_surcharge_overrun_is_budget_exceeded() {
        let (a, b) = (alloc::vec![1i8; 4], alloc::vec![1i8; 4]);
        let tail = [insn(PULSE_RUN, 0), insn(ATOMIC_ADD_C, 2)];
        let probe = staged_vm(2, 2, 2, &a[..4], &b[..4], &tail, big());
        let used = probe.account.cycles;
        // pulse_run: 2·(1+1) = 4; atomic_add_c: 1 + 2·⌈4/4⌉ = 3 ⇒ need used + 7; give used + 6.
        let mut vm = staged_vm(2, 2, 2, &a[..4], &b[..4], &tail, ResourceBudget::new(used + 6, 8, 1));
        step_ok(&mut vm);
        put_desc(&mut vm, C as u32, 4, 0, 4);
        let pc = vm.pc;
        assert_eq!(vm.step(), Ok(Some(ExitReason::BudgetExceeded)));
        assert_eq!(vm.pc, pc);
        assert_eq!(read_c(&vm, 4), alloc::vec![0; 4], "no write after a surcharge overrun");
    }

    #[test]
    fn zeroize_wipes_draft_state_and_keeps_tariff() {
        let prog = [insn(CFG_TILE, 1), insn(SYNC_TILE, 0), insn(HALT_TILE, 0)];
        let mut vm = draft_vm(&prog, big());
        put_cfg(&mut vm, 2, 2, 2);
        for _ in 0..3 {
            step_ok(&mut vm);
        }
        assert!(vm.xl_sys.halted && vm.xl_sys.sync_gen == 1);
        vm.zeroize();
        assert_eq!(vm.xl_sys, XlSysState::default());
        assert_eq!(vm.tariff, BilTariff::XlDraft, "tariff is configuration, not residue");
    }

    /// End to end through `run()`: a guest program that K-tiles with `pulse_run`/`atomic_add_c`
    /// and halts. Artifact is bound to the draft tariff id.
    #[test]
    fn run_through_ebreak_binds_draft_tariff_id() {
        let prog = [insn(CFG_TILE, 1), EBREAK];
        let mut vm = draft_vm(&prog, big());
        put_cfg(&mut vm, 1, 1, 1);
        let r = vm.run();
        assert_eq!(r.exit, ExitReason::Halt);
        let bytes = crate::bilisa::digest::bilisa_artifact_bytes_tariff(&r, BilTariff::XlDraft);
        assert_eq!(&bytes[13..15], &0xD002u16.to_le_bytes());
    }
}
