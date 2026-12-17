#![allow(dead_code)]
#![no_std]
#![no_main]
#![feature(abi_x86_interrupt)]

extern crate alloc;

mod arch;
mod drivers;
mod fs;
mod graphics;
mod ipc;
mod log;
mod mm;
mod perf;
mod power;
mod proc;
mod sec;
mod shell;

use alloc::boxed::Box;
use core::arch::asm;
use core::panic::PanicInfo;

fn task_alpha() {
    let mut i = 0;
    while i < 3 {
        kprintln!("  alpha {}", i);
        i += 1;
    }
}

static HOG_SPINS: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

pub fn hog_spins() -> u64 {
    HOG_SPINS.load(core::sync::atomic::Ordering::Relaxed)
}

fn task_hog() {
    kprintln!("  hog: spinning without yield, 'kill 4' to stop");
    loop {
        HOG_SPINS.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
        core::hint::spin_loop();
    }
}

fn task_beta() {
    let mut i = 0;
    while i < 3 {
        kprintln!("  beta  {}", i);
        i += 1;
    }
}

fn task_gamma() {
    let mut i = 0;
    while i < 3 {
        kprintln!("  gamma {}", i);
        i += 1;
    }
}

fn task_render() {
    let mut i = 0;
    while i < 4 {
        let before = drivers::pit::ticks();
        proc::sched::yield_now();
        let after = drivers::pit::ticks();
        kprintln!("  render {} resume {} ticks", i, after.saturating_sub(before));
        i += 1;
    }
}

fn task_perf() {
    let budget = perf::target();
    let mut prev = drivers::tsc::micros();
    let mut deadline = prev + budget;
    let mut frame = 0;
    while frame < 60 {
        let work_start = drivers::tsc::micros();
        let mut acc: u64 = 0;
        let mut k: u64 = 0;
        while k < 5000 {
            acc = acc.wrapping_add(k);
            k += 1;
        }
        perf::record_work(drivers::tsc::micros().saturating_sub(work_start));
        if acc == u64::MAX {
            kprintln!("perf: unreachable");
        }
        let now = drivers::tsc::micros();
        if deadline > now {
            proc::sched::sleep_us(deadline - now);
        }
        let stamp = drivers::tsc::micros();
        perf::record(stamp.saturating_sub(prev));
        prev = stamp;
        deadline += budget;
        frame += 1;
    }
}

fn task_receiver() {
    let slot = proc::sched::current();
    ipc::open(slot);
    kprintln!("ipc: receiver blocked on slot {}", slot);
    if let Some((from, msg)) = ipc::recv_blocking(slot) {
        let len = msg.len as usize;
        if let Ok(text) = core::str::from_utf8(&msg.data[..len]) {
            kprintln!("ipc: receiver woke from {} [{}]", from, text);
        }
    }
}

fn task_bg() {
    loop {
        core::hint::spin_loop();
    }
}

