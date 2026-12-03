use crate::arch::x86_64::port;
use core::ptr;

pub const PAGE_SIZE: u64 = 4096;
const BITMAP_BASE: u64 = 0x0040_0000;
const FREE_START: u64 = 0x0050_0000;
const MAP_LIMIT: u64 = 0x4000_0000;

static mut BITMAP: *mut u8 = ptr::null_mut();
static mut FRAMES: u64 = 0;
static mut FREE: u64 = 0;
static mut NEXT: u64 = 0;

unsafe fn cmos(reg: u8) -> u8 {
    port::outb(0x70, reg);
    port::inb(0x71)
}

fn detect_ram_kib() -> u64 {
    let lo = unsafe { cmos(0x34) } as u64;
    let hi = unsafe { cmos(0x35) } as u64;
    let units = (hi << 8) | lo;
    if units == 0 {
        128 * 1024
    } else {
        16 * 1024 + units * 64
    }
}

unsafe fn mask(index: u64) -> u8 {
    1u8 << (index % 8)
}

unsafe fn used(index: u64) -> bool {
    ptr::read_volatile(BITMAP.add((index / 8) as usize)) & mask(index) != 0
}

unsafe fn mark(index: u64, value: bool) {
    let slot = BITMAP.add((index / 8) as usize);
    let byte = ptr::read_volatile(slot);
    let next = if value { byte | mask(index) } else { byte & !mask(index) };
    ptr::write_volatile(slot, next);
}

pub fn init() -> u64 {
    let ram_kib = detect_ram_kib();
    let ram_end = ram_kib * 1024;
    let limit = if ram_end > MAP_LIMIT { MAP_LIMIT } else { ram_end };
    let frames = (limit - FREE_START) / PAGE_SIZE;
    let bytes = ((frames + 7) / 8) as usize;
    unsafe {
        BITMAP = BITMAP_BASE as *mut u8;
        ptr::write_bytes(BITMAP, 0, bytes);
        FRAMES = frames;
        FREE = frames;
        NEXT = 0;
    }
    ram_kib
}

pub fn alloc() -> Option<u64> {
    unsafe {
        if FREE == 0 {
            return None;
        }
        let mut scanned = 0;
        while scanned < FRAMES {
            let index = NEXT;
            NEXT = (NEXT + 1) % FRAMES;
            scanned += 1;
            if !used(index) {
                mark(index, true);
                FREE -= 1;
                let addr = FREE_START + index * PAGE_SIZE;
                ptr::write_bytes(addr as *mut u8, 0, PAGE_SIZE as usize);
                return Some(addr);
            }
        }
    }
    None
}

pub fn free(addr: u64) -> bool {
    if addr < FREE_START || addr % PAGE_SIZE != 0 {
        return false;
    }
    let index = (addr - FREE_START) / PAGE_SIZE;
    unsafe {
        if index >= FRAMES || !used(index) {
            return false;
        }
        mark(index, false);
        FREE += 1;
        NEXT = index;
    }
    true
}

pub fn free_frames() -> u64 {
    unsafe { FREE }
}

pub fn total_frames() -> u64 {
    unsafe { FRAMES }
}
