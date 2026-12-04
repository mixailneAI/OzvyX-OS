use crate::arch::x86_64::port::{inw, outw};

const INDEX: u16 = 0x1CE;
const DATA: u16 = 0x1CF;

unsafe fn write(index: u16, value: u16) {
    outw(INDEX, index);
    outw(DATA, value);
}

unsafe fn read(index: u16) -> u16 {
    outw(INDEX, index);
    inw(DATA)
}

pub fn available() -> bool {
    unsafe { read(0) & 0xFFF0 == 0xB0C0 }
}

pub fn set_mode(width: u16, height: u16, bpp: u16) -> bool {
    unsafe {
        write(4, 0x0000);
        write(1, width);
        write(2, height);
        write(3, bpp);
        write(6, width);
        write(7, height);
        write(8, 0);
        write(9, 0);
        write(4, 0x0041);
        read(1) == width && read(2) == height && read(3) == bpp
    }
}

pub fn virt_width() -> u16 {
    unsafe { read(6) }
}
