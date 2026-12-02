//! TC-14 (BilISA): every `BilVm` zeroize-manifest field reads zero after dispose, and the
//! enclave cannot run again without a fresh load. `docs/isa/bilisa-rv32i.md` §8.2.

use bilkrnl_core::bilisa::slot::{bil_blast, BilIsaEnclaveSlot};
use bilkrnl_core::bilisa::workloads::{Asm, DATA};
use bilkrnl_core::bilisa::{BilPath, BilVm};
use bilkrnl_core::budget::{BudgetAccount, ResourceBudget};
use bilkrnl_core::cap::Cap;
use bilkrnl_core::enclave::RunError;
use bilkrnl_core::isa::{ExitReason, FaultKind};

const OP_CUSTOM2: u32 = 0x5b;
const CFG_TILE: u32 = 0b1000001;
const PULSE_MAC: u32 = 0b1000100;
const DRAIN_ACC: u32 = 0b1000101;
const SECRET: u32 = 0xdead_beef;
/// A scratch word the guest stores to (outside the sealed data block).
const SCRATCH: i32 = 0x200;

fn custom2(funct7: u32, rs1: u32) -> u32 {
    (funct7 << 25) | (rs1 << 15) | OP_CUSTOM2
}

/// `sw rs2, imm(rs1)`
fn sw(rs2: u32, rs1: u32, imm: i32) -> u32 {
    let i = imm as u32 & 0xfff;
    ((i >> 5) << 25) | (rs2 << 20) | (rs1 << 15) | (2 << 12) | ((i & 0x1f) << 7) | 0x23
}

/// Image that dirties every manifest field: memory (data block + scratch store), x-regs, `out`
/// (`bil.out` + XL_SYS drain), budget account, XL_SYS tile state, `pc`, and `caps` (drops to
/// `Compute` at exit). Ends in `EBREAK` → Halt.
fn dirty_image() -> Vec<u8> {
    let mut a = Asm::new();
    a.addi(1, 0, DATA as i32); // x1 = tile descriptor
    a.raw(custom2(CFG_TILE, 1)); // cfg_tile (accum_w_bits = 32)
    a.raw(custom2(PULSE_MAC, 0)); // acc += mem[a_base]; pulse_ctr = 1
    a.raw(custom2(DRAIN_ACC, 0)); // out += acc (4 bytes)
    a.addi(5, 0, 0x77);
    a.out(5); // out += 0x77
    a.raw(sw(5, 0, SCRATCH)); // mem[0x200] = 0x77
    a.addi(31, 0, -1); // x31 = 0xffff_ffff
    a.weaken(Cap::Compute);
    a.ebreak();
    let mut img = a.finish();
    assert!(img.len() <= DATA as usize);
    img.resize(DATA as usize, 0);
    // Tile descriptor @DATA: dims (m=2,n=2), shape (accum_w_bits=32, k=4), a_base, pad.
    let a_base = DATA + 0x20;
    for w in [0x0002_0002u32, (32 << 16) | 4, a_base, 0] {
        img.extend_from_slice(&w.to_le_bytes());
    }
    img.resize((a_base) as usize, 0);
    img.extend_from_slice(&SECRET.to_le_bytes());
    img
}

fn budget() -> ResourceBudget {
    ResourceBudget::new(64, 8, 1)
}

/// Control: a bare VM running the same image really does dirty every probed field, so the
/// post-dispose zero check below is not vacuous.
#[test]
fn control_workload_dirties_every_manifest_field() {
    let img = dirty_image();
    let mut vm = BilVm::new_v2(&img, 0, budget(), Cap::IoOutBounded).unwrap();
    let res = vm.run();
    assert_eq!(res.exit, ExitReason::Halt, "{:?}", res.exit);
    assert_eq!(res.out, [0xef, 0xbe, 0xad, 0xde, 0x77]);
    assert!(vm.mem.iter().any(|&b| b != 0));
    assert_eq!(vm.mem[SCRATCH as usize], 0x77);
    assert!(vm.x.iter().any(|&r| r != 0));
    assert_eq!(vm.x[31], u32::MAX);
    assert!(!vm.out.is_empty());
    assert_ne!(vm.pc, 0);
    assert_eq!(vm.caps, Cap::Compute);
    assert_ne!(vm.account, BudgetAccount::default());
    assert_eq!(vm.xl_sys.pulse_ctr, 1);
    assert_eq!(vm.xl_sys.a_base, DATA + 0x20);
}

