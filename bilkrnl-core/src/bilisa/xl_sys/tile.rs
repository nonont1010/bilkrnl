//! XL_SYS int8×int8→i32 tile, `bilisa/2` `tariff_id = 2` (`docs/isa/xl-sys.md` M3).
//!
//! Every behavior here is normative in the doc; keep the C twin (`softcpu/qemu/bil_bilisa.c`,
//! `exec_xl_sys_tile`) in lockstep. Op order inside each handler is part of the contract:
//! state preconditions → surcharge → descriptor read/validation → element access → state commit.

use alloc::vec::Vec;

use super::OP_CUSTOM2;
use crate::bilisa::BilVm;
use crate::budget::BudgetError;
use crate::isa::{ExitReason, FaultKind};

pub(super) const CFG_TILE: u32 = 0b1000001;
pub(super) const LOAD_ROW_A: u32 = 0b1000010;
pub(super) const LOAD_COL_B: u32 = 0b1000011;
pub(super) const PULSE_MAC: u32 = 0b1000100;
pub(super) const STORE_SLICE_C: u32 = 0b1000110;

/// Tile dimension limits (`M`, `N` ≤ 16; `K` ≤ 64 ⇒ `|acc| ≤ 2^20`, i32 cannot overflow).
pub const M_MAX: u16 = 16;
pub const N_MAX: u16 = 16;
pub const K_MAX: u16 = 64;
/// `operand_kind` of the only M3 tile: int8 × int8 → i32.
pub const OPERAND_KIND_S8S8S32: u32 = 1;

/// int8 elements per ingest beat.
pub const INGEST_BEAT_ELEMS: u64 = 4;
/// Processing elements fired per `pulse_mac` beat (a tariff constant, not the physical width).
pub const PE_LANES: u64 = 16;
/// i32 words per `store_slice_c` beat.
pub const STORE_BEAT_WORDS: u64 = 4;

/// Extra cycles of `load_row_a` / `load_col_b` for row length `k`.
pub const fn ingest_surcharge(k: u16) -> u64 {
    (k as u64).div_ceil(INGEST_BEAT_ELEMS)
}

/// Extra cycles of one `pulse_mac` on an `m×n` tile.
pub const fn pulse_surcharge(m: u16, n: u16) -> u64 {
    (m as u64 * n as u64).div_ceil(PE_LANES)
}

/// Extra cycles of `store_slice_c` on an `m×n` tile.
pub const fn store_surcharge(m: u16, n: u16) -> u64 {
    (m as u64 * n as u64).div_ceil(STORE_BEAT_WORDS)
}

/// Cycles of one full tile epoch's tile ops (`cfg`, `m` rows, `n` cols, `k` pulses, one store);
/// the closed form `T(M,N,K)` of the doc (guest glue and `bil.out_buf` not included).
pub const fn epoch_cycles(m: u16, n: u16, k: u16) -> u64 {
    1 + (m as u64 + n as u64) * (1 + ingest_surcharge(k))
        + k as u64 * (1 + pulse_surcharge(m, n))
        + (1 + store_surcharge(m, n))
}

pub(super) fn illegal() -> FaultKind {
    FaultKind::IllegalOpcode(OP_CUSTOM2)
}

/// Charge `extra` cycles; `Some(BudgetExceeded)` if that overruns `max_cycles`.
pub(super) fn surcharge(vm: &mut BilVm, extra: u64) -> Option<ExitReason> {
    if extra == 0 {
        return None;
    }
    match vm.account.charge_cycles(extra, &vm.budget) {
        Ok(()) => None,
        Err(BudgetError::CyclesExceeded { .. }) => Some(ExitReason::BudgetExceeded),
        Err(_) => unreachable!(),
    }
}

pub(super) struct Desc {
    pub(super) base: u32,
    pub(super) len_elems: u32,
    pub(super) stride_bytes: u32,
    pub(super) width_bytes: u32,
}

/// Four LE word loads at `d+0, d+4, d+8, d+12` (the RV32I `LW` path).
pub(super) fn read_desc(vm: &mut BilVm, d: u32) -> Result<Desc, FaultKind> {
    let mut w = [0u32; 4];
    for (i, slot) in w.iter_mut().enumerate() {
        let a = d.checked_add(4 * i as u32).ok_or(FaultKind::MemOob)?;
        *slot = vm.load_word(a)?;
    }
    Ok(Desc {
        base: w[0],
        len_elems: w[1],
        stride_bytes: w[2],
        width_bytes: w[3],
    })
}

pub(super) fn elem_addr(base: u32, i: u32, stride: u32) -> Result<u32, FaultKind> {
    i.checked_mul(stride)
        .and_then(|o| base.checked_add(o))
        .ok_or(FaultKind::MemOob)
}

pub(super) fn step(
    vm: &mut BilVm,
    funct7: u32,
    rs1: usize,
) -> Result<Option<ExitReason>, FaultKind> {
    match funct7 {
        CFG_TILE => cfg_tile(vm, rs1),
        LOAD_ROW_A => ingest(vm, rs1, true),
        LOAD_COL_B => ingest(vm, rs1, false),
        PULSE_MAC => pulse_mac(vm),
        STORE_SLICE_C => store_slice_c(vm, rs1),
        // drain_acc, sync/zero/halt/atomic, unknown: illegal under tariff_id = 2.
        _ => Err(illegal()),
    }
}

