use crate::drivers::pit;
use crate::kprintln;
use core::sync::atomic::{AtomicU64, Ordering};

static IDLE: AtomicU64 = AtomicU64::new(0);
static BUSY: AtomicU64 = AtomicU64::new(0);
static WAKES: AtomicU64 = AtomicU64::new(0);
static MARK: AtomicU64 = AtomicU64::new(0);

pub fn tick(idle: bool) {
    if idle {
        IDLE.fetch_add(1, Ordering::Relaxed);
    } else {
        BUSY.fetch_add(1, Ordering::Relaxed);
    }
}

pub fn wakeup() {
    WAKES.fetch_add(1, Ordering::Relaxed);
}

pub fn reset() {
    IDLE.store(0, Ordering::Relaxed);
    BUSY.store(0, Ordering::Relaxed);
    WAKES.store(0, Ordering::Relaxed);
    MARK.store(pit::ticks(), Ordering::Relaxed);
}

pub fn idle_percent() -> u64 {
    let idle = IDLE.load(Ordering::Relaxed);
    let busy = BUSY.load(Ordering::Relaxed);
    let total = idle + busy;
    if total == 0 {
        0
    } else {
        idle * 100 / total
    }
}

pub fn report() {
    let idle = IDLE.load(Ordering::Relaxed);
    let busy = BUSY.load(Ordering::Relaxed);
    let total = idle + busy;
    if total == 0 {
        kprintln!("power: no samples");
        return;
    }
    let span = pit::ticks().saturating_sub(MARK.load(Ordering::Relaxed)).max(1);
    let wakes = WAKES.load(Ordering::Relaxed);
    let hz = pit::HZ as u64;
    kprintln!("power: idle {}% busy {}%", idle * 100 / total, busy * 100 / total);
    kprintln!(
        "power: window {} ms, samples {}",
        span * 1000 / hz,
        total
    );
    kprintln!("power: wakeups {} = {}/s", wakes, wakes * hz / span);
    kprintln!("power: idle means no task besides kernel runnable");
}
