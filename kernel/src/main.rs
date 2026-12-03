#![no_std]
#![no_main]
#![feature(abi_x86_interrupt)]

mod arch;
mod log;

use core::arch::asm;
use core::panic::PanicInfo;

#[no_mangle]
pub extern "C" fn kernel_main() -> ! {
    unsafe { arch::x86_64::entry::zero_bss() };
    arch::x86_64::serial::init();
    arch::x86_64::vga::clear();
    arch::x86_64::interrupts::init();

    kprintln!("OzvyX OS 0.0.2 - kernel online");
    kprintln!("cpu: x86_64 long mode, paging 1 GiB identity");
    kprintln!("serial: COM1 115200 8N1");
    kprintln!("vga: 80x25 text");
    kprintln!("idt: 256 gates, 20 exception handlers");
    kprintln!("stage 1 complete");

    loop {
        unsafe { asm!("hlt") };
    }
}

#[panic_handler]
fn panic(info: &PanicInfo) -> ! {
    kprintln!("kernel panic: {}", info);
    loop {
        unsafe { asm!("hlt") };
    }
}