fn cfg_tile(vm: &mut BilVm, rs1: usize) -> Result<Option<ExitReason>, FaultKind> {
    let d = vm.reg_read(rs1);
    let mut w = [0u32; 4];
    for (i, slot) in w.iter_mut().enumerate() {
        let a = d.checked_add(4 * i as u32).ok_or(FaultKind::MemOob)?;
        *slot = vm.load_word(a)?;
    }
    let (m, n) = (w[0] as u16, (w[0] >> 16) as u16);
    let (k, accum_w_bits) = (w[1] as u16, (w[1] >> 16) as u16);
    if !(1..=M_MAX).contains(&m)
        || !(1..=N_MAX).contains(&n)
        || !(1..=K_MAX).contains(&k)
        || accum_w_bits != 32
        || w[2] != OPERAND_KIND_S8S8S32
        || w[3] != 0
    {
        return Err(illegal());
    }
    // cfg surcharge is 0 (covered by the base cycle). Fresh epoch.
    let st = &mut vm.xl_sys;
    st.wipe();
    st.m = m;
    st.n = n;
    st.k = k;
    st.accum_w_bits = accum_w_bits;
    st.a_stage = alloc::vec![0i8; m as usize * k as usize];
    st.b_stage = alloc::vec![0i8; n as usize * k as usize];
    st.tile_acc = alloc::vec![0i32; m as usize * n as usize];
    st.configured = true;
    Ok(None)
}

fn ingest(vm: &mut BilVm, rs1: usize, is_row: bool) -> Result<Option<ExitReason>, FaultKind> {
    let st = &vm.xl_sys;
    // A pulse needs full staging, so once pulsing has begun every slot is taken: ingest after the
    // first pulse is the same port-conflict fault as a duplicate ingest.
    let slot_free = if is_row { st.rows < st.m } else { st.cols < st.n };
    if !st.configured || !slot_free {
        return Err(illegal());
    }
    let k = st.k;
    if let Some(exit) = surcharge(vm, ingest_surcharge(k)) {
        return Ok(Some(exit));
    }
    let desc = read_desc(vm, vm.reg_read(rs1))?;
    if desc.len_elems != k as u32 || desc.width_bytes != 1 {
        return Err(FaultKind::MemOob);
    }
    let stride = if desc.stride_bytes == 0 { 1 } else { desc.stride_bytes };
    let mut elems: Vec<i8> = Vec::with_capacity(k as usize);
    for i in 0..k as u32 {
        let a = elem_addr(desc.base, i, stride)?;
        elems.push(vm.load_u8(a)? as u8 as i8);
    }
    // All K elements read: commit.
    let st = &mut vm.xl_sys;
    let (stage, idx) = if is_row {
        (&mut st.a_stage, &mut st.rows)
    } else {
        (&mut st.b_stage, &mut st.cols)
    };
    let off = *idx as usize * k as usize;
    stage[off..off + k as usize].copy_from_slice(&elems);
    *idx += 1;
    Ok(None)
}

fn pulse_mac(vm: &mut BilVm) -> Result<Option<ExitReason>, FaultKind> {
    let st = &vm.xl_sys;
    if !st.configured || st.rows != st.m || st.cols != st.n || st.k_ctr >= st.k {
        return Err(illegal());
    }
    let (m, n) = (st.m, st.n);
    if let Some(exit) = surcharge(vm, pulse_surcharge(m, n)) {
        return Ok(Some(exit));
    }
    mac_one(&mut vm.xl_sys);
    Ok(None)
}

/// One `k` slice of the MAC array (`k = k_ctr`), then `k_ctr += 1`. Shared with the DRAFT
/// `sys.pulse_run`; preconditions and the surcharge are the caller's.
pub(super) fn mac_one(st: &mut super::XlSysState) {
    let (m, n, k, kk) = (st.m as usize, st.n as usize, st.k as usize, st.k_ctr as usize);
    for mi in 0..m {
        let a = st.a_stage[mi * k + kk] as i32;
        for ni in 0..n {
            let b = st.b_stage[ni * k + kk] as i32;
            let acc = &mut st.tile_acc[mi * n + ni];
            *acc = acc.wrapping_add(a.wrapping_mul(b));
        }
    }
    st.k_ctr += 1;
    st.pulse_ctr = st.k_ctr as u64;
}

