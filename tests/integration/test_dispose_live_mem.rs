//! TC-14: the interpreters' own buffers are zero when they are freed.
//!
//! `disposed_mem` only reports a snapshot, so it cannot show what happened to the live VM. This
//! test watches the allocator instead: every block freed while the watch is armed is inspected.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use bilkrnl_core::bilisa::BilPath;
use bilkrnl_core::budget::ResourceBudget;
use bilkrnl_core::cap::Cap;
use bilkrnl_core::enclave::EnclaveSlot;
use bilkrnl_core::image::BytecodeImage;
use bilkrnl_core::isa::{Op, Vm, PAGE_SIZE};
use bilkrnl_core::{BilIsaEnclaveSlot, BilVm, BilVm64};

/// Three pages: an allocation size nothing else in this test uses.
const PAGES: u16 = 3;
const MEM_BYTES: usize = PAGES as usize * PAGE_SIZE;
/// Computed by the guest, so these bytes never appear contiguously in its code.
const SECRET_OUT: [u8; 8] = [0xB1, 0xB2, 0xB3, 0xB4, 0xB5, 0xB6, 0xB7, 0xB8];

thread_local! {
    static ARMED: Cell<bool> = const { Cell::new(false) };
    static DIRTY_MEM: Cell<usize> = const { Cell::new(0) };
    static DIRTY_OUT: Cell<usize> = const { Cell::new(0) };
}

struct Watch;

unsafe impl GlobalAlloc for Watch {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // Zeroed, so that reading a whole block at free time never reads uninitialized bytes.
        System.alloc_zeroed(layout)
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        if ARMED.get() {
            let block = std::slice::from_raw_parts(ptr, layout.size());
            if layout.size() == MEM_BYTES && block.iter().any(|&b| b != 0) {
                DIRTY_MEM.set(DIRTY_MEM.get() + 1);
            }
            if block.windows(SECRET_OUT.len()).any(|w| w == SECRET_OUT) {
                DIRTY_OUT.set(DIRTY_OUT.get() + 1);
            }
        }
        System.dealloc(ptr, layout)
    }
}

#[global_allocator]
static ALLOC: Watch = Watch;

#[test]
fn tc14_no_live_buffer_is_freed_with_guest_data() {
    let mut code = vec![Op::LoadImm as u8, SECRET_OUT[0] - 1];
    for _ in SECRET_OUT {
        code.extend_from_slice(&[Op::AddImm as u8, 1, Op::Out as u8]);
    }
    code.push(Op::Halt as u8);
    let img = BytecodeImage::new(
        0,
        code,
        Cap::IoOutBounded,
        ResourceBudget::new(64, 8, PAGES),
    )
    .unwrap();
    let mut slot = EnclaveSlot::new();
    let id = slot.load(img).unwrap();

    ARMED.set(true);
    // `result` is the caller's copy of the output; it stays alive while the watch is armed.
    let result = slot.run(id).unwrap();
    slot.dispose(id).unwrap();
    ARMED.set(false);

    assert_eq!(result.out, SECRET_OUT);
    assert_eq!(
        (DIRTY_MEM.get(), DIRTY_OUT.get()),
        (0, 0),
        "blocks freed with (guest memory, guest output) still in them"
    );
}

const BUDGET: ResourceBudget = ResourceBudget::new(1024, 64, PAGES);

/// Run `f` with the watch armed; returns (dirty guest-memory blocks, dirty output blocks).
/// Whatever `f` returns stays alive until the watch is off.
fn watch<T>(f: impl FnOnce() -> T) -> (usize, usize) {
    DIRTY_MEM.set(0);
    DIRTY_OUT.set(0);
    ARMED.set(true);
    let kept = f();
    ARMED.set(false);
    drop(kept);
    (DIRTY_MEM.get(), DIRTY_OUT.get())
}

