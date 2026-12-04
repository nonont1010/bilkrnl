//! The XLEN-neutral seam between the XL engines (XL_GFX `custom-0`, XL_SYS int8 tile `custom-2`)
//! and a BilISA guest. `bilisa/2` ([`super::BilVm`], RV32) and the **DRAFT** `bilisa64/draft`
//! ([`super::bilisa64::BilVm64`], RV64) both implement it, so one engine serves both XLENs.
//!
//! Descriptors and element addresses stay the frozen u32 arena offsets (`docs/isa/xl-gfx.md`,
//! `docs/isa/xl-sys.md`). Only two things depend on XLEN, and both live in the host:
//!
//! * [`XlHost::xl_reg`]: a register operand is the full register, zero-extended to `u64` on RV32.
//!   On RV64 it is **not** truncated: a descriptor address `≥ 2^32` faults `MemOob` at its first
//!   access, exactly like a load from that address.
//! * [`XlHost::xl_set_reg32`]: a 32-bit XL result (`gfx.dot4` f32 bits, `gfx.pack_rgba8`) is
//!   written as-is on RV32 and **sign-extended** on RV64 (the `LW` / `*W` / `FMV.X.W` rule).

use super::xl_sys::XlSysState;
use crate::isa::{ExitReason, FaultKind};

pub(super) trait XlHost {
    /// `x[r]` as an unsigned address operand (`x0` reads 0).
    fn xl_reg(&self, r: usize) -> u64;
    /// Write a 32-bit XL result to `x[rd]` (`x0` discarded).
    fn xl_set_reg32(&mut self, rd: usize, v: u32);
    /// LE word load with the guest's `LW` bounds and high-water accounting.
    fn xl_load_u32(&mut self, addr: u64) -> Result<u32, FaultKind>;
    /// Byte load with the guest's `LBU` bounds and high-water accounting.
    fn xl_load_u8(&mut self, addr: u64) -> Result<u8, FaultKind>;
    /// All-or-nothing store with the guest's store bounds and accounting.
    fn xl_store(&mut self, addr: u64, bytes: &[u8]) -> Result<(), FaultKind>;
    fn xl_sys(&mut self) -> &mut XlSysState;
    /// Charge `extra` XL surcharge cycles; `Some(BudgetExceeded)` if that overruns `max_cycles`.
    fn xl_charge_cycles(&mut self, extra: u64) -> Option<ExitReason>;
}

/// `addr` as a u32 arena offset, or `MemOob` (no access, no accounting) when it is `≥ 2^32`.
pub(super) fn addr32(addr: u64) -> Result<u32, FaultKind> {
    u32::try_from(addr).map_err(|_| FaultKind::MemOob)
}
