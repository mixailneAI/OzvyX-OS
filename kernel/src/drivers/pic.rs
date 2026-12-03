use crate::arch::x86_64::port::{inb, outb};

const MASTER_CMD: u16 = 0x20;
const MASTER_DATA: u16 = 0x21;
const SLAVE_CMD: u16 = 0xA0;
const SLAVE_DATA: u16 = 0xA1;
const ICW1_INIT: u8 = 0x11;
const ICW4_8086: u8 = 0x01;
const EOI: u8 = 0x20;

pub fn init() {
    unsafe {
        outb(MASTER_CMD, ICW1_INIT);
        outb(SLAVE_CMD, ICW1_INIT);
        outb(MASTER_DATA, 0x20);
        outb(SLAVE_DATA, 0x28);
        outb(MASTER_DATA, 0x04);
        outb(SLAVE_DATA, 0x02);
        outb(MASTER_DATA, ICW4_8086);
        outb(SLAVE_DATA, ICW4_8086);
        outb(MASTER_DATA, 0xFF);
        outb(SLAVE_DATA, 0xFF);
    }
}

pub fn enable(line: u8) {
    unsafe {
        if line < 8 {
            let mask = inb(MASTER_DATA) & !(1 << line);
            outb(MASTER_DATA, mask);
        } else {
            let mask = inb(SLAVE_DATA) & !(1 << (line - 8));
            outb(SLAVE_DATA, mask);
            let cascade = inb(MASTER_DATA) & !(1 << 2);
            outb(MASTER_DATA, cascade);
        }
    }
}

pub fn eoi(line: u8) {
    unsafe {
        if line >= 8 {
            outb(SLAVE_CMD, EOI);
        }
        outb(MASTER_CMD, EOI);
    }
}
