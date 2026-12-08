use crate::arch::x86_64::interrupts;
use core::sync::atomic::{AtomicU64, Ordering};

static STATE: AtomicU64 = AtomicU64::new(0);
const MIX: u64 = 0x2545_F491_4F6C_DD1D;
const FALLBACK: u64 = 0x9E37_79B9_7F4A_7C15;

pub fn seed(value: u64) {
    STATE.store(if value == 0 { FALLBACK } else { value }, Ordering::Relaxed);
}

pub fn next() -> u64 {
    let flags = unsafe { interrupts::save_disable() };
    let mut x = STATE.load(Ordering::Relaxed);
    if x == 0 {
        x = FALLBACK;
    }
    x ^= x >> 12;
    x ^= x << 25;
    x ^= x >> 27;
    STATE.store(x, Ordering::Relaxed);
    let out = x.wrapping_mul(MIX);
    unsafe { interrupts::restore(flags) };
    out
}

pub fn pages(span: u64) -> u64 {
    if span == 0 {
        0
    } else {
        next() % span
    }
}
