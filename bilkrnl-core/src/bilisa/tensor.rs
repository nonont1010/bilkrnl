//! `bilisa/2` `tariff_id = 2` tensor fixtures (3A M3): int8×int8→i32 tile jobs that emit the C
//! tile with `bil.out_buf` and ratify with `OutPred::Sha256Eq`.
//!
//! Each image is raw RV32I (entry `0`) built with the shared [`Asm`]: a tile epoch driven by
//! XL_SYS custom-2 ops (`docs/isa/xl-sys.md` M3), a `store_slice_c` of the accumulator tile into
//! guest RAM, one `bil.out_buf` of the `4·M·N` LE bytes, `bil.weaken Compute`, `EBREAK`.
//! Run them with [`super::workloads::run_v2_tariff2_with`] and ratify with
//! [`super::digest::bilisa_ratify_tariff`]`(.., BilTariff::XlPulse)`.
//!
//! Layout (all data offsets are guest arena offsets, ≤ 0x7ff so plain `addi` can name them):
//!
//! ```text
//! 0x000  code (< 0x100)
//! 0x100  tile cfg (16)            0x110  C descriptor (16)
//! 0x120  row descriptors A (16·M) then column descriptors B (16·N)
//!        A (M·K, row-major) · B (K·N, row-major) · C buffer (4·M·N)
//! ```
//!
//! Row descriptor `m` = `{A + m·K, K, 0 (dense), 1}`; column descriptor `n` =
//! `{B + n, K, N (stride), 1}` — the dense and the strided ingest path are both exercised.

use alloc::vec::Vec;

use crate::budget::ResourceBudget;
use crate::cap::Cap;
use crate::chamber::{OutPred, RatifySpec};
use crate::digest::sha256;
use crate::isa::ExitReason;

use super::workloads::Asm;

const OP_CUSTOM2: u32 = 0x5b;
const SYS_CFG_TILE: u32 = 0b1000001;
const SYS_LOAD_ROW_A: u32 = 0b1000010;
const SYS_LOAD_COL_B: u32 = 0b1000011;
const SYS_PULSE_MAC: u32 = 0b1000100;
const SYS_STORE_SLICE_C: u32 = 0b1000110;

const CODE_LIMIT: usize = 0x100;
const CFG: u32 = 0x100;
const C_DESC: u32 = 0x110;
const DESCS: u32 = 0x120;
/// Highest address `addi` from `x0` can name.
const ADDI_MAX: u32 = 2047;

fn sys(funct7: u32, rs1: u32) -> u32 {
    (funct7 << 25) | (rs1 << 15) | OP_CUSTOM2
}

/// Reference `C = A·B` (`A` row-major `m×k`, `B` row-major `k×n`) as LE i32 bytes, computed on
/// the host in i64 — independent of the VM, the source of every `Sha256Eq` expectation.
pub fn reference_c_bytes(m: usize, n: usize, k: usize, a: &[i8], b: &[i8]) -> Vec<u8> {
    assert_eq!(a.len(), m * k);
    assert_eq!(b.len(), k * n);
    let mut out = Vec::with_capacity(4 * m * n);
    for mi in 0..m {
        for ni in 0..n {
            let s: i64 = (0..k)
                .map(|ki| a[mi * k + ki] as i64 * b[ki * n + ni] as i64)
                .sum();
            out.extend_from_slice(&(s as i32).to_le_bytes());
        }
    }
    out
}

