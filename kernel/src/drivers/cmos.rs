use crate::arch::x86_64::port::{inb, outb};

pub fn read(reg: u8) -> u8 {
    unsafe {
        outb(0x70, reg);
        inb(0x71)
    }
}
