#![no_std]
#![no_main]
#![feature(abi_x86_interrupt)]

extern crate alloc;

mod arch;
mod log;
mod mm;

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;
use core::arch::asm;
use core::panic::PanicInfo;

#[no_mangle]
pub extern "C" fn kernel_main() -> ! {
    unsafe { arch::x86_64::entry::zero_bss() };
    arch::x86_64::serial::init();
    arch::x86_64::vga::clear();
    arch::x86_64::interrupts::init();

    kprintln!("OzvyX OS 0.0.3 - kernel online");

    let ram_kib = mm::pmm::init();
    kprintln!("ram: {} MiB", ram_kib / 1024);
    kprintln!("pmm: {} / {} frames free", mm::pmm::free_frames(), mm::pmm::total_frames());

    let first = mm::pmm::alloc().expect("frame a");
    let second = mm::pmm::alloc().expect("frame b");
    kprintln!("pmm: alloc {:#x} {:#x}", first, second);
    mm::pmm::free(first);
    mm::pmm::free(second);
    kprintln!("pmm: freed, {} frames free", mm::pmm::free_frames());

    if unsafe { mm::vmm::init() } {
        kprintln!("vmm: own cr3 {:#x}", mm::vmm::root());
    } else {
        kprintln!("vmm: init failed");
    }

    let probe: u64 = 0x4000_0000;
    unsafe {
        if let Some(phys) = mm::vmm::map_new(probe, true) {
            let cell = probe as *mut u64;
            cell.write_volatile(0xDEAD_BEEF_CAFE_1234);
            kprintln!("vmm: {:#x} -> {:#x} read {:#x}", probe, phys, cell.read_volatile());
            mm::vmm::unmap(probe);
            kprintln!("vmm: unmap, translate {:?}", mm::vmm::translate(probe));
        } else {
            kprintln!("vmm: map failed");
        }
    }

    if mm::heap::init() {
        kprintln!("heap: 4 MiB at {:#x}", mm::heap::HEAP_BASE);
        let mut numbers: Vec<u32> = Vec::new();
        let mut i = 0u32;
        while i < 1000 {
            numbers.push(i * i);
            i += 1;
        }
        let boxed = Box::new(42u64);
        let text = String::from("ozvyx heap works");
        kprintln!("heap: vec[999]={} box={} str={}", numbers[999], boxed, text);
        drop(numbers);
        drop(boxed);
        drop(text);
        kprintln!("heap: alloc/free ok, {} frames free", mm::pmm::free_frames());
    } else {
        kprintln!("heap: init failed");
    }

    kprintln!("stage 2 complete");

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
