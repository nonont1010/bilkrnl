//! TC-14: the interpreter's own buffers are zero when they are freed.
//!
//! `disposed_mem` only reports a snapshot, so it cannot show what happened to the live VM. This
//! test watches the allocator instead: every block freed during `run` + `dispose` is inspected.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use bilkrnl_core::budget::ResourceBudget;
use bilkrnl_core::cap::Cap;
use bilkrnl_core::enclave::EnclaveSlot;
use bilkrnl_core::image::BytecodeImage;
use bilkrnl_core::isa::{Op, PAGE_SIZE};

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
