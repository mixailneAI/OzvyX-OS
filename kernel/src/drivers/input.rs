use crate::arch::x86_64::interrupts;
use crate::kprint;
use alloc::string::String;
use core::ptr::addr_of;
use core::slice;
use core::str;

const CAP: usize = 256;

static mut BUF: [u8; CAP] = [0; CAP];
static mut LEN: usize = 0;
static mut READY: bool = false;

pub fn push(byte: u8) {
    unsafe {
        if READY {
            return;
        }
        match byte {
            b'\r' | b'\n' => {
                kprint!("\n");
                READY = true;
            }
            8 | 127 => {
                if LEN > 0 {
                    LEN -= 1;
                    kprint!("\x08 \x08");
                }
            }
            0x20..=0x7E => {
                if LEN < CAP - 1 {
                    BUF[LEN] = byte;
                    LEN += 1;
                    kprint!("{}", byte as char);
                }
            }
            _ => {}
        }
    }
}

pub fn take_line() -> Option<String> {
    let flags = unsafe { interrupts::save_disable() };
    let line = unsafe {
        if READY {
            let data = slice::from_raw_parts(addr_of!(BUF) as *const u8, LEN);
            let text = String::from(str::from_utf8(data).unwrap_or(""));
            LEN = 0;
            READY = false;
            Some(text)
        } else {
            None
        }
    };
    unsafe { interrupts::restore(flags) };
    line
}