/// Build the tile-job image for operands `a` (`m×k`) and `b` (`k×n`).
pub fn fixture_s8_tile(m: u16, n: u16, k: u16, a: &[i8], b: &[i8]) -> (u32, Vec<u8>) {
    let (mu, nu, ku) = (m as usize, n as usize, k as usize);
    assert_eq!(a.len(), mu * ku);
    assert_eq!(b.len(), ku * nu);
    let rows = DESCS;
    let cols = rows + 16 * m as u32;
    let a_base = cols + 16 * n as u32;
    let b_base = a_base + (mu * ku) as u32;
    let c_buf = (b_base + (ku * nu) as u32 + 3) & !3;
    let end = c_buf + 4 * (mu * nu) as u32;
    assert!(
        c_buf <= ADDI_MAX && cols + 16 * n as u32 <= ADDI_MAX,
        "layout exceeds addi range"
    );

    let mut asm = Asm::new();
    let (rl, cl, pl) = (asm.label(), asm.label(), asm.label());
    asm.addi(1, 0, CFG as i32);
    asm.raw(sys(SYS_CFG_TILE, 1));
    asm.addi(2, 0, rows as i32);
    asm.addi(3, 0, cols as i32);
    asm.bind(rl);
    asm.raw(sys(SYS_LOAD_ROW_A, 2));
    asm.addi(2, 2, 16);
    asm.bne(2, 3, rl);
    asm.addi(2, 0, cols as i32);
    asm.addi(3, 0, a_base as i32);
    asm.bind(cl);
    asm.raw(sys(SYS_LOAD_COL_B, 2));
    asm.addi(2, 2, 16);
    asm.bne(2, 3, cl);
    asm.addi(4, 0, k as i32);
    asm.bind(pl);
    asm.raw(sys(SYS_PULSE_MAC, 0));
    asm.addi(4, 4, -1);
    asm.bne(4, 0, pl);
    asm.addi(2, 0, C_DESC as i32);
    asm.raw(sys(SYS_STORE_SLICE_C, 2));
    asm.addi(5, 0, c_buf as i32);
    asm.addi(6, 0, 4 * (mu * nu) as i32);
    asm.out_buf(5, 6);
    asm.weaken(Cap::Compute);
    asm.ebreak();
    let code = asm.finish();
    assert!(code.len() <= CODE_LIMIT, "code overruns data block");

    let mut img = alloc::vec![0u8; end as usize];
    img[..code.len()].copy_from_slice(&code);
    let put = |img: &mut Vec<u8>, at: u32, words: [u32; 4]| {
        for (i, w) in words.into_iter().enumerate() {
            let o = at as usize + 4 * i;
            img[o..o + 4].copy_from_slice(&w.to_le_bytes());
        }
    };
    // cfg: M|N<<16, K|accum<<16, operand_kind S8S8S32, reserved.
    put(
        &mut img,
        CFG,
        [m as u32 | (n as u32) << 16, k as u32 | 32 << 16, 1, 0],
    );
    put(&mut img, C_DESC, [c_buf, (mu * nu) as u32, 0, 4]);
    for r in 0..mu {
        put(
            &mut img,
            rows + 16 * r as u32,
            [a_base + (r * ku) as u32, k as u32, 0, 1],
        );
    }
    for c in 0..nu {
        put(
            &mut img,
            cols + 16 * c as u32,
            [b_base + c as u32, k as u32, n as u32, 1],
        );
    }
    for (i, v) in a.iter().enumerate() {
        img[a_base as usize + i] = *v as u8;
    }
    for (i, v) in b.iter().enumerate() {
        img[b_base as usize + i] = *v as u8;
    }
    (0, img)
}

/// Pass or fail twin (the fail twin changes one sealed operand byte only).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Twin {
    Pass,
    Fail,
}

/// One registered tile job.
#[derive(Clone, Copy, Debug)]
pub struct XlTileWorkload {
    /// Short name (`tile_small`, `tile_large`).
    pub name: &'static str,
    /// Registry / job name (`bilisa2_xl_<name>`).
    pub job: &'static str,
    pub m: u16,
    pub n: u16,
    pub k: u16,
    /// Ratify cycle ceiling (the pinned run is below it).
    pub max_cycles: u64,
    /// `0` = hand-written operands (see [`Self::operands`]); otherwise an xorshift seed.
    seed: u64,
}

/// Cycles of the guest glue around the tile ops in [`fixture_s8_tile`] images: `12 + 2(M+N+K)`
/// RV32I / custom-3 instructions at 1 cycle each (pointer setup, three loops, `out_buf`, tail).
pub const fn glue_cycles(m: u16, n: u16, k: u16) -> u64 {
    12 + 2 * (m as u64 + n as u64 + k as u64)
}

