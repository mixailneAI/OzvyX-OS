use core::arch::asm;
use core::mem::size_of;
use core::ptr::addr_of;

pub const KERNEL_CODE: u16 = 0x08;
pub const KERNEL_DATA: u16 = 0x10;
pub const USER_DATA: u16 = 0x18;
pub const USER_CODE: u16 = 0x20;
pub const TSS_SELECTOR: u16 = 0x28;

const STACK_SIZE: usize = 16384;

#[repr(C, align(16))]
pub struct Stack([u8; STACK_SIZE]);

static mut KERNEL_STACK: Stack = Stack([0; STACK_SIZE]);
static mut FAULT_STACK: Stack = Stack([0; STACK_SIZE]);

#[repr(C, packed)]
pub struct Tss {
    reserved0: u32,
    rsp0: u64,
    rsp1: u64,
    rsp2: u64,
    reserved1: u64,
    ist1: u64,
    ist2: u64,
    ist3: u64,
    ist4: u64,
    ist5: u64,
    ist6: u64,
    ist7: u64,
    reserved2: u64,
    reserved3: u16,
    iopb: u16,
}

static mut TSS: Tss = Tss {
    reserved0: 0,
    rsp0: 0,
    rsp1: 0,
    rsp2: 0,
    reserved1: 0,
    ist1: 0,
    ist2: 0,
    ist3: 0,
    ist4: 0,
    ist5: 0,
    ist6: 0,
    ist7: 0,
    reserved2: 0,
    reserved3: 0,
    iopb: size_of::<Tss>() as u16,
};

static mut GDT: [u64; 7] = [0; 7];

#[repr(C, packed)]
struct Pointer {
    limit: u16,
    base: u64,
}

pub fn kernel_stack_top() -> u64 {
    addr_of!(KERNEL_STACK) as u64 + STACK_SIZE as u64
}

pub fn init() {
    unsafe {
        TSS.rsp0 = kernel_stack_top();
        TSS.ist1 = addr_of!(FAULT_STACK) as u64 + STACK_SIZE as u64;

        GDT[0] = 0;
        GDT[1] = 0x0020_9A00_0000_0000;
        GDT[2] = 0x0000_9200_0000_0000;
        GDT[3] = 0x0000_F200_0000_0000;
        GDT[4] = 0x0020_FA00_0000_0000;

        let base = addr_of!(TSS) as u64;
        let limit = (size_of::<Tss>() - 1) as u64;
        GDT[5] = (limit & 0xFFFF)
            | ((base & 0x00FF_FFFF) << 16)
            | (0x89u64 << 40)
            | (((limit >> 16) & 0xF) << 48)
            | (((base >> 24) & 0xFF) << 56);
        GDT[6] = base >> 32;

        let pointer = Pointer {
            limit: (size_of::<[u64; 7]>() - 1) as u16,
            base: addr_of!(GDT) as u64,
        };
        asm!("lgdt [{}]", in(reg) &pointer, options(nostack, preserves_flags));
        asm!("mov ax, 0x10", "mov ds, ax", "mov es, ax", "mov ss, ax", out("ax") _, options(nostack));
        asm!("ltr {0:x}", in(reg) TSS_SELECTOR, options(nostack, preserves_flags));
    }
}

pub fn set_rsp0(top: u64) {
    unsafe { TSS.rsp0 = top };
}

pub fn loaded() -> bool {
    unsafe {
        let value: u16;
        asm!("str {0:x}", out(reg) value, options(nomem, nostack, preserves_flags));
        value == TSS_SELECTOR
    }
}
