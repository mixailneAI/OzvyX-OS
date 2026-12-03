#![no_std]
#![no_main]
#![feature(abi_x86_interrupt)]

extern crate alloc;

mod arch;
mod drivers;
mod log;
mod mm;
mod shell;

use alloc::boxed::Box;
use core::arch::asm;
use core::panic::PanicInfo;

#[no_mangle]
pub extern "C" fn kernel_main() -> ! {
    unsafe { arch::x86_64::entry::zero_bss() };
    arch::x86_64::serial::init();
    arch::x86_64::vga::clear();
    arch::x86_64::interrupts::init();

    kprintln!("OzvyX OS 0.0.4 - kernel online");

    let ram = mm::pmm::init();
    kprintln!("ram: {} MiB, pmm {} frames", ram / 1024, mm::pmm::free_frames());

    if unsafe { mm::vmm::init() } && mm::heap::init() {
        let probe = Box::new(7u32);
        kprintln!("mm: cr3 {:#x}, heap ok (box {})", mm::vmm::root(), probe);
        drop(probe);
    }

    let now = drivers::rtc::now();
    kprintln!(
        "rtc: {:04}-{:02}-{:02} {:02}:{:02}:{:02}",
        now.year, now.month, now.day, now.hour, now.minute, now.second
    );

    drivers::pic::init();
    drivers::pit::init();
    drivers::pic::enable(0);
    drivers::pic::enable(1);
    drivers::pic::enable(4);
    arch::x86_64::interrupts::enable();
    kprintln!("pic: irq0 timer, irq1 ps2, irq4 serial");
    kprintln!("pit: {} Hz", drivers::pit::HZ);

    let mut shown = 0;
    while shown < 3 {
        unsafe { asm!("hlt") };
        let elapsed = drivers::pit::seconds();
        if elapsed > shown {
            shown = elapsed;
            kprintln!("tick: {} s ({} ticks)", shown, drivers::pit::ticks());
        }
    }

    kprintln!("stage 3 complete - input ready, type 'help'");
    kprint!("ozvyx> ");

    loop {
        unsafe { asm!("hlt") };
        if let Some(line) = drivers::input::take_line() {
            shell::execute(line.trim());
            kprint!("ozvyx> ");
        }
    }
}

#[panic_handler]
fn panic(info: &PanicInfo) -> ! {
    kprintln!("kernel panic: {}", info);
    loop {
        unsafe { asm!("hlt") };
    }
}