impl XlTileWorkload {
    /// Operands `(A, B)`; the fail twin differs from the pass twin in `A[0]` only.
    pub fn operands(&self, twin: Twin) -> (Vec<i8>, Vec<i8>) {
        let (mu, nu, ku) = (self.m as usize, self.n as usize, self.k as usize);
        let (mut a, b): (Vec<i8>, Vec<i8>) = if self.seed == 0 {
            // 2×4 · 4×3, hand-checkable: C[0][0] = -128·127 + 127·(-1) + 5·7 + (-3)·3 = -16357.
            (
                alloc::vec![-128, 127, 5, -3, 0, -1, 100, -100],
                alloc::vec![127, -128, 1, -1, 127, 2, 7, 0, -128, 3, -3, 9],
            )
        } else {
            let mut s = self.seed;
            let mut next = || {
                s ^= s >> 12;
                s ^= s << 25;
                s ^= s >> 27;
                (s.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 56) as u8 as i8
            };
            let mut a: Vec<i8> = (0..mu * ku).map(|_| next()).collect();
            let mut b: Vec<i8> = (0..ku * nu).map(|_| next()).collect();
            // Pin the int8 extremes regardless of the generator.
            a[0] = -128;
            b[0] = 127;
            a[mu * ku - 1] = -128;
            b[ku * nu - 1] = -128;
            (a, b)
        };
        assert_eq!((a.len(), b.len()), (mu * ku, ku * nu));
        if twin == Twin::Fail {
            a[0] = a[0].wrapping_add(1); // b[0] == 127 ≠ 0 ⇒ C[0][0] changes by 127
        }
        (a, b)
    }

    /// The sealed image for `twin`.
    pub fn image(&self, twin: Twin) -> (u32, Vec<u8>) {
        let (a, b) = self.operands(twin);
        fixture_s8_tile(self.m, self.n, self.k, &a, &b)
    }

    /// Host-reference `out` bytes (`4·M·N` LE i32) for `twin`.
    pub fn expected_out(&self, twin: Twin) -> Vec<u8> {
        let (a, b) = self.operands(twin);
        reference_c_bytes(self.m as usize, self.n as usize, self.k as usize, &a, &b)
    }

    /// `out` ceiling for the job: exactly the tile.
    pub fn max_out_bytes(&self) -> u32 {
        4 * self.m as u32 * self.n as u32
    }

    /// Run budget (one page; matches [`Self::spec`]).
    pub fn budget(&self) -> ResourceBudget {
        ResourceBudget::new(self.max_cycles, self.max_out_bytes(), 1)
    }

    /// `Sha256Eq` ratify spec for `twin`.
    pub fn spec(&self, twin: Twin) -> RatifySpec {
        RatifySpec {
            allowed_exits: &[ExitReason::Halt],
            max_cycles: self.max_cycles,
            max_out_bytes: self.max_out_bytes(),
            required_caps_ceiling: Cap::Compute,
            out_predicate: OutPred::Sha256Eq(sha256(&self.expected_out(twin))),
        }
    }

    pub fn spec_pass(&self) -> RatifySpec {
        self.spec(Twin::Pass)
    }

    /// Pinned `cycles` of a run: tile ops + guest glue.
    pub fn expected_cycles(&self) -> u64 {
        super::xl_sys::epoch_cycles(self.m, self.n, self.k) + glue_cycles(self.m, self.n, self.k)
    }
}

/// The registered tensor workloads, in `job_list` order.
pub const XL_TILE_WORKLOADS: [XlTileWorkload; 2] = [
    XlTileWorkload {
        name: "tile_small",
        job: "bilisa2_xl_tile_small",
        m: 2,
        n: 3,
        k: 4,
        max_cycles: 64,
        seed: 0,
    },
    XlTileWorkload {
        name: "tile_large",
        job: "bilisa2_xl_tile_large",
        m: 8,
        n: 8,
        k: 16,
        max_cycles: 320,
        seed: 0x4d33_5f58_4c5f_5438,
    },
];

/// Lookup by registry job name (`bilisa2_xl_<name>`).
pub fn xl_tile_workload(job: &str) -> Option<&'static XlTileWorkload> {
    XL_TILE_WORKLOADS.iter().find(|w| w.job == job)
}
