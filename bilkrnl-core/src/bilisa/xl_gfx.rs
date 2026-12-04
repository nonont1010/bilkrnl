//! XL_GFX (`custom-0`): `gfx.dot4` / `gfx.madd4` / `gfx.pack_rgba8` over 16-byte f32
//! descriptors. Generic over [`XlHost`], so `bilisa/2` (RV32) and the DRAFT `bilisa64/draft`
//! (RV64) run the same engine; see `xl_host.rs` for the two XLEN rules.

use super::xl_host::XlHost;
use crate::isa::FaultKind;

const FUNCT7_DOT4: u32 = 0b0000001;
const FUNCT7_MADD4: u32 = 0b0000010;
const FUNCT7_PACK_RGBA8: u32 = 0b0000101;

/// RISC-V F canonical quiet NaN (IEEE-754 binary32 payload).
const F32_CANONICAL_NAN_BITS: u32 = 0x7fc0_0000;

fn f32_bits_canonical(value: f32) -> u32 {
    if value.is_nan() {
        F32_CANONICAL_NAN_BITS
    } else {
        value.to_bits()
    }
}

#[derive(Clone, Copy)]
struct GfxDescriptor {
    base: u32,
    stride: u32,
}

/// One `custom-0` instruction. Bad `funct3` / `funct7` ⇒ `IllegalOpcode(0x0b)` (the caller maps
/// it to `IllegalInsn(word)` on `bilisa/2` and on the RV64 draft). The caller advances `pc`.
pub(super) fn execute<H: XlHost>(vm: &mut H, insn: u32) -> Result<(), FaultKind> {
    let funct3 = (insn >> 12) & 0x7;
    let funct7 = (insn >> 25) & 0x7f;
    if funct3 != 0 {
        return Err(FaultKind::IllegalOpcode(0x0b));
    }

    let rd = ((insn >> 7) & 0x1f) as usize;
    let rs1 = ((insn >> 15) & 0x1f) as usize;
    let rs2 = ((insn >> 20) & 0x1f) as usize;
    match funct7 {
        FUNCT7_DOT4 => execute_dot4(vm, rd, rs1, rs2),
        FUNCT7_MADD4 => execute_madd4(vm, rd, rs1, rs2),
        FUNCT7_PACK_RGBA8 => execute_pack_rgba8(vm, rd, rs1),
        _ => Err(FaultKind::IllegalOpcode(0x0b)),
    }
}

fn execute_dot4<H: XlHost>(vm: &mut H, rd: usize, rs1: usize, rs2: usize) -> Result<(), FaultKind> {
    let a = load_descriptor(vm, vm.xl_reg(rs1))?;
    let b = load_descriptor(vm, vm.xl_reg(rs2))?;
    let mut sum = 0.0f32;
    for lane in 0..4 {
        sum += load_lane(vm, a, lane)? * load_lane(vm, b, lane)?;
    }
    vm.xl_set_reg32(rd, f32_bits_canonical(sum));
    Ok(())
}

fn execute_madd4<H: XlHost>(vm: &mut H, rd: usize, rs1: usize, rs2: usize) -> Result<(), FaultKind> {
    let destination_addr = vm.xl_reg(rd);
    let a = load_descriptor(vm, vm.xl_reg(rs1))?;
    let b = load_descriptor(vm, vm.xl_reg(rs2))?;
    let destination = load_descriptor(vm, destination_addr)?;

    let mut destination_lanes = [0u32; 4];
    let mut results = [0.0f32; 4];
    for lane in 0..4 {
        let lane_index = lane as u32;
        destination_lanes[lane] = lane_addr(destination, lane_index)?;
        let c = f32::from_bits(vm.xl_load_u32(destination_lanes[lane] as u64)?);
        results[lane] = load_lane(vm, a, lane_index)? * load_lane(vm, b, lane_index)? + c;
    }
    for lane in 0..4 {
        vm.xl_store(
            destination_lanes[lane] as u64,
            &f32_bits_canonical(results[lane]).to_le_bytes(),
        )?;
    }
    Ok(())
}

