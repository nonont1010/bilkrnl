//! Non-destructive peek at PC (SoftISA disasm; BilISA raw word).

use bilkrnl_core::bilisa::BilVm;
use bilkrnl_core::isa::Vm;

#[derive(Clone, Debug)]
pub struct DecodedOp {
    pub raw: Vec<u8>,
    pub mnemonic: &'static str,
    pub text: String,
}

fn read_at(mem: &[u8], pc: usize) -> Option<u8> {
    mem.get(pc).copied()
}

/// Peek the instruction at `vm.pc` without mutating the machine.
pub fn peek(vm: &Vm) -> Option<DecodedOp> {
    let pc = vm.pc as usize;
    let op = read_at(&vm.mem, pc)?;
    let mut raw = vec![op];
    let (mnemonic, text) = match op {
        0x00 => ("halt", "halt".to_string()),
        0x01 => ("nop", "nop".to_string()),
        0x02 => {
            let imm = read_at(&vm.mem, pc + 1)?;
            raw.push(imm);
            ("ldi", format!("ldi ${imm:02x}"))
        }
        0x03 => {
            let lo = read_at(&vm.mem, pc + 1)?;
            let hi = read_at(&vm.mem, pc + 2)?;
            raw.extend_from_slice(&[lo, hi]);
            let addr = u16::from_le_bytes([lo, hi]);
            ("ld", format!("ld @{addr}"))
        }
        0x04 => {
            let lo = read_at(&vm.mem, pc + 1)?;
            let hi = read_at(&vm.mem, pc + 2)?;
            raw.extend_from_slice(&[lo, hi]);
            let addr = u16::from_le_bytes([lo, hi]);
            ("st", format!("st @{addr}"))
        }
        0x05 => {
            let imm = read_at(&vm.mem, pc + 1)?;
            raw.push(imm);
            ("addi", format!("addi ${imm:02x}"))
        }
        0x06 => {
            let imm = read_at(&vm.mem, pc + 1)?;
            raw.push(imm);
            ("subi", format!("subi ${imm:02x}"))
        }
        0x07 => {
            let lo = read_at(&vm.mem, pc + 1)?;
            let hi = read_at(&vm.mem, pc + 2)?;
            raw.extend_from_slice(&[lo, hi]);
            let addr = u16::from_le_bytes([lo, hi]);
            ("jmp", format!("jmp @{addr}"))
        }
        0x08 => {
            let lo = read_at(&vm.mem, pc + 1)?;
            let hi = read_at(&vm.mem, pc + 2)?;
            raw.extend_from_slice(&[lo, hi]);
            let addr = u16::from_le_bytes([lo, hi]);
            ("jz", format!("jz @{addr}"))
        }
        0x09 => ("out", "out".to_string()),
        0x0A => {
            let imm = read_at(&vm.mem, pc + 1)?;
            raw.push(imm);
            let cap = match imm {
                0 => "None",
                1 => "Compute",
                2 => "IoOutBounded",
                _ => "?",
            };
            ("weaken", format!("weaken {cap}"))
        }
        0xE0..=0xEF => ("HOST", format!("host-escape ${op:02x}")),
        _ => ("???", format!("illegal ${op:02x}")),
    };
    Some(DecodedOp {
        raw,
        mnemonic,
        text,
    })
}

/// Peek the 32-bit instruction word at `vm.pc` (BilISA; minimal hex display).
pub fn peek_bil(vm: &BilVm) -> Option<DecodedOp> {
    let pc = vm.pc as usize;
    let raw: Vec<u8> = vm.mem.get(pc..pc.saturating_add(4))?.to_vec();
    if raw.len() < 4 {
        return None;
    }
    let word = u32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]]);
    Some(DecodedOp {
        raw,
        mnemonic: "word",
        text: format!("word 0x{word:08x}"),
    })
}
