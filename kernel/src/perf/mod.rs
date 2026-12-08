use crate::arch::x86_64::interrupts;
use crate::kprintln;
use core::ptr::addr_of_mut;
use core::sync::atomic::{AtomicU64, Ordering};

const BUCKETS: usize = 128;
const BUCKET_US: u64 = 500;

static TARGET: AtomicU64 = AtomicU64::new(16667);
static COUNT: AtomicU64 = AtomicU64::new(0);
static MISSED: AtomicU64 = AtomicU64::new(0);
static OVER: AtomicU64 = AtomicU64::new(0);
static MIN: AtomicU64 = AtomicU64::new(u64::MAX);
static MAX: AtomicU64 = AtomicU64::new(0);
static SUM: AtomicU64 = AtomicU64::new(0);
static WORK_SUM: AtomicU64 = AtomicU64::new(0);
static WORK_MAX: AtomicU64 = AtomicU64::new(0);
static mut HIST: [u32; BUCKETS] = [0; BUCKETS];

pub fn set_target(us: u64) {
    TARGET.store(if us == 0 { 1 } else { us }, Ordering::Relaxed);
}

pub fn target() -> u64 {
    TARGET.load(Ordering::Relaxed)
}

pub fn reset() {
    let flags = unsafe { interrupts::save_disable() };
    COUNT.store(0, Ordering::Relaxed);
    MISSED.store(0, Ordering::Relaxed);
    OVER.store(0, Ordering::Relaxed);
    SUM.store(0, Ordering::Relaxed);
    WORK_SUM.store(0, Ordering::Relaxed);
    WORK_MAX.store(0, Ordering::Relaxed);
    MIN.store(u64::MAX, Ordering::Relaxed);
    MAX.store(0, Ordering::Relaxed);
    unsafe {
        let hist = addr_of_mut!(HIST);
        let mut i = 0;
        while i < BUCKETS {
            (*hist)[i] = 0;
            i += 1;
        }
        interrupts::restore(flags);
    }
}

pub fn record(delta_us: u64) {
    let flags = unsafe { interrupts::save_disable() };
    COUNT.fetch_add(1, Ordering::Relaxed);
    SUM.fetch_add(delta_us, Ordering::Relaxed);
    if delta_us < MIN.load(Ordering::Relaxed) {
        MIN.store(delta_us, Ordering::Relaxed);
    }
    if delta_us > MAX.load(Ordering::Relaxed) {
        MAX.store(delta_us, Ordering::Relaxed);
    }
    let budget = TARGET.load(Ordering::Relaxed);
    if delta_us > budget {
        MISSED.fetch_add(1, Ordering::Relaxed);
    }
    if delta_us > budget + budget / 10 {
        OVER.fetch_add(1, Ordering::Relaxed);
    }
    let slot = (delta_us / BUCKET_US) as usize;
    let index = if slot >= BUCKETS { BUCKETS - 1 } else { slot };
    unsafe {
        (*addr_of_mut!(HIST))[index] += 1;
        interrupts::restore(flags);
    }
}

pub fn record_work(us: u64) {
    WORK_SUM.fetch_add(us, Ordering::Relaxed);
    if us > WORK_MAX.load(Ordering::Relaxed) {
        WORK_MAX.store(us, Ordering::Relaxed);
    }
}

pub fn frames() -> u64 {
    COUNT.load(Ordering::Relaxed)
}

pub fn percentile(percent: u64) -> u64 {
    let count = COUNT.load(Ordering::Relaxed);
    if count == 0 {
        return 0;
    }
    let need = (count * percent + 99) / 100;
    let mut acc = 0u64;
    unsafe {
        let hist = addr_of_mut!(HIST);
        let mut i = 0usize;
        while i < BUCKETS {
            acc += (*hist)[i] as u64;
            if acc >= need {
                return (i as u64 + 1) * BUCKET_US;
            }
            i += 1;
        }
    }
    BUCKETS as u64 * BUCKET_US
}

pub fn report() {
    let count = COUNT.load(Ordering::Relaxed);
    if count == 0 {
        kprintln!("perf: no samples");
        return;
    }
    let target = TARGET.load(Ordering::Relaxed);
    let missed = MISSED.load(Ordering::Relaxed);
    kprintln!("perf: target {} us = {} fps", target, (1_000_000 + target / 2) / target);
    kprintln!("perf: frames {} late {} = {}%", count, missed, missed * 100 / count);
    let over = OVER.load(Ordering::Relaxed);
    kprintln!("perf: over budget {} = {}%", over, over * 100 / count);
    kprintln!(
        "perf: min {} avg {} max {} us",
        MIN.load(Ordering::Relaxed),
        SUM.load(Ordering::Relaxed) / count,
        MAX.load(Ordering::Relaxed)
    );
    kprintln!("perf: p50 {} p99 {} us", percentile(50), percentile(99));
    kprintln!(
        "perf: work avg {} max {} us per frame",
        WORK_SUM.load(Ordering::Relaxed) / count,
        WORK_MAX.load(Ordering::Relaxed)
    );
}
