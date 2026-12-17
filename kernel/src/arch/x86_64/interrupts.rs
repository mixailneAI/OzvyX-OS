use crate::drivers::{keyboard, pic, pit};
use crate::kprintln;
use core::arch::asm;
use core::mem::size_of;
use core::ptr::{addr_of, addr_of_mut};

#[derive(Clone, Copy)]
#[repr(C)]
pub struct ExceptionFrame {
    pub rip: u64,
    pub cs: u64,
    pub rflags: u64,
    pub rsp: u64,
    pub ss: u64,
}

#[derive(Clone, Copy)]
#[repr(C, packed)]
pub struct IdtEntry {
    low: u16,
    selector: u16,
    ist: u8,
    attrs: u8,
    mid: u16,
    high: u32,
    reserved: u32,
}

impl IdtEntry {
    const fn empty() -> Self {
        IdtEntry { low: 0, selector: 0, ist: 0, attrs: 0, mid: 0, high: 0, reserved: 0 }
    }

    fn set(&mut self, handler: u64) {
        self.low = handler as u16;
        self.mid = (handler >> 16) as u16;
        self.high = (handler >> 32) as u32;
        self.selector = 0x08;
        self.ist = 0;
        self.attrs = 0x8E;
        self.reserved = 0;
    }
}

#[repr(C, packed)]
struct IdtPointer {
    limit: u16,
    base: u64,
}

static mut IDT: [IdtEntry; 256] = [IdtEntry::empty(); 256];

fn fault(vector: u8, code: Option<u64>) -> ! {
    match code {
        Some(value) => kprintln!("exception {} code {:#x} - halted", vector, value),
        None => kprintln!("exception {} - halted", vector),
    }
    loop {
        unsafe { asm!("hlt") };
    }
}

macro_rules! handler_plain {
    ($name:ident, $vector:expr) => {
        extern "x86-interrupt" fn $name(_frame: ExceptionFrame) {
            fault($vector, None)
        }
    };
}

macro_rules! handler_code {
    ($name:ident, $vector:expr) => {
        extern "x86-interrupt" fn $name(_frame: ExceptionFrame, code: u64) {
            fault($vector, Some(code))
        }
    };
}

handler_plain!(divide_error, 0);
handler_plain!(debug, 1);
handler_plain!(nmi, 2);
handler_plain!(breakpoint, 3);
handler_plain!(overflow, 4);
handler_plain!(bound_range, 5);
handler_plain!(invalid_opcode, 6);
handler_plain!(device_unavailable, 7);
extern "x86-interrupt" fn double_fault(_frame: ExceptionFrame, code: u64) {
    let cr2: u64;
    let rsp: u64;
    unsafe {
        asm!("mov {}, cr2", out(reg) cr2, options(nostack, preserves_flags));
        asm!("mov {}, rsp", out(reg) rsp, options(nostack, preserves_flags));
    }
    kprintln!(
        "double fault code {:#x} cr2 {:#x} rsp {:#x} task {} ring {}",
        code, cr2, rsp,
        crate::proc::sched::current(),
        if crate::proc::sched::in_user_task() { 3 } else { 0 }
    );
    loop {
        unsafe { asm!("hlt") };
    }
}
handler_plain!(coprocessor_segment, 9);
handler_code!(invalid_tss, 10);
handler_code!(segment_not_present, 11);
handler_code!(stack_segment, 12);


handler_plain!(x87_exception, 16);
handler_code!(alignment_check, 17);
handler_plain!(machine_check, 18);
handler_plain!(simd_exception, 19);

extern "x86-interrupt" fn timer_irq(_frame: ExceptionFrame) {
    pit::tick();
    pic::eoi(0);
}

pub fn set_handler(vector: usize, handler: u64) {
    unsafe {
        let idt = addr_of_mut!(IDT);
        (*idt)[vector].set(handler);
    }
}

