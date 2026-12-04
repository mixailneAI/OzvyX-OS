use crate::arch::x86_64::port::{inl, outl};

const ADDR: u16 = 0xCF8;
const DATA: u16 = 0xCFC;

pub struct Device {
    pub bus: u8,
    pub dev: u8,
    pub func: u8,
}

fn address(bus: u8, dev: u8, func: u8, offset: u8) -> u32 {
    0x8000_0000
        | ((bus as u32) << 16)
        | ((dev as u32) << 11)
        | ((func as u32) << 8)
        | ((offset as u32) & 0xFC)
}

unsafe fn read(bus: u8, dev: u8, func: u8, offset: u8) -> u32 {
    outl(ADDR, address(bus, dev, func, offset));
    inl(DATA)
}

unsafe fn write(bus: u8, dev: u8, func: u8, offset: u8, value: u32) {
    outl(ADDR, address(bus, dev, func, offset));
    outl(DATA, value);
}

pub fn find_display() -> Option<Device> {
    unsafe {
        let mut dev = 0u8;
        while dev < 32 {
            let id = read(0, dev, 0, 0);
            if id & 0xFFFF != 0xFFFF && read(0, dev, 0, 8) >> 24 == 0x03 {
                return Some(Device { bus: 0, dev, func: 0 });
            }
            dev += 1;
        }
    }
    None
}

pub fn enable_memory(d: &Device) {
    unsafe {
        let cmd = read(d.bus, d.dev, d.func, 0x04);
        write(d.bus, d.dev, d.func, 0x04, cmd | 0x0002);
    }
}

pub fn bar0(d: &Device) -> u64 {
    unsafe {
        let raw = read(d.bus, d.dev, d.func, 0x10);
        if raw & 1 != 0 {
            return 0;
        }
        let low = (raw & 0xFFFF_FFF0) as u64;
        if (raw >> 1) & 3 == 2 {
            low | ((read(d.bus, d.dev, d.func, 0x14) as u64) << 32)
        } else {
            low
        }
    }
}