fn execute_pack_rgba8<H: XlHost>(vm: &mut H, rd: usize, rs1: usize) -> Result<(), FaultKind> {
    let descriptor = load_descriptor(vm, vm.xl_reg(rs1))?;
    let mut packed = 0u32;
    for lane in 0..4 {
        let value = load_lane(vm, descriptor, lane)?;
        let byte = (value.clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
        packed |= byte << (lane * 8);
    }
    vm.xl_set_reg32(rd, packed);
    Ok(())
}

/// Four word loads at `d+0..d+12`. `d` is the full register: an address past `u32` (only possible
/// on RV64, or `d+12` wrapping past 4 GiB on RV32) faults `MemOob` like any other access.
fn load_descriptor<H: XlHost>(vm: &mut H, descriptor_addr: u64) -> Result<GfxDescriptor, FaultKind> {
    let at = |i: u64| descriptor_addr.checked_add(4 * i).ok_or(FaultKind::MemOob);
    let base = vm.xl_load_u32(at(0)?)?;
    let len_elems = vm.xl_load_u32(at(1)?)?;
    let stride_bytes = vm.xl_load_u32(at(2)?)?;
    let width_bytes = vm.xl_load_u32(at(3)?)?;
    if len_elems < 4 || width_bytes != 4 {
        return Err(FaultKind::MemOob);
    }
    let stride = if stride_bytes == 0 {
        width_bytes
    } else {
        stride_bytes
    };
    Ok(GfxDescriptor { base, stride })
}

fn load_lane<H: XlHost>(vm: &mut H, descriptor: GfxDescriptor, lane: u32) -> Result<f32, FaultKind> {
    Ok(f32::from_bits(vm.xl_load_u32(lane_addr(descriptor, lane)? as u64)?))
}

fn lane_addr(descriptor: GfxDescriptor, lane: u32) -> Result<u32, FaultKind> {
    let offset = lane
        .checked_mul(descriptor.stride)
        .ok_or(FaultKind::MemOob)?;
    descriptor.base.checked_add(offset).ok_or(FaultKind::MemOob)
}

#[cfg(test)]
mod tests {
    use super::super::BilVm;
    use crate::budget::ResourceBudget;
    use crate::cap::Cap;
    use crate::isa::FaultKind;

    const DOT4: u32 = (0b0000001 << 25) | (2 << 20) | (1 << 15) | (5 << 7) | 0x0b;
    const MADD4: u32 = (0b0000010 << 25) | (2 << 20) | (1 << 15) | (5 << 7) | 0x0b;
    const PACK_RGBA8: u32 = (0b0000101 << 25) | (1 << 15) | (5 << 7) | 0x0b;
    const F32_CANONICAL_NAN_BITS: u32 = 0x7fc0_0000;

    #[test]
    fn dot4_nan_result_is_canonical_bits() {
        let code = DOT4.to_le_bytes();
        let budget = ResourceBudget::new(8, 0, 1);
        let mut vm = BilVm::new(&code, 0, budget, Cap::Compute).expect("new vm");

        vm.x[1] = 64;
        vm.x[2] = 80;
        write_descriptor(&mut vm, 64, 128, 0);
        write_descriptor(&mut vm, 80, 144, 0);
        write_lanes(&mut vm, 128, &[f32::INFINITY, 0.0, 0.0, 0.0]);
        write_lanes(&mut vm, 144, &[0.0, 0.0, 0.0, 0.0]);

        assert_eq!(vm.step(), Ok(None));
        assert_eq!(vm.x[5], F32_CANONICAL_NAN_BITS);
    }

    #[test]
    fn madd4_nan_lane_is_canonical_bits() {
        let code = MADD4.to_le_bytes();
        let budget = ResourceBudget::new(8, 0, 1);
        let mut vm = BilVm::new(&code, 0, budget, Cap::Compute).expect("new vm");

        vm.x[1] = 64;
        vm.x[2] = 80;
        vm.x[5] = 96;
        write_descriptor(&mut vm, 64, 128, 0);
        write_descriptor(&mut vm, 80, 144, 0);
        write_descriptor(&mut vm, 96, 160, 0);
        write_lanes(&mut vm, 128, &[f32::INFINITY, 1.0, 1.0, 1.0]);
        write_lanes(&mut vm, 144, &[0.0, 2.0, 2.0, 2.0]);
        write_lanes(&mut vm, 160, &[1.0, 1.0, 1.0, 1.0]);

        assert_eq!(vm.step(), Ok(None));
        let lanes = read_lanes(&vm, 160);
        assert!(lanes[0].is_nan());
        assert_eq!(lanes[0].to_bits(), F32_CANONICAL_NAN_BITS);
        assert_eq!(lanes[1].to_bits(), 3.0f32.to_bits());
    }

    #[test]
    fn dot4_executes_through_bilvm_step() {
        let code = DOT4.to_le_bytes();
        let budget = ResourceBudget::new(8, 0, 1);
        let mut vm = BilVm::new(&code, 0, budget, Cap::Compute).expect("new vm");

        vm.x[1] = 64;
        vm.x[2] = 80;
        write_descriptor(&mut vm, 64, 128, 0);
        write_descriptor(&mut vm, 80, 144, 0);
        write_lanes(&mut vm, 128, &[1.0, 2.0, 3.0, 4.0]);
        write_lanes(&mut vm, 144, &[5.0, 6.0, 7.0, 8.0]);

        assert_eq!(vm.step(), Ok(None));
        assert_eq!(vm.x[5], 70.0f32.to_bits());
        assert_eq!(vm.pc, 4);
        assert_eq!(vm.account.cycles, 1);
    }

    #[test]
    fn madd4_executes_through_bilvm_step() {
        let code = MADD4.to_le_bytes();
        let budget = ResourceBudget::new(8, 0, 1);
        let mut vm = BilVm::new(&code, 0, budget, Cap::Compute).expect("new vm");

        vm.x[1] = 64;
        vm.x[2] = 80;
        vm.x[5] = 96;
        write_descriptor(&mut vm, 64, 128, 0);
        write_descriptor(&mut vm, 80, 144, 0);
        write_descriptor(&mut vm, 96, 160, 0);
        write_lanes(&mut vm, 128, &[1.0, 2.0, 3.0, 4.0]);
        write_lanes(&mut vm, 144, &[5.0, 6.0, 7.0, 8.0]);
        write_lanes(&mut vm, 160, &[10.0, 20.0, 30.0, 40.0]);

        assert_eq!(vm.step(), Ok(None));
        assert_eq!(vm.x[5], 96);
        assert_eq!(read_lanes(&vm, 160), [15.0f32, 32.0f32, 51.0f32, 72.0f32]);
        assert_eq!(vm.pc, 4);
        assert_eq!(vm.account.cycles, 1);
    }

    #[test]
    fn madd4_snapshots_overlapping_source_and_destination_lanes() {
        let code = MADD4.to_le_bytes();
        let budget = ResourceBudget::new(8, 0, 1);
        let mut vm = BilVm::new(&code, 0, budget, Cap::Compute).expect("new vm");

        vm.x[1] = 64;
        vm.x[2] = 80;
        vm.x[5] = 96;
        write_descriptor(&mut vm, 64, 128, 0);
        write_descriptor(&mut vm, 80, 160, 0);
        write_descriptor(&mut vm, 96, 132, 0);
        write_lanes(&mut vm, 128, &[1.0, 2.0, 3.0, 4.0]);
        vm.mem[144..148].copy_from_slice(&5.0f32.to_bits().to_le_bytes());
        write_lanes(&mut vm, 160, &[1.0, 1.0, 1.0, 1.0]);

        assert_eq!(vm.step(), Ok(None));
        assert_eq!(read_lanes(&vm, 132), [3.0f32, 5.0f32, 7.0f32, 9.0f32]);
    }

    #[test]
    fn pack_rgba8_executes_through_bilvm_step() {
        let code = PACK_RGBA8.to_le_bytes();
        let budget = ResourceBudget::new(8, 0, 1);
        let mut vm = BilVm::new(&code, 0, budget, Cap::Compute).expect("new vm");

        let descriptor_addr = 64u32;
        let lanes_addr = 80u32;
        vm.x[1] = descriptor_addr;
        vm.mem[64..68].copy_from_slice(&lanes_addr.to_le_bytes());
        vm.mem[68..72].copy_from_slice(&4u32.to_le_bytes());
        vm.mem[72..76].copy_from_slice(&0u32.to_le_bytes());
        vm.mem[76..80].copy_from_slice(&4u32.to_le_bytes());

        for (index, lane) in [-0.25f32, 0.5, 1.0, 1.25].iter().enumerate() {
            let start = 80 + index * 4;
            vm.mem[start..start + 4].copy_from_slice(&lane.to_bits().to_le_bytes());
        }

        assert_eq!(vm.step(), Ok(None));
        assert_eq!(vm.x[5], 0xffff_8000);
        assert_eq!(vm.pc, 4);
        assert_eq!(vm.account.cycles, 1);
    }

    #[test]
    fn unknown_custom0_funct7_is_illegal() {
        let unknown = ((0b1111111u32 << 25) | 0x0b).to_le_bytes();
        let budget = ResourceBudget::new(8, 0, 1);
        let mut vm = BilVm::new(&unknown, 0, budget, Cap::Compute).expect("new vm");

        assert_eq!(vm.step(), Err(FaultKind::IllegalOpcode(0x0b)));
    }

    #[test]
    fn custom1_is_unallocated_and_illegal() {
        let custom1 = 0x2bu32.to_le_bytes();
        let budget = ResourceBudget::new(8, 0, 1);
        let mut vm = BilVm::new(&custom1, 0, budget, Cap::Compute).expect("new vm");

        assert_eq!(vm.step(), Err(FaultKind::IllegalOpcode(0x2b)));
    }

    #[test]
    fn descriptor_straddling_page_updates_high_water_like_lw() {
        let code = PACK_RGBA8.to_le_bytes();
        let budget = ResourceBudget::new(8, 0, 2);
        let mut vm = BilVm::new(&code, 0, budget, Cap::Compute).expect("new vm");

        let descriptor_addr = 4094usize;
        vm.x[1] = descriptor_addr as u32;
        let words = [64u32, 4, 0, 4];
        for (i, w) in words.iter().enumerate() {
            let at = descriptor_addr + i * 4;
            vm.mem[at..at + 4].copy_from_slice(&w.to_le_bytes());
        }

        assert_eq!(vm.step(), Ok(None));
        assert_eq!(vm.account.mem_high_water_pages, 2);
    }

    fn write_descriptor(vm: &mut BilVm, addr: usize, base: u32, stride: u32) {
        for (index, word) in [base, 4, stride, 4].iter().enumerate() {
            let start = addr + index * 4;
            vm.mem[start..start + 4].copy_from_slice(&word.to_le_bytes());
        }
    }

    fn write_lanes(vm: &mut BilVm, addr: usize, lanes: &[f32; 4]) {
        for (index, lane) in lanes.iter().enumerate() {
            let start = addr + index * 4;
            vm.mem[start..start + 4].copy_from_slice(&lane.to_bits().to_le_bytes());
        }
    }

    fn read_lanes(vm: &BilVm, addr: usize) -> [f32; 4] {
        core::array::from_fn(|index| {
            let start = addr + index * 4;
            f32::from_bits(u32::from_le_bytes(
                vm.mem[start..start + 4].try_into().expect("lane bytes"),
            ))
        })
    }
}