extern "x86-interrupt" fn keyboard_irq(_frame: ExceptionFrame) {
    keyboard::handle();
    pic::eoi(1);
}

extern "x86-interrupt" fn serial_irq(_frame: ExceptionFrame) {
    while let Some(byte) = crate::arch::x86_64::serial::read_byte() {
        crate::drivers::input::push(byte);
    }
    pic::eoi(4);
}

pub fn init() {
    unsafe {
        let idt = addr_of_mut!(IDT);
        (*idt)[0].set(divide_error as *const () as u64);
        (*idt)[1].set(debug as *const () as u64);
        (*idt)[2].set(nmi as *const () as u64);
        (*idt)[3].set(breakpoint as *const () as u64);
        (*idt)[4].set(overflow as *const () as u64);
        (*idt)[5].set(bound_range as *const () as u64);
        (*idt)[6].set(invalid_opcode as *const () as u64);
        (*idt)[7].set(device_unavailable as *const () as u64);
        (*idt)[8].set(double_fault as *const () as u64);
        (*idt)[9].set(coprocessor_segment as *const () as u64);
        (*idt)[10].set(invalid_tss as *const () as u64);
        (*idt)[11].set(segment_not_present as *const () as u64);
        (*idt)[12].set(stack_segment as *const () as u64);
        (*idt)[13].set(general_protection as *const () as u64);
        (*idt)[14].set(page_fault as *const () as u64);
        (*idt)[16].set(x87_exception as *const () as u64);
        (*idt)[17].set(alignment_check as *const () as u64);
        (*idt)[18].set(machine_check as *const () as u64);
        (*idt)[19].set(simd_exception as *const () as u64);
        (*idt)[0x20].set(timer_irq as *const () as u64);
        (*idt)[0x21].set(keyboard_irq as *const () as u64);
        (*idt)[0x24].set(serial_irq as *const () as u64);

        let pointer = IdtPointer {
            limit: (size_of::<[IdtEntry; 256]>() - 1) as u16,
            base: addr_of!(IDT) as u64,
        };
        asm!("lidt [{}]", in(reg) &pointer, options(nostack, preserves_flags));
    }
}

fn fatal(vector: u8, code: u64, rip: u64, cr2: u64) -> ! {
    if crate::proc::sched::in_user_task() {
        let guard = crate::proc::sched::current_guard();
        if guard != 0 && cr2 >= guard && cr2 < guard + 4096 {
            kprintln!("proc: stack overflow rip {:#x} - killed", rip);
        } else {
            kprintln!("proc: vec {} code {:#x} cr2 {:#x} rip {:#x} - killed", vector, code, cr2, rip);
        }
        crate::proc::sched::finish_current(139);
        unsafe { asm!("sti"); }
        loop {
            unsafe { asm!("hlt") };
        }
    }
    kprintln!("exception {} code {:#x} cr2 {:#x} rip {:#x} - halted", vector, code, cr2, rip);
    loop {
        unsafe { asm!("hlt") };
    }
}

extern "x86-interrupt" fn page_fault(frame: ExceptionFrame, code: u64) {
    let cr2: u64;
    unsafe { asm!("mov {}, cr2", out(reg) cr2, options(nostack, preserves_flags)); }
    fatal(14, code, frame.rip, cr2)
}

extern "x86-interrupt" fn general_protection(frame: ExceptionFrame, code: u64) {
    fatal(13, code, frame.rip, 0)
}

pub fn set_ist(vector: usize, index: u8) {
    unsafe {
        let idt = addr_of_mut!(IDT);
        (*idt)[vector].ist = index & 7;
    }
}

pub fn enable() {
    unsafe { asm!("sti") };
}

pub unsafe fn save_disable() -> u64 {
    let flags: u64;
    asm!("pushfq", "pop {}", "cli", out(reg) flags);
    flags
}

pub unsafe fn restore(flags: u64) {
    asm!("push {}", "popfq", in(reg) flags);
}