#[no_mangle]
pub extern "C" fn kernel_main() -> ! {
    unsafe { arch::x86_64::entry::zero_bss() };
    arch::x86_64::serial::init();
    arch::x86_64::vga::clear();
    arch::x86_64::interrupts::init();

    kprintln!("OzvyX OS 0.0.26 - kernel online");

    let ram = mm::pmm::init();
    kprintln!("ram: {} MiB, pmm {} frames", ram / 1024, mm::pmm::free_frames());

    if unsafe { mm::vmm::init() } {
        kprintln!("vmm: cr3 {:#x}", mm::vmm::root());
    } else {
        kprintln!("vmm: FAILED");
    }

    if mm::heap::init() {
        let probe = Box::new(7u32);
        kprintln!("heap: 4 MiB, box {}", probe);
        drop(probe);
    } else {
        kprintln!("heap: FAILED");
    }

    sec::rand::seed(drivers::tsc::read());
    arch::x86_64::gdt::init();
    arch::x86_64::interrupts::set_ist(8, 1);
    if arch::x86_64::gdt::loaded() {
        kprintln!("gdt: kernel/user segments, tss loaded");
    } else {
        kprintln!("gdt: FAILED");
    }

    if arch::x86_64::syscall::init() {
        let ident = unsafe { arch::x86_64::syscall::call0(arch::x86_64::syscall::SYS_IDENT) };
        kprintln!("syscall: ident {:#x}", ident);
        let frames = unsafe { arch::x86_64::syscall::call0(arch::x86_64::syscall::SYS_FRAMES) };
        kprintln!("syscall: frames {}", frames);
        let line = b"kernel memory\n";
        let leak = unsafe {
            arch::x86_64::syscall::call2(
                arch::x86_64::syscall::SYS_WRITE,
                line.as_ptr() as u64,
                line.len() as u64,
            )
        };
        kprintln!("syscall: kernel ptr denied {}", leak == arch::x86_64::syscall::DENIED);
        let bad = unsafe { arch::x86_64::syscall::call2(arch::x86_64::syscall::SYS_WRITE, 0xFFFF_FFFF_8000_0000, 32) };
        kprintln!("syscall: bad ptr denied {}", bad == arch::x86_64::syscall::DENIED);
    } else {
        kprintln!("syscall: FAILED");
    }

    fs::init();
    match fs::list("/") {
        Ok(items) => kprintln!("vfs: mounted, {} root entries", items.len()),
        Err(e) => kprintln!("vfs: FAILED {}", e.code()),
    }

    let report = fs::integrity::scan();
    if report.missing == 0 && report.altered == 0 {
        kprintln!("integrity: {} nodes verified", report.total);
    } else {
        kprintln!("integrity: missing {} altered {}", report.missing, report.altered);
        let fixed = fs::integrity::repair();
        kprintln!("integrity: restored {} nodes", fixed);
    }

    let mut fb_ok = false;
    if let Some(dev) = drivers::pci::find_display() {
        drivers::pci::enable_memory(&dev);
        let lfb = drivers::pci::bar0(&dev);
        if lfb != 0 && drivers::vbe::available() && drivers::vbe::set_mode(800, 600, 32) {
            let raw = drivers::vbe::virt_width() as usize;
            let pitch = if raw == 0 { 800 } else { raw };
            graphics::splash::begin(lfb, pitch);
            graphics::splash::progress(20);
            graphics::splash::label("MEMORY");
            fb_ok = true;
            kprintln!("fb: 800x600x32 pitch {}", pitch);
        }
    }
    if !fb_ok {
        kprintln!("fb: unavailable");
    }

    drivers::pic::init();
    drivers::pit::init();
    drivers::pic::enable(0);
    drivers::pic::enable(1);
    drivers::pic::enable(4);
    arch::x86_64::interrupts::enable();
    kprintln!("pic: irq0 irq1 irq4, pit {} Hz", drivers::pit::HZ);
    let ratio = drivers::tsc::calibrate();
    kprintln!("tsc: {} ticks per us", ratio);

    if fb_ok {
        graphics::splash::progress(55);
        graphics::splash::label("DRIVERS");
    }

    let start = drivers::pit::ticks();
    let mut step = 0u64;
    let mut phase = 0usize;
    loop {
        unsafe { asm!("hlt") };
        let elapsed = drivers::pit::ticks() - start;
        let current = elapsed / 60;
        if current != step {
            step = current;
            phase = (phase + 1) % 12;
            if fb_ok {
                graphics::splash::spin(phase);
                let pct = 55 + (elapsed * 45 / 600) as u32;
                graphics::splash::progress(pct);
                if pct >= 100 {
                    graphics::splash::label("READY");
                } else {
                    graphics::splash::label("FILESYSTEM");
                }
            }
        }
        if elapsed >= 600 {
            break;
        }
    }

    kprintln!("stage 6 - entering ring3");
    let exit = proc::spawn_demo();
    kprintln!("proc: exited with {}", exit);
    kprintln!("stage 6 complete - isolation verified");

    proc::sched::init();
    ipc::open(0);
    proc::sched::spawn("alpha", task_alpha);
    proc::sched::spawn("beta", task_beta);
    proc::sched::spawn("gamma", task_gamma);
    proc::sched::spawn("hog", task_hog);
    kprintln!("sched: 4 tasks, per-class quantum, hog never yields");
    proc::sched::arm();
    let mark = drivers::pit::ticks();
    while drivers::pit::ticks() - mark < 200 {
        unsafe { asm!("hlt") };
    }
    kprintln!("sched: hog preempted, shell responsive");
    proc::sched::kill(4);
    proc::sched::reap();

    let a = proc::spawn_user("userA", b"user A: ring3 scheduled\n", false);
    let b = proc::spawn_user("userB", b"user B: ring3 scheduled\n", false);
    let c = proc::spawn_user("uspin", b"user spin: ring3 hog\n", true);
    kprintln!("sched: ring3 pids {:?} {:?} {:?}", a, b, c);
    let mark2 = drivers::pit::ticks();
    while drivers::pit::ticks() - mark2 < 300 {
        unsafe { asm!("hlt") };
    }
    kprintln!("sched: ring3 preempted across address spaces");
    proc::sched::report();
    if let Some(pid) = c {
        proc::sched::kill(pid);
    }
    let freed = proc::sched::reap();
    kprintln!("sched: reaped {} address spaces", freed);
    kprintln!("stage 9 complete - ring3 scheduling");

    let r = proc::sched::spawn("render", task_render);
    let b1 = proc::sched::spawn("bg1", task_bg);
    let b2 = proc::sched::spawn("bg2", task_bg);
    if let Some(p) = r {
        proc::sched::set_class(p, 3, false);
    }
    for p in [b1, b2].into_iter().flatten() {
        proc::sched::set_class(p, 0, false);
    }
    kprintln!("sched: render=rt, bg1/bg2=idle, both spinning");
    let mark3 = drivers::pit::ticks();
    while drivers::pit::ticks() - mark3 < 300 {
        unsafe { asm!("hlt") };
    }
    for p in [b1, b2].into_iter().flatten() {
        proc::sched::kill(p);
    }
    kprintln!("sched: dispatch latency in ticks");
    proc::sched::latency_report();
    kprintln!("stage 10 complete - priority scheduling");

    let l1 = proc::sched::spawn("load1", task_bg);
    let l2 = proc::sched::spawn("load2", task_bg);
    for p in [l1, l2].into_iter().flatten() {
        proc::sched::set_class(p, 0, false);
    }
    perf::reset();
    perf::set_target(16667);
    let pf = proc::sched::spawn("perf60", task_perf);
    if let Some(p) = pf {
        proc::sched::set_class(p, 3, false);
    }
    kprintln!("perf: 60 frames, 60 fps pacer, 2 idle loaders");
    let mark4 = drivers::pit::ticks();
    while drivers::pit::ticks() - mark4 < 1300 {
        unsafe { asm!("hlt") };
    }
    for p in [l1, l2].into_iter().flatten() {
        proc::sched::kill(p);
    }
    perf::report();
    kprintln!("stage 12 complete - frametime metrics");

    proc::elf::describe(proc::DEMO);
    let elf_pid = proc::spawn_elf("elfdemo", proc::DEMO);
    kprintln!("elf: spawned {:?}", elf_pid);
    let mut corrupt = alloc::vec::Vec::from(proc::DEMO);
    if !corrupt.is_empty() {
        corrupt[0] = 0;
    }
    kprintln!("elf: corrupt rejected {}", proc::elf::load(&corrupt).is_none());
    let mark5 = drivers::pit::ticks();
    while drivers::pit::ticks() - mark5 < 200 {
        unsafe { asm!("hlt") };
    }
    let freed2 = proc::sched::reap();
    kprintln!("elf: reaped {} spaces", freed2);
    let c1 = proc::spawn_elf("aslrA", proc::DEMO);
    let c2 = proc::spawn_elf("aslrB", proc::DEMO);
    kprintln!("aslr: two loads {:?} {:?}", c1, c2);
    let m6 = drivers::pit::ticks();
    while drivers::pit::ticks() - m6 < 200 {
        unsafe { asm!("hlt") };
    }
    proc::sched::reap();

    let bad = proc::spawn_elf("crasher", proc::CRASH);
    kprintln!("crash: spawned {:?}", bad);
    let m7 = drivers::pit::ticks();
    while drivers::pit::ticks() - m7 < 300 {
        unsafe { asm!("hlt") };
    }
    proc::sched::reap();
    kprintln!("crash: kernel survived, frames {}", mm::pmm::free_frames());
    kprintln!("stage 16 complete - memory lifecycle, cpu accounting");

    let s1 = proc::sched::spawn("spinA", task_bg);
    let s2 = proc::sched::spawn("spinB", task_bg);
    for p in [s1, s2].into_iter().flatten() {
        proc::sched::set_class(p, 0, false);
    }
    power::reset();
    let m8 = drivers::pit::ticks();
    while drivers::pit::ticks() - m8 < 500 {
        unsafe { asm!("hlt") };
    }
    kprintln!("power: two idle-class spinners running");
    power::report();
    for p in [s1, s2].into_iter().flatten() {
        proc::sched::kill(p);
    }
    proc::sched::reap();

    power::reset();
    let m9 = drivers::pit::ticks();
    while drivers::pit::ticks() - m9 < 500 {
        unsafe { asm!("hlt") };
    }
    kprintln!("power: spinners killed, system quiet");
    power::report();
    let rx = proc::sched::spawn("ipcRx", task_receiver);
    power::reset();
    let m10 = drivers::pit::ticks();
    while drivers::pit::ticks() - m10 < 300 {
        unsafe { asm!("hlt") };
    }
    kprintln!("ipc: receiver parked, measuring idle");
    power::report();
    if let Some(pid) = rx {
        ipc::deliver(0, pid as usize, b"ping from kernel");
    }
    let m11 = drivers::pit::ticks();
    while drivers::pit::ticks() - m11 < 200 {
        unsafe { asm!("hlt") };
    }
    kprintln!("ipc: after delivery");
    power::report();
    proc::sched::reap();
    kprintln!("stage 23 complete - wait/exit, type 'help'");
    shell::prompt();

    let mut last = 0u64;
    loop {
        proc::sched::idle();
        proc::sched::reap_orphans();
        let current = drivers::pit::ticks() / 60;
        if current != last {
            last = current;
            phase = (phase + 1) % 12;
            if fb_ok {
                graphics::splash::spin(phase);
            }
        }
        while let Some(line) = drivers::input::take_line() {
            shell::execute(line.trim());
            shell::prompt();
        }
    }
}

#[panic_handler]
fn panic(info: &PanicInfo) -> ! {
    kprintln!("kernel panic: {}", info);
    loop {
        unsafe { asm!("hlt") };
    }
}
