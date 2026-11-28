//! Serial I/O via UEFI console (works on QEMU virt).

use core::fmt::Write;
use uefi::system;

pub fn write_str(s: &str) {
    let _ = system::with_stdout(|out| out.write_str(s));
}

/// Blocking line reader (echoes printable ASCII). Returns bytes without trailing CR/LF.
///
/// Used by the opt-in chamber monitor (`feature = "monitor"`). Max length is capped
/// so a stuck paste cannot grow the buffer unboundedly.
#[cfg(feature = "monitor")]
pub fn read_line(buf: &mut [u8]) -> usize {
    use uefi::boot;
    use uefi::proto::console::text::{Key, ScanCode};

    let mut len = 0usize;
    loop {
        let key = system::with_stdin(|input| {
            // Wait until a key is available, then read it.
            if let Some(ev) = input.wait_for_key_event() {
                let mut events = [ev];
                let _ = boot::wait_for_event(&mut events);
            }
            input.read_key().ok().flatten()
        });

        let Some(key) = key else {
            continue;
        };

        match key {
            Key::Printable(ch) => {
                let c: char = ch.into();
                if c == '\r' || c == '\n' {
                    write_str("\r\n");
                    break;
                }
                // Backspace (U+0008) or DEL
                if c == '\u{0008}' || c == '\u{007f}' {
                    if len > 0 {
                        len -= 1;
                        write_str("\u{0008} \u{0008}");
                    }
                    continue;
                }
                if c.is_ascii() && !c.is_control() && len < buf.len() {
                    buf[len] = c as u8;
                    len += 1;
                    let mut tmp = [0u8; 4];
                    let s = c.encode_utf8(&mut tmp);
                    write_str(s);
                }
            }
            Key::Special(ScanCode::ESCAPE) => {
                while len > 0 {
                    len -= 1;
                    write_str("\u{0008} \u{0008}");
                }
            }
            Key::Special(_) => {}
        }
    }
    len
}