#[test]
fn tc14_bilisa_all_manifest_fields_zero_after_dispose() {
    let img = dirty_image();
    let mut slot = BilIsaEnclaveSlot::new();
    let id = slot
        .load(BilPath::V2, &img, 0, budget(), Cap::IoOutBounded)
        .unwrap();
    let res = slot.run(id).unwrap();
    assert_eq!(res.exit, ExitReason::Halt);
    assert_eq!(res.out.len(), 5);
    assert!(slot.disposed_residue(id).is_none(), "no probe before dispose");
    slot.dispose(id).unwrap();

    let r = slot.disposed_residue(id).expect("disposed probe");
    // Enumerated manifest fields (docs/isa/bilisa-rv32i.md §8.2).
    assert_eq!(r.mem.len(), 4096, "arena kept full size");
    assert!(r.mem.iter().all(|&b| b == 0), "mem");
    assert!(r.out.is_empty(), "out");
    assert!(r.x.iter().all(|&v| v == 0), "x[0..32]");
    assert_eq!(r.pc, 0, "pc");
    assert_eq!(r.caps, Cap::None, "caps");
    assert_eq!(r.account, BudgetAccount::default(), "account");
    assert!(r.xl_sys_clear, "xl_sys tile state");
    assert!(r.is_clear());
}

#[test]
fn tc14_bilisa_dispose_before_run_zeros_code() {
    let img = dirty_image();
    let mut slot = BilIsaEnclaveSlot::new();
    let id = slot
        .load(BilPath::V2, &img, 0, budget(), Cap::IoOutBounded)
        .unwrap();
    slot.dispose(id).unwrap();
    let r = slot.disposed_residue(id).unwrap();
    assert!(r.is_clear());
    assert_eq!(slot.run(id), Err(RunError::Disposed(id)));
}

#[test]
fn tc14_bilisa_cannot_rerun_without_reload() {
    let img = dirty_image();
    let mut slot = BilIsaEnclaveSlot::new();
    let id = slot
        .load(BilPath::V2, &img, 0, budget(), Cap::IoOutBounded)
        .unwrap();
    slot.run(id).unwrap();
    assert_eq!(slot.run(id), Err(RunError::AlreadyRan(id)));
    slot.dispose(id).unwrap();
    assert_eq!(slot.run(id), Err(RunError::Disposed(id)));
    // A reload gets a fresh id and a fresh (non-residual) run: identical result, no carry-over.
    let id2 = slot
        .load(BilPath::V2, &img, 0, budget(), Cap::IoOutBounded)
        .unwrap();
    assert_ne!(id, id2);
    let res2 = slot.run(id2).unwrap();
    assert_eq!(res2.out, [0xef, 0xbe, 0xad, 0xde, 0x77]);
    assert_eq!(res2.cycles, 10);
}

#[test]
fn tc14_bilisa_fault_path_also_disposed_clean() {
    // Fault exit (ECALL → EnvCall) after dirtying state still zeroizes everything.
    let mut a = Asm::new();
    a.addi(1, 0, 0x55);
    a.out(1);
    a.ecall();
    let code = a.finish();
    let mut slot = BilIsaEnclaveSlot::new();
    let id = slot
        .load(BilPath::V2, &code, 0, budget(), Cap::IoOutBounded)
        .unwrap();
    let res = slot.run(id).unwrap();
    assert_eq!(res.exit, ExitReason::Fault(FaultKind::EnvCall));
    assert_eq!(res.out, [0x55]);
    slot.dispose(id).unwrap();
    assert!(slot.disposed_residue(id).unwrap().is_clear());
}

#[test]
fn tc14_bilisa_blast_helper_leaves_disposed_slot() {
    let img = dirty_image();
    let mut slot = BilIsaEnclaveSlot::new();
    let res = bil_blast(&mut slot, BilPath::V2, &img, 0, budget(), Cap::IoOutBounded).unwrap();
    assert_eq!(res.exit, ExitReason::Halt);
    // Slot is free again (previous enclave disposed): a second blast loads fine.
    let again = bil_blast(&mut slot, BilPath::V2, &img, 0, budget(), Cap::IoOutBounded).unwrap();
    assert_eq!(again, res);
}
