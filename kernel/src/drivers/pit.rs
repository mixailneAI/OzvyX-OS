use crate::arch::x86_64::port::outb;
use core::sync::atomic::{AtomicU64, Ordering};

const CHANNEL0: u16 = 0x40;
const COMMAND: u16 = 0x43;
const BASE_FREQ: u32 = 1_193_182;
pub const HZ: u32 = 1000;

static TICKS: AtomicU64 = AtomicU64::new(0);

pub fn ms(value: u64) -> u64 {
    value * HZ as u64 / 1000
}

pub fn init() {
    let divisor = (BASE_FREQ / HZ) as u16;
    unsafe {
        outb(COMMAND, 0x36);
        outb(CHANNEL0, (divisor & 0xFF) as u8);
        outb(CHANNEL0, (divisor >> 8) as u8);
    }
}

pub fn tick() {
    TICKS.fetch_add(1, Ordering::Relaxed);
}

pub fn ticks() -> u64 {
    TICKS.load(Ordering::Relaxed)
}

pub fn seconds() -> u64 {
    ticks() / HZ as u64
}
