use core::arch::global_asm;
use core::ptr::{addr_of, write_bytes};

global_asm!(
    ".intel_syntax noprefix",
    ".section .entry,\"ax\"",
    ".global _start",
    "_start:",
    "mov ax, 0x10",
    "mov ds, ax",
    "mov es, ax",
    "mov ss, ax",
    "mov rsp, 0x00080000",
    "call kernel_main",
    ".Lhalt:",
    "hlt",
    "jmp .Lhalt",
    options(raw)
);

extern "C" {
    static __bss_start: u8;
    static __bss_end: u8;
}

pub unsafe fn zero_bss() {
    let start = addr_of!(__bss_start) as *mut u8;
    let base = start as usize;
    let end = addr_of!(__bss_end) as usize;
    if end > base {
        write_bytes(start, 0, end - base);
    }
}
