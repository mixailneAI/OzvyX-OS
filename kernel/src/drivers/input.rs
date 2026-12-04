use crate::arch::x86_64::interrupts;
use crate::kprint;
use alloc::string::String;
use core::mem::take;
use core::ptr::{addr_of, addr_of_mut};

const CAP: usize = 1024;
const LINE_MAX: usize = 200;

static mut BUF: [u8; CAP] = [0; CAP];
static mut HEAD: usize = 0;
static mut TAIL: usize = 0;
static mut LINE: String = String::new();

pub fn push(byte: u8) {
    unsafe {
        let head = *addr_of!(HEAD);
        let next = (head + 1) % CAP;
        if next == *addr_of!(TAIL) {
            return;
        }
        (*addr_of_mut!(BUF))[head] = byte;
        *addr_of_mut!(HEAD) = next;
    }
}

fn pop() -> Option<u8> {
    let flags = unsafe { interrupts::save_disable() };
    let byte = unsafe {
        let tail = *addr_of!(TAIL);
        if tail == *addr_of!(HEAD) {
            None
        } else {
            let value = (*addr_of!(BUF))[tail];
            *addr_of_mut!(TAIL) = (tail + 1) % CAP;
            Some(value)
        }
    };
    unsafe { interrupts::restore(flags) };
    byte
}

pub fn take_line() -> Option<String> {
    while let Some(byte) = pop() {
        let line = unsafe { &mut *addr_of_mut!(LINE) };
        match byte {
            b'\r' | b'\n' => {
                kprint!("\n");
                return Some(take(line));
            }
            8 | 127 => {
                if !line.is_empty() {
                    line.pop();
                    kprint!("\x08 \x08");
                }
            }
            0x20..=0x7e => {
                if line.len() < LINE_MAX {
                    line.push(byte as char);
                    kprint!("{}", byte as char);
                }
            }
            _ => {}
        }
    }
    None
}