fn store_slice_c(vm: &mut BilVm, rs1: usize) -> Result<Option<ExitReason>, FaultKind> {
    let st = &vm.xl_sys;
    if !st.configured || st.k_ctr != st.k {
        return Err(illegal());
    }
    let (m, n) = (st.m, st.n);
    if let Some(exit) = surcharge(vm, store_surcharge(m, n)) {
        return Ok(Some(exit));
    }
    let desc = read_desc(vm, vm.reg_read(rs1))?;
    let count = m as u32 * n as u32;
    if desc.len_elems != count || desc.width_bytes != 4 {
        return Err(FaultKind::MemOob);
    }
    let stride = if desc.stride_bytes == 0 { 4 } else { desc.stride_bytes };
    for i in 0..count {
        let a = elem_addr(desc.base, i, stride)?;
        let v = vm.xl_sys.tile_acc[i as usize];
        vm.store_bytes(a, &v.to_le_bytes())?;
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::super::XlSysState;
    use super::*;
    use crate::bilisa::{BilPath, BilTariff};
    use crate::budget::ResourceBudget;
    use crate::cap::Cap;

    const OP: u32 = 0x5b;
    const DRAIN_ACC: u32 = 0b1000101;
    // Code lives below 0x200 (up to 128 insns); data above.
    const CFG: usize = 0x200; // tile cfg
    const DESC: usize = 0x240; // operand descriptor scratch
    const A: usize = 0x300; // A matrix (row-major M×K)
    const B: usize = 0x400; // B matrix (row-major K×N)
    const C: usize = 0x500; // C matrix (M×N i32)

    fn insn(funct7: u32, rs1: u32) -> u32 {
        (funct7 << 25) | (rs1 << 15) | OP
    }

    fn vm_with(prog: &[u32], budget: ResourceBudget) -> BilVm {
        let code: Vec<u8> = prog.iter().flat_map(|w| w.to_le_bytes()).collect();
        let mut vm = BilVm::new_v2_tariff2(&code, 0, budget, Cap::Compute).expect("new");
        vm.x[1] = CFG as u32;
        vm.x[2] = DESC as u32;
        vm
    }

    fn big() -> ResourceBudget {
        ResourceBudget::new(10_000, 8, 1)
    }

    fn put32(vm: &mut BilVm, at: usize, v: u32) {
        vm.mem[at..at + 4].copy_from_slice(&v.to_le_bytes());
    }

    fn put_cfg(vm: &mut BilVm, m: u16, n: u16, k: u16, accum: u16, kind: u32, rsv: u32) {
        put32(vm, CFG, m as u32 | (n as u32) << 16);
        put32(vm, CFG + 4, k as u32 | (accum as u32) << 16);
        put32(vm, CFG + 8, kind);
        put32(vm, CFG + 12, rsv);
    }

    fn put_desc(vm: &mut BilVm, base: u32, len: u32, stride: u32, width: u32) {
        for (i, v) in [base, len, stride, width].into_iter().enumerate() {
            put32(vm, DESC + 4 * i, v);
        }
    }

    /// Under `bilisa/2` an undefined/illegal encoding reports `IllegalInsn(word)` (pc unchanged).
    fn assert_illegal(vm: &mut BilVm, what: impl core::fmt::Display) {
        let word = vm.fetch_insn().expect("fetch");
        assert_eq!(vm.step(), Err(FaultKind::IllegalInsn(word)), "{what}");
    }

    fn step_ok(vm: &mut BilVm) {
        assert_eq!(vm.step(), Ok(None));
    }

    /// Host-side reference matmul: `C[m][n] = Σ_k A[m][k]·B[k][n]` in i64, then i32.
    fn ref_matmul(a: &[i8], b: &[i8], m: usize, n: usize, k: usize) -> Vec<i32> {
        let mut c = Vec::new();
        for mi in 0..m {
            for ni in 0..n {
                let s: i64 = (0..k)
                    .map(|ki| a[mi * k + ki] as i64 * b[ki * n + ni] as i64)
                    .sum();
                c.push(s as i32);
            }
        }
        c
    }

    /// Drive a whole tile epoch via direct `step`s (descriptors written between steps).
    fn run_epoch(m: u16, n: u16, k: u16, a: &[i8], b: &[i8]) -> (BilVm, u64) {
        let (mu, nu, ku) = (m as usize, n as usize, k as usize);
        let mut prog = alloc::vec![insn(CFG_TILE, 1)];
        prog.extend(core::iter::repeat(insn(LOAD_ROW_A, 2)).take(mu));
        prog.extend(core::iter::repeat(insn(LOAD_COL_B, 2)).take(nu));
        prog.extend(core::iter::repeat(insn(PULSE_MAC, 0)).take(ku));
        prog.push(insn(STORE_SLICE_C, 2));
        let mut vm = vm_with(&prog, big());
        for (i, v) in a.iter().enumerate() {
            vm.mem[A + i] = *v as u8;
        }
        for (i, v) in b.iter().enumerate() {
            vm.mem[B + i] = *v as u8;
        }
        put_cfg(&mut vm, m, n, k, 32, 1, 0);
        step_ok(&mut vm);
        for r in 0..mu {
            put_desc(&mut vm, (A + r * ku) as u32, k as u32, 0, 1);
            step_ok(&mut vm);
        }
        for c in 0..nu {
            put_desc(&mut vm, (B + c) as u32, k as u32, n as u32, 1);
            step_ok(&mut vm);
        }
        for _ in 0..ku {
            step_ok(&mut vm);
        }
        put_desc(&mut vm, C as u32, (mu * nu) as u32, 0, 4);
        step_ok(&mut vm);
        let cycles = vm.account.cycles;
        (vm, cycles)
    }

    fn read_c(vm: &BilVm, count: usize) -> Vec<i32> {
        (0..count)
            .map(|i| i32::from_le_bytes(vm.mem[C + 4 * i..C + 4 * i + 4].try_into().unwrap()))
            .collect()
    }

    #[test]
    fn tile_matches_reference_matmul_including_int8_extremes() {
        let (m, n, k) = (3usize, 2usize, 5usize);
        let a: Vec<i8> = alloc::vec![
            -128, -128, 127, 0, 1, //
            127, -1, -128, 5, -7, //
            0, 0, 0, 0, 0,
        ];
        let b: Vec<i8> = alloc::vec![
            -128, 127, //
            -128, -128, //
            127, 127, //
            3, -3, //
            -1, 1,
        ];
        let (vm, _) = run_epoch(m as u16, n as u16, k as u16, &a, &b);
        let want = ref_matmul(&a, &b, m, n, k);
        assert_eq!(read_c(&vm, m * n), want);
        // (-128)(-128) + (-128)(-128) + 127·127 + 0 + (1)(-1)
        assert_eq!(want[0], 16384 + 16384 + 16129 - 1);
        assert_eq!(vm.xl_sys.pulse_ctr, k as u64);
    }

    #[test]
    fn max_tile_extreme_does_not_overflow_i32() {
        let (m, n, k) = (16usize, 16usize, 64usize);
        let a = alloc::vec![-128i8; m * k];
        let b = alloc::vec![-128i8; k * n];
        let (mu, nu, ku) = (m, n, k);
        let mut prog = alloc::vec![insn(CFG_TILE, 1)];
        prog.extend(core::iter::repeat(insn(LOAD_ROW_A, 2)).take(mu));
        prog.extend(core::iter::repeat(insn(LOAD_COL_B, 2)).take(nu));
        prog.extend(core::iter::repeat(insn(PULSE_MAC, 0)).take(ku));
        let mut vm = vm_with(&prog, ResourceBudget::new(100_000, 8, 2));
        let (abase, bbase) = (0x800usize, 0xc00usize);
        for i in 0..a.len() {
            vm.mem[abase + i] = a[i] as u8;
            vm.mem[bbase + i] = b[i] as u8;
        }
        put_cfg(&mut vm, 16, 16, 64, 32, 1, 0);
        step_ok(&mut vm);
        for r in 0..mu {
            put_desc(&mut vm, (abase + r * ku) as u32, 64, 1, 1);
            step_ok(&mut vm);
        }
        for c in 0..nu {
            put_desc(&mut vm, (bbase + c) as u32, 64, n as u32, 1);
            step_ok(&mut vm);
        }
        for _ in 0..ku {
            step_ok(&mut vm);
        }
        assert!(vm.xl_sys.tile_acc.iter().all(|&v| v == 64 * 128 * 128));
        // cfg + 32 ingests (⌈64/4⌉ = 16 extra each) + 64 pulses (⌈256/16⌉ = 16 extra each).
        assert_eq!(vm.account.cycles, 1 + 32 * 17 + 64 * 17);
    }

    #[test]
    fn cycles_follow_closed_form_and_per_op_surcharge() {
        let (m, n, k) = (2u16, 3u16, 4u16);
        let a = alloc::vec![1i8; 8];
        let b = alloc::vec![1i8; 12];
        let (_, cycles) = run_epoch(m, n, k, &a, &b);
        assert_eq!(epoch_cycles(m, n, k), 22);
        assert_eq!(cycles, 22);
        // Spot-check other shapes against the closed form.
        for (m, n, k) in [(1u16, 1u16, 1u16), (16, 16, 64), (5, 7, 9), (4, 4, 4)] {
            let mu = m as usize;
            let ku = k as usize;
            let nu = n as usize;
            let want = 1
                + (mu + nu) as u64 * (1 + (ku as u64).div_ceil(4))
                + ku as u64 * (1 + ((mu * nu) as u64).div_ceil(16))
                + 1
                + ((mu * nu) as u64).div_ceil(4);
            assert_eq!(epoch_cycles(m, n, k), want, "{m}x{n}x{k}");
        }
        assert_eq!(ingest_surcharge(1), 1);
        assert_eq!(ingest_surcharge(4), 1);
        assert_eq!(ingest_surcharge(5), 2);
        assert_eq!(pulse_surcharge(4, 4), 1);
        assert_eq!(pulse_surcharge(4, 5), 2);
        assert_eq!(store_surcharge(2, 2), 1);
        assert_eq!(store_surcharge(2, 3), 2);
    }

    #[test]
    fn strided_a_row_and_dense_default_stride() {
        // A row stored with stride 2 (interleaved with junk), B col dense (stride 0 ⇒ 1).
        let prog = [
            insn(CFG_TILE, 1),
            insn(LOAD_ROW_A, 2),
            insn(LOAD_COL_B, 2),
            insn(PULSE_MAC, 0),
            insn(PULSE_MAC, 0),
            insn(STORE_SLICE_C, 2),
        ];
        let mut vm = vm_with(&prog, big());
        put_cfg(&mut vm, 1, 1, 2, 32, 1, 0);
        vm.mem[A] = 3;
        vm.mem[A + 1] = 0x77; // junk
        vm.mem[A + 2] = (-4i8) as u8;
        vm.mem[B] = 5;
        vm.mem[B + 1] = 6;
        step_ok(&mut vm);
        put_desc(&mut vm, A as u32, 2, 2, 1);
        step_ok(&mut vm);
        put_desc(&mut vm, B as u32, 2, 0, 1);
        step_ok(&mut vm);
        step_ok(&mut vm);
        step_ok(&mut vm);
        put_desc(&mut vm, C as u32, 1, 0, 4);
        step_ok(&mut vm);
        assert_eq!(read_c(&vm, 1), [3 * 5 + (-4) * 6]);
    }

    #[test]
    fn store_with_stride_scatters_elements() {
        let prog = [
            insn(CFG_TILE, 1),
            insn(LOAD_ROW_A, 2),
            insn(LOAD_ROW_A, 2),
            insn(LOAD_COL_B, 2),
            insn(PULSE_MAC, 0),
            insn(STORE_SLICE_C, 2),
        ];
        let mut vm = vm_with(&prog, big());
        put_cfg(&mut vm, 2, 1, 1, 32, 1, 0);
        vm.mem[A] = 2;
        vm.mem[A + 1] = 3;
        vm.mem[B] = 10;
        step_ok(&mut vm);
        put_desc(&mut vm, A as u32, 1, 0, 1);
        step_ok(&mut vm);
        put_desc(&mut vm, (A + 1) as u32, 1, 0, 1);
        step_ok(&mut vm);
        put_desc(&mut vm, B as u32, 1, 0, 1);
        step_ok(&mut vm);
        step_ok(&mut vm);
        put_desc(&mut vm, C as u32, 2, 16, 4);
        step_ok(&mut vm);
        assert_eq!(&vm.mem[C..C + 4], &20i32.to_le_bytes());
        assert_eq!(&vm.mem[C + 16..C + 20], &30i32.to_le_bytes());
    }

    #[test]
    fn cfg_validation_and_fresh_epoch() {
        let bad: [(u16, u16, u16, u16, u32, u32); 9] = [
            (0, 1, 1, 32, 1, 0),
            (17, 1, 1, 32, 1, 0),
            (1, 0, 1, 32, 1, 0),
            (1, 17, 1, 32, 1, 0),
            (1, 1, 0, 32, 1, 0),
            (1, 1, 65, 32, 1, 0),
            (1, 1, 1, 16, 1, 0),
            (1, 1, 1, 32, 2, 0),
            (1, 1, 1, 32, 1, 1),
        ];
        for (m, n, k, accum, kind, rsv) in bad {
            let mut vm = vm_with(&[insn(CFG_TILE, 1)], big());
            put_cfg(&mut vm, m, n, k, accum, kind, rsv);
            assert_illegal(&mut vm, "{m},{n},{k},{accum},{kind},{rsv}");
            assert!(!vm.xl_sys.configured);
        }
        // max dims accepted
        let mut vm = vm_with(&[insn(CFG_TILE, 1)], big());
        put_cfg(&mut vm, 16, 16, 64, 32, 1, 0);
        step_ok(&mut vm);
        assert_eq!((vm.xl_sys.m, vm.xl_sys.n, vm.xl_sys.k), (16, 16, 64));

        // Re-cfg wipes staging and accumulators.
        let prog = [
            insn(CFG_TILE, 1),
            insn(LOAD_ROW_A, 2),
            insn(LOAD_COL_B, 2),
            insn(PULSE_MAC, 0),
            insn(CFG_TILE, 1),
        ];
        let mut vm = vm_with(&prog, big());
        put_cfg(&mut vm, 1, 1, 1, 32, 1, 0);
        vm.mem[A] = 9;
        vm.mem[B] = 9;
        step_ok(&mut vm);
        put_desc(&mut vm, A as u32, 1, 0, 1);
        step_ok(&mut vm);
        put_desc(&mut vm, B as u32, 1, 0, 1);
        step_ok(&mut vm);
        step_ok(&mut vm);
        assert_eq!(vm.xl_sys.tile_acc, [81]);
        step_ok(&mut vm);
        assert_eq!(vm.xl_sys.tile_acc, [0]);
        assert_eq!((vm.xl_sys.rows, vm.xl_sys.cols, vm.xl_sys.k_ctr), (0, 0, 0));
        assert_eq!(vm.xl_sys.pulse_ctr, 0);
        assert!(vm.xl_sys.a_stage.iter().all(|&v| v == 0));
    }

    #[test]
    fn cfg_unreadable_is_mem_oob_before_validation() {
        let mut vm = vm_with(&[insn(CFG_TILE, 1)], big());
        vm.x[1] = 4090; // [4090, 4094) fine, +8 straddles the 4096-byte arena
        assert_eq!(vm.step(), Err(FaultKind::MemOob));
    }

    #[test]
    fn preconditions_fault_illegal_and_pay_only_the_base_cycle() {
        // Unconfigured everything.
        for f7 in [LOAD_ROW_A, LOAD_COL_B, PULSE_MAC, STORE_SLICE_C] {
            let mut vm = vm_with(&[insn(f7, 2)], big());
            assert_illegal(&mut vm, "unconfigured {f7:#b}");
            assert_eq!(vm.account.cycles, 1);
        }
        // pulse before staging complete
        let mut vm = vm_with(&[insn(CFG_TILE, 1), insn(PULSE_MAC, 0)], big());
        put_cfg(&mut vm, 1, 1, 1, 32, 1, 0);
        step_ok(&mut vm);
        assert_illegal(&mut vm, "");
        assert_eq!(vm.account.cycles, 2);
        // store before all pulses
        let mut vm = vm_with(&[insn(CFG_TILE, 1), insn(STORE_SLICE_C, 2)], big());
        put_cfg(&mut vm, 1, 1, 1, 32, 1, 0);
        step_ok(&mut vm);
        assert_illegal(&mut vm, "");
        assert_eq!(vm.account.cycles, 2);
    }

    #[test]
    fn port_conflict_and_ingest_after_pulse_are_illegal() {
        let prog = [
            insn(CFG_TILE, 1),
            insn(LOAD_ROW_A, 2),
            insn(LOAD_ROW_A, 2), // M = 1: second row is a port conflict
            insn(LOAD_COL_B, 2),
            insn(LOAD_COL_B, 2), // N = 1
            insn(PULSE_MAC, 0),
            insn(LOAD_ROW_A, 2), // after first pulse (also: rows full)
        ];
        let mut vm = vm_with(&prog, big());
        put_cfg(&mut vm, 1, 1, 2, 32, 1, 0);
        step_ok(&mut vm);
        put_desc(&mut vm, A as u32, 2, 0, 1);
        step_ok(&mut vm);
        assert_illegal(&mut vm, ""); // 2nd row
        vm.pc += 4;
        step_ok(&mut vm);
        assert_illegal(&mut vm, ""); // 2nd col
        vm.pc += 4;
        step_ok(&mut vm); // pulse (k_ctr = 1 of 2)
        assert_illegal(&mut vm, ""); // ingest after pulse
    }

    #[test]
    fn pulse_needs_both_operands_and_store_needs_all_pulses() {
        // rows complete, cols missing / cols complete, rows missing.
        for load_rows in [true, false] {
            let f7 = if load_rows { LOAD_ROW_A } else { LOAD_COL_B };
            let mut vm = vm_with(&[insn(CFG_TILE, 1), insn(f7, 2), insn(PULSE_MAC, 0)], big());
            put_cfg(&mut vm, 1, 1, 1, 32, 1, 0);
            step_ok(&mut vm);
            put_desc(&mut vm, A as u32, 1, 0, 1);
            step_ok(&mut vm);
            assert_illegal(&mut vm, "pulse with one operand missing");
        }
        // store after only some of the K pulses
        let prog = [
            insn(CFG_TILE, 1),
            insn(LOAD_ROW_A, 2),
            insn(LOAD_COL_B, 2),
            insn(PULSE_MAC, 0),
            insn(STORE_SLICE_C, 2),
        ];
        let mut vm = vm_with(&prog, big());
        put_cfg(&mut vm, 1, 1, 2, 32, 1, 0);
        step_ok(&mut vm);
        put_desc(&mut vm, A as u32, 2, 0, 1);
        step_ok(&mut vm);
        step_ok(&mut vm);
        step_ok(&mut vm); // 1 of 2 pulses
        put_desc(&mut vm, C as u32, 1, 0, 4);
        assert_illegal(&mut vm, "store after 1 of 2 pulses");
    }

    #[test]
    fn per_op_cycles_match_closed_form_on_wider_tiles() {
        // 5×7×9: ⌈9/4⌉=3, ⌈35/16⌉=3, ⌈35/4⌉=9 ⇒ 1 + 12·4 + 9·4 + 10 = 95.
        let a = alloc::vec![2i8; 45];
        let b = alloc::vec![3i8; 63];
        let (vm, cycles) = run_epoch(5, 7, 9, &a, &b);
        assert_eq!(cycles, 95);
        assert_eq!(epoch_cycles(5, 7, 9), 95);
        assert_eq!(read_c(&vm, 35), alloc::vec![54i32; 35]);
        // One pulse on a 5×7 tile costs 1 + 3 (a flat-1 or 1-extra tariff would differ).
        let mut vm = vm_with(
            &[insn(CFG_TILE, 1), insn(LOAD_ROW_A, 2), insn(PULSE_MAC, 0)],
            big(),
        );
        put_cfg(&mut vm, 1, 1, 1, 32, 1, 0);
        vm.xl_sys.rows = 0;
        step_ok(&mut vm);
        // Fake full staging for a 5×7 tile to price one pulse in isolation.
        vm.xl_sys.m = 5;
        vm.xl_sys.n = 7;
        vm.xl_sys.rows = 5;
        vm.xl_sys.cols = 7;
        vm.xl_sys.a_stage = alloc::vec![0; 5];
        vm.xl_sys.b_stage = alloc::vec![0; 7];
        vm.xl_sys.tile_acc = alloc::vec![0; 35];
        vm.pc = 8;
        let before = vm.account.cycles;
        step_ok(&mut vm);
        assert_eq!(vm.account.cycles - before, 1 + 3);
    }

    #[test]
    fn extra_pulse_beyond_k_is_illegal() {
        let prog = [
            insn(CFG_TILE, 1),
            insn(LOAD_ROW_A, 2),
            insn(LOAD_COL_B, 2),
            insn(PULSE_MAC, 0),
            insn(PULSE_MAC, 0),
        ];
        let mut vm = vm_with(&prog, big());
        put_cfg(&mut vm, 1, 1, 1, 32, 1, 0);
        step_ok(&mut vm);
        put_desc(&mut vm, A as u32, 1, 0, 1);
        step_ok(&mut vm);
        step_ok(&mut vm);
        step_ok(&mut vm);
        assert_illegal(&mut vm, "");
        assert_eq!(vm.xl_sys.k_ctr, 1);
    }

    #[test]
    fn bad_operand_descriptors_are_mem_oob() {
        // ingest: len mismatch, wrong width
        for (len, width) in [(3u32, 1u32), (5, 1), (4, 4), (4, 2), (4, 0)] {
            let mut vm = vm_with(&[insn(CFG_TILE, 1), insn(LOAD_ROW_A, 2)], big());
            put_cfg(&mut vm, 1, 1, 4, 32, 1, 0);
            step_ok(&mut vm);
            put_desc(&mut vm, A as u32, len, 0, width);
            assert_eq!(vm.step(), Err(FaultKind::MemOob), "len {len} width {width}");
            assert_eq!(vm.xl_sys.rows, 0);
        }
        // ingest: element out of RAM (stride walks off the arena), stride overflow
        for (base, stride) in [
            (4094u32, 0u32),
            (0, 0xffff_ffff),
            (0xffff_fff0, 4),
            (100, 2000),
        ] {
            let mut vm = vm_with(&[insn(CFG_TILE, 1), insn(LOAD_ROW_A, 2)], big());
            put_cfg(&mut vm, 1, 1, 4, 32, 1, 0);
            step_ok(&mut vm);
            put_desc(&mut vm, base, 4, stride, 1);
            assert_eq!(vm.step(), Err(FaultKind::MemOob), "base {base:#x} stride {stride}");
            assert_eq!(vm.xl_sys.rows, 0, "all-or-nothing");
        }
        // base + i·stride wraps back into RAM (K = 2, i = 1 ⇒ address 0): checked ⇒ MemOob
        let mut vm = vm_with(&[insn(CFG_TILE, 1), insn(LOAD_ROW_A, 2)], big());
        put_cfg(&mut vm, 1, 1, 2, 32, 1, 0);
        step_ok(&mut vm);
        put_desc(&mut vm, 0x300, 2, 0xffff_fd00, 1);
        assert_eq!(vm.step(), Err(FaultKind::MemOob));
        assert_eq!(vm.xl_sys.rows, 0);
        // descriptor itself unreadable
        let mut vm = vm_with(&[insn(CFG_TILE, 1), insn(LOAD_ROW_A, 2)], big());
        put_cfg(&mut vm, 1, 1, 4, 32, 1, 0);
        step_ok(&mut vm);
        vm.x[2] = 4090;
        assert_eq!(vm.step(), Err(FaultKind::MemOob));
        // store: len mismatch, wrong width, OOB element
        for (len, width, base, stride) in [(2u32, 4u32, C as u32, 0u32), (1, 1, C as u32, 0), (1, 8, C as u32, 0), (1, 4, 4094, 0), (1, 4, 0xffff_fffe, 0)] {
            let prog = [
                insn(CFG_TILE, 1),
                insn(LOAD_ROW_A, 2),
                insn(LOAD_COL_B, 2),
                insn(PULSE_MAC, 0),
                insn(STORE_SLICE_C, 2),
            ];
            let mut vm = vm_with(&prog, big());
            put_cfg(&mut vm, 1, 1, 1, 32, 1, 0);
            step_ok(&mut vm);
            put_desc(&mut vm, A as u32, 1, 0, 1);
            step_ok(&mut vm);
            step_ok(&mut vm);
            step_ok(&mut vm);
            put_desc(&mut vm, base, len, stride, width);
            assert_eq!(vm.step(), Err(FaultKind::MemOob), "store {len},{width},{base:#x}");
        }
    }

    #[test]
    fn surcharge_overrun_is_budget_exceeded_with_pc_unchanged() {
        // cfg (1) + ingest base (1) + ingest surcharge ⌈8/4⌉ = 2 => 4 cycles; budget 3.
        let mut vm = vm_with(&[insn(CFG_TILE, 1), insn(LOAD_ROW_A, 2)], ResourceBudget::new(3, 8, 1));
        put_cfg(&mut vm, 1, 1, 8, 32, 1, 0);
        step_ok(&mut vm);
        put_desc(&mut vm, A as u32, 8, 0, 1);
        assert_eq!(vm.step(), Ok(Some(ExitReason::BudgetExceeded)));
        assert_eq!(vm.pc, 4, "pc unchanged");
        assert_eq!(vm.account.cycles, 4);
        assert_eq!(vm.xl_sys.rows, 0, "no side effect after the overrun");
        // Exactly at the limit still runs.
        let mut vm = vm_with(&[insn(CFG_TILE, 1), insn(LOAD_ROW_A, 2)], ResourceBudget::new(4, 8, 1));
        put_cfg(&mut vm, 1, 1, 8, 32, 1, 0);
        step_ok(&mut vm);
        put_desc(&mut vm, A as u32, 8, 0, 1);
        step_ok(&mut vm);
        assert_eq!(vm.account.cycles, 4);
        // Whole-VM run surfaces it as ExitReason::BudgetExceeded, not a fault.
        let prog = [insn(CFG_TILE, 1), insn(LOAD_ROW_A, 2), 0x0010_0073];
        let code: Vec<u8> = prog.iter().flat_map(|w| w.to_le_bytes()).collect();
        let mut vm = BilVm::new_v2_tariff2(&code, 0, ResourceBudget::new(3, 8, 1), Cap::Compute).unwrap();
        vm.x[1] = CFG as u32;
        vm.x[2] = DESC as u32;
        put_cfg(&mut vm, 1, 1, 8, 32, 1, 0);
        put_desc(&mut vm, A as u32, 8, 0, 1);
        assert_eq!(vm.run().exit, ExitReason::BudgetExceeded);
    }

    #[test]
    fn drain_acc_and_other_ops_are_illegal_under_tariff2() {
        for f7 in [DRAIN_ACC, 0b1000111, 0b1001000, 0b1001001, 0b1001010, 0b1111111, 0b1000000] {
            let mut vm = vm_with(&[insn(f7, 0)], big());
            assert_illegal(&mut vm, "{f7:#b}");
        }
        // funct3 != 0
        let mut vm = vm_with(&[insn(CFG_TILE, 1) | (1 << 12)], big());
        assert_illegal(&mut vm, "");
    }

    #[test]
    fn tariff1_is_untouched_tile_ops_stay_illegal_and_v1_scalar_runs() {
        for f7 in [LOAD_ROW_A, LOAD_COL_B, STORE_SLICE_C] {
            let code = insn(f7, 2).to_le_bytes();
            let mut vm = BilVm::new_v2(&code, 0, big(), Cap::Compute).unwrap();
            assert_eq!(vm.tariff, BilTariff::Flat1);
            assert_eq!(vm.step(), Err(FaultKind::IllegalInsn(insn(f7, 2))));
        }
        // V1 scalar stub still accepts a cfg with a nonzero reserved word and kind != 1.
        let code = insn(CFG_TILE, 1).to_le_bytes();
        let mut vm = BilVm::new_v2(&code, 0, big(), Cap::Compute).unwrap();
        vm.x[1] = CFG as u32;
        put_cfg(&mut vm, 2, 3, 4, 32, 0xdead, 0xbeef);
        // a_base = kind word; reserved ignored.
        assert_eq!(vm.step(), Ok(None));
        assert_eq!(vm.xl_sys.a_base, 0xdead);
    }

    #[test]
    fn xl_gfx_costs_flat_one_cycle_under_tariff2() {
        // gfx.pack_rgba8 x5, x1 on a lane descriptor.
        let word = (0b0000101u32 << 25) | (1 << 15) | (5 << 7) | 0x0b;
        for tariff2 in [false, true] {
            let code = word.to_le_bytes();
            let mut vm = if tariff2 {
                BilVm::new_v2_tariff2(&code, 0, big(), Cap::Compute).unwrap()
            } else {
                BilVm::new_v2(&code, 0, big(), Cap::Compute).unwrap()
            };
            vm.x[1] = 0x40;
            for (i, v) in [0x50u32, 4, 0, 4].into_iter().enumerate() {
                put32(&mut vm, 0x40 + 4 * i, v);
            }
            for i in 0..4 {
                put32(&mut vm, 0x50 + 4 * i, 1.0f32.to_bits());
            }
            step_ok(&mut vm);
            assert_eq!(vm.x[5], 0xffff_ffff);
            assert_eq!(vm.account.cycles, 1);
        }
    }

    #[test]
    fn zeroize_wipes_tile_state_and_keeps_tariff() {
        let (mut vm, _) = run_epoch(2, 2, 2, &[1, 2, 3, 4], &[5, 6, 7, 8]);
        assert!(vm.xl_sys.tile_acc.iter().any(|&v| v != 0));
        assert!(vm.xl_sys.a_stage.iter().any(|&v| v != 0));
        assert!(vm.xl_sys.b_stage.iter().any(|&v| v != 0));
        vm.zeroize();
        assert_eq!(vm.xl_sys, XlSysState::default());
        assert_eq!(vm.tariff, BilTariff::XlPulse, "tariff is configuration, not residue");
        assert!(vm.mem.iter().all(|&b| b == 0));
    }

    #[test]
    fn tariff2_constructors_and_path() {
        let vm = BilVm::new_v2_tariff2(&[], 0, big(), Cap::Compute).unwrap();
        assert_eq!(vm.path, BilPath::V2);
        assert_eq!(vm.tariff.id(), 2);
        assert_eq!(BilTariff::Flat1.id(), 1);
    }
}
