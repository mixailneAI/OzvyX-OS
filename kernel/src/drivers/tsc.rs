use super::pit;
use core::arch::asm;
use core::sync::atomic::{AtomicU64, Ordering};

static PER_US: AtomicU64 = AtomicU64::new(0);
static BASE: AtomicU64 = AtomicU64::new(0);

pub fn read() -> u64 {
    let low: u32;
    let high: u32;
    unsafe {
        asm!("lfence", options(nostack));
        asm!("rdtsc", out("eax") low, out("edx") high, options(nomem, nostack));
    }
    ((high as u64) << 32) | low as u64
}

pub fn calibrate() -> u64 {
    let start_ticks = pit::ticks();
    let start_tsc = read();
    let window = pit::ms(200);
    while pit::ticks() - start_ticks < window {
        core::hint::spin_loop();
    }
    let end_tsc = read();
    let elapsed_us = (pit::ticks() - start_ticks) * 1_000_000 / pit::HZ as u64;
    let ratio = (end_tsc - start_tsc) / elapsed_us.max(1);
    let value = if ratio == 0 { 1 } else { ratio };
    PER_US.store(value, Ordering::Relaxed);
    BASE.store(end_tsc, Ordering::Relaxed);
    value
}

pub fn per_us() -> u64 {
    PER_US.load(Ordering::Relaxed)
}

pub fn micros() -> u64 {
    let ratio = PER_US.load(Ordering::Relaxed);
    if ratio == 0 {
        return 0;
    }
    read().saturating_sub(BASE.load(Ordering::Relaxed)) / ratio
}