/// SoftISA guest that emits 64 bytes, starting with `SECRET_OUT`: enough to outgrow the output
/// buffer's first allocations.
fn long_softisa() -> Vec<u8> {
    let mut code = vec![Op::LoadImm as u8, SECRET_OUT[0] - 1];
    for _ in 0..64 {
        code.extend_from_slice(&[Op::AddImm as u8, 1, Op::Out as u8]);
    }
    code.push(Op::Halt as u8);
    code
}

/// The same guest for `bilisa/2`: `addi x5` / `bil.out x5`, then `ebreak`.
fn long_bilisa() -> Vec<u8> {
    let addi = |rs1: u32, imm: u32| (imm << 20) | (rs1 << 15) | (5 << 7) | 0x13;
    let out_x5 = (2u32 << 25) | (5 << 15) | 0x7b;
    let mut words = vec![addi(0, u32::from(SECRET_OUT[0]) - 1)];
    for _ in 0..64 {
        words.extend_from_slice(&[addi(5, 1), out_x5]);
    }
    words.push(0x0010_0073);
    words.iter().flat_map(|w| w.to_le_bytes()).collect()
}

#[test]
fn tc14_softisa_output_growth_leaves_no_copies() {
    let img = BytecodeImage::new(0, long_softisa(), Cap::IoOutBounded, BUDGET).unwrap();
    let mut slot = EnclaveSlot::new();
    let id = slot.load(img).unwrap();
    let mut len = 0;
    let dirty = watch(|| {
        let result = slot.run(id).unwrap();
        slot.dispose(id).unwrap();
        len = result.out.len();
        result
    });
    assert_eq!(len, 64);
    assert_eq!(dirty, (0, 0));
}

#[test]
fn tc14_bilisa_output_growth_leaves_no_copies() {
    let code = long_bilisa();
    let mut slot = BilIsaEnclaveSlot::new();
    let id = slot
        .load(BilPath::V2, &code, 0, BUDGET, Cap::IoOutBounded)
        .unwrap();
    let mut len = 0;
    let dirty = watch(|| {
        let result = slot.run(id).unwrap();
        slot.dispose(id).unwrap();
        len = result.out.len();
        result
    });
    assert_eq!(len, 64);
    assert_eq!(dirty, (0, 0));
}

#[test]
fn tc14_slot_dropped_without_dispose_is_wiped() {
    let img = BytecodeImage::new(0, long_softisa(), Cap::IoOutBounded, BUDGET).unwrap();
    let mut slot = EnclaveSlot::new();
    let id = slot.load(img).unwrap();
    let result = slot.run(id).unwrap();
    assert_eq!(watch(move || drop(slot)), (0, 0), "SoftISA slot");
    drop(result);

    let mut slot = BilIsaEnclaveSlot::new();
    let id = slot
        .load(BilPath::V2, &long_bilisa(), 0, BUDGET, Cap::IoOutBounded)
        .unwrap();
    let result = slot.run(id).unwrap();
    assert_eq!(watch(move || drop(slot)), (0, 0), "BilISA slot");
    drop(result);
}

#[test]
fn tc14_bare_vms_are_wiped_on_drop() {
    let code = long_bilisa();
    let caps = Cap::IoOutBounded;

    let mut vm = Vm::new(&long_softisa(), 0, BUDGET, caps).unwrap();
    vm.out = SECRET_OUT.to_vec();
    assert_eq!(watch(move || drop(vm)), (0, 0), "Vm");

    let mut vm = BilVm::new_v2(&code, 0, BUDGET, caps).unwrap();
    vm.out = SECRET_OUT.to_vec();
    assert_eq!(watch(move || drop(vm)), (0, 0), "BilVm");

    let mut vm = BilVm64::new(&code, 0, BUDGET, caps).unwrap();
    vm.out = SECRET_OUT.to_vec();
    assert_eq!(watch(move || drop(vm)), (0, 0), "BilVm64");
}
