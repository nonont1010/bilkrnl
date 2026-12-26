//! Zeroing for buffers that held guest data.

use alloc::vec::Vec;
use core::sync::atomic::{compiler_fence, Ordering};

/// Zero `buf` with volatile writes, so they are not optimized away before a free.
pub(crate) fn wipe(buf: &mut [u8]) {
    for b in buf.iter_mut() {
        // SAFETY: `b` is a valid, aligned, exclusive reference.
        unsafe { core::ptr::write_volatile(b, 0) };
    }
    compiler_fence(Ordering::SeqCst);
}

/// Append `data` to a guest output buffer. When it has to grow, the old allocation is wiped before
/// it is freed (`Vec`'s own reallocation would free it with the output still in it).
pub(crate) fn extend_wiping(out: &mut Vec<u8>, data: &[u8]) {
    let need = out.len() + data.len();
    if need > out.capacity() {
        let mut next = Vec::with_capacity(need.max(out.capacity() * 2));
        next.extend_from_slice(out);
        wipe(out);
        *out = next;
    }
    out.extend_from_slice(data);
}
