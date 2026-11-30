use super::BilVm;
use crate::isa::FaultKind;

const FUNCT7_PACK_RGBA8: u32 = 0b0000101;

pub(super) fn execute(
    vm: &mut BilVm,
    insn: u32,
    next_pc: u32,
) -> Result<Option<crate::isa::ExitReason>, FaultKind> {
    let funct3 = (insn >> 12) & 0x7;
    let funct7 = (insn >> 25) & 0x7f;
    if funct3 != 0 || funct7 != FUNCT7_PACK_RGBA8 {
        return Err(FaultKind::IllegalOpcode(0x0b));
    }

    let rd = ((insn >> 7) & 0x1f) as usize;
    let rs1 = ((insn >> 15) & 0x1f) as usize;
    let descriptor_addr = reg_read(vm, rs1);
    let base = load_u32(vm, descriptor_addr)?;
    let len_elems = load_u32(vm, descriptor_addr.checked_add(4).ok_or(FaultKind::MemOob)?)?;
    let stride_bytes = load_u32(vm, descriptor_addr.checked_add(8).ok_or(FaultKind::MemOob)?)?;
    let width_bytes = load_u32(
        vm,
        descriptor_addr.checked_add(12).ok_or(FaultKind::MemOob)?,
    )?;

    if len_elems < 4 || width_bytes != 4 {
        return Err(FaultKind::MemOob);
    }
    let stride = if stride_bytes == 0 {
        width_bytes
    } else {
        stride_bytes
    };

    let mut packed = 0u32;
    for lane in 0..4u32 {
        let offset = lane.checked_mul(stride).ok_or(FaultKind::MemOob)?;
        let addr = base.checked_add(offset).ok_or(FaultKind::MemOob)?;
        let value = f32::from_bits(load_u32(vm, addr)?);
        let byte = (value.clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
        packed |= byte << (lane * 8);
    }

    if rd != 0 {
        vm.x[rd] = packed;
    }
    vm.pc = next_pc;
    Ok(None)
}

fn reg_read(vm: &BilVm, register: usize) -> u32 {
    if register == 0 {
        0
    } else {
        vm.x[register]
    }
}

fn load_u32(vm: &mut BilVm, addr: u32) -> Result<u32, FaultKind> {
    // Same bounds + mem high-water accounting as RV32I `LW` (start and last byte).
    vm.load_word(addr)
}

#[cfg(test)]
mod tests {
    use super::super::BilVm;
    use crate::budget::ResourceBudget;
    use crate::cap::Cap;
    use crate::isa::FaultKind;

    const PACK_RGBA8: u32 = (0b0000101 << 25) | (1 << 15) | (5 << 7) | 0x0b;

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
}
