use crate::arch::x86_64::{gdt, interrupts, syscall};
use crate::drivers::{pic, pit, tsc};
use crate::kprintln;
use crate::mm::{paging, pmm, vmm};
use crate::proc::layout;
use core::arch::{asm, global_asm};
use core::ptr::{addr_of, addr_of_mut};
use core::sync::atomic::{AtomicBool, Ordering};

pub const MAX_TASKS: usize = 12;
const STACK_SIZE: usize = 16384;
const AGE_CAP: u64 = 1000;
const MMAP_PAGES: usize = (layout::MMAP_SPAN / 4096) as usize;
const MMAP_BYTES: usize = MMAP_PAGES / 8;
const MMAP_MAX: u64 = 0x10_0000;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Class {
    Idle = 0,
    Normal = 1,
    High = 2,
    Realtime = 3,
}

impl Class {
    pub fn label(self) -> &'static str {
        match self {
            Class::Idle => "idle",
            Class::Normal => "norm",
            Class::High => "high",
            Class::Realtime => "rt",
        }
    }

    fn weight(self) -> i64 {
        match self {
            Class::Idle => 0,
            Class::Normal => 10,
            Class::High => 30,
            Class::Realtime => 100,
        }
    }

    fn quantum(self) -> u64 {
        let ms = match self {
            Class::Realtime => 2,
            Class::High => 4,
            Class::Normal => 6,
            Class::Idle => 10,
        };
        pit::ms(ms).max(1)
    }

    pub fn parse(value: u64) -> Option<Class> {
        match value {
            0 => Some(Class::Idle),
            1 => Some(Class::Normal),
            2 => Some(Class::High),
            3 => Some(Class::Realtime),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum State {
    Empty,
    Ready,
    Running,
    Sleeping,
    Waiting,
    WaitingChild,
    Done,
}

impl State {
    pub fn label(self) -> &'static str {
        match self {
            State::Empty => "empty",
            State::Ready => "ready",
            State::Running => "run",
            State::Sleeping => "sleep",
            State::Waiting => "wait",
            State::WaitingChild => "wchild",
            State::Done => "done",
        }
    }
}

#[derive(Clone, Copy)]
pub struct Task {
    pub pid: u32,
    pub name: &'static str,
    pub state: State,
    pub entry: fn(),
    pub ring: u8,
    pub class: Class,
    pub cr3: u64,
    pub exit: u64,
    pub max_latency: u64,
    pub sum_latency: u64,
    pub dispatches: u32,
    pub cpu_us: u64,
    last_run: u64,
    wake_us: u64,
    ready_at: u64,
    ctx: u64,
    kstack: u64,
    guard: u64,
    parent: u32,
    wait_child: u32,
    mmap_base: u64,
    switches: u32,
    pub slices: u32,
}

#[repr(C, align(16))]
struct Stacks([u8; STACK_SIZE * MAX_TASKS]);

static mut STACKS: Stacks = Stacks([0; STACK_SIZE * MAX_TASKS]);
static mut MMAP_BITS: [[u8; MMAP_BYTES]; MAX_TASKS] = [[0; MMAP_BYTES]; MAX_TASKS];
static mut TABLE: [Task; MAX_TASKS] = [Task {
    pid: 0,
    name: "",
    state: State::Empty,
    entry: || {},
    ring: 0,
    class: Class::Normal,
    cr3: 0,
    exit: 0,
    max_latency: 0,
    sum_latency: 0,
    dispatches: 0,
    cpu_us: 0,
    last_run: 0,
    wake_us: 0,
    ready_at: 0,
    ctx: 0,
    kstack: 0,
    guard: 0,
    parent: 0,
    wait_child: 0,
    mmap_base: 0,
    switches: 0,
    slices: 0,
}; MAX_TASKS];
static mut CURRENT: usize = 0;
static mut DEADLINE: u64 = 0;
static ARMED: AtomicBool = AtomicBool::new(false);
static REQUEST: AtomicBool = AtomicBool::new(false);
static IN_IDLE: AtomicBool = AtomicBool::new(false);
static IDLE_US: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

extern "C" {
    fn ozvyx_timer_stub();
}

global_asm!(
    ".global ozvyx_timer_stub",
    "ozvyx_timer_stub:",
    "push rax",
    "push rcx",
    "push rdx",
    "push rbx",
    "push rbp",
    "push rsi",
    "push rdi",
    "push r8",
    "push r9",
    "push r10",
    "push r11",
    "push r12",
    "push r13",
    "push r14",
    "push r15",
    "mov rdi, rsp",
    "call ozvyx_preempt",
    "mov rsp, rax",
    "mov ax, 0x10",
    "mov ds, ax",
    "mov es, ax",
    "pop r15",
    "pop r14",
    "pop r13",
    "pop r12",
    "pop r11",
    "pop r10",
    "pop r9",
    "pop r8",
    "pop rdi",
    "pop rsi",
    "pop rbp",
    "pop rbx",
    "pop rdx",
    "pop rcx",
    "pop rax",
    "iretq",
    options(raw)
);

extern "C" fn trampoline() {
    let entry = unsafe { (*addr_of!(TABLE))[CURRENT].entry };
    entry();
    unsafe {
        (*addr_of_mut!(TABLE))[CURRENT].state = State::Done;
    }
    loop {
        yield_now();
    }
}

fn stack_top(slot: usize) -> u64 {
    addr_of!(STACKS) as u64 + ((slot + 1) * STACK_SIZE) as u64
}

unsafe fn clear_mmap(slot: usize) {
    let bits = addr_of_mut!(MMAP_BITS);
    let mut i = 0usize;
    while i < MMAP_BYTES {
        (*bits)[slot][i] = 0;
        i += 1;
    }
}

unsafe fn bit_set(slot: usize, page: usize, value: bool) {
    let bits = addr_of_mut!(MMAP_BITS);
    let byte = page / 8;
    let mask = 1u8 << (page % 8);
    if value {
        (*bits)[slot][byte] |= mask;
    } else {
        (*bits)[slot][byte] &= !mask;
    }
}

unsafe fn bit_get(slot: usize, page: usize) -> bool {
    let bits = addr_of!(MMAP_BITS);
    (*bits)[slot][page / 8] & (1u8 << (page % 8)) != 0
}

unsafe fn find_run(slot: usize, pages: usize) -> Option<usize> {
    let mut start = 0usize;
    while start + pages <= MMAP_PAGES {
        let mut ok = true;
        let mut i = 0usize;
        while i < pages {
            if bit_get(slot, start + i) {
                ok = false;
                break;
            }
            i += 1;
        }
        if ok {
            return Some(start);
        }
        start += 1;
    }
    None
}

pub fn mmap_current(len: u64) -> Option<u64> {
    if len == 0 || len > MMAP_MAX {
        return None;
    }
    let pages = ((len + 4095) / 4096) as usize;
    unsafe {
        let slot = CURRENT;
        let task = &(*addr_of!(TABLE))[slot];
        let root = task.cr3;
        let base = task.mmap_base;
        if root == 0 || base == 0 {
            return None;
        }
        let start = find_run(slot, pages)?;
        let mut done = 0usize;
        while done < pages {
            let page = start + done;
            let frame = match pmm::alloc() {
                Some(f) => f,
                None => break,
            };
            let va = base + (page as u64) * 4096;
            if !paging::map_4k(root, va, frame, paging::WRITABLE | paging::USER | paging::NOEXEC) {
                pmm::free(frame);
                break;
            }
            bit_set(slot, page, true);
            done += 1;
        }
        if done != pages {
            let mut i = 0usize;
            while i < done {
                let page = start + i;
                let va = base + (page as u64) * 4096;
                if let Some(pa) = paging::translate(root, va) {
                    paging::unmap(root, va);
                    pmm::free(pa & paging::ADDR_MASK);
                }
                bit_set(slot, page, false);
                i += 1;
            }
            return None;
        }
        Some(base + (start as u64) * 4096)
    }
}

pub fn munmap_current(addr: u64, len: u64) -> Option<u64> {
    if addr % 4096 != 0 || len == 0 || len > layout::MMAP_SPAN {
        return None;
    }
    let pages = ((len + 4095) / 4096) as usize;
    unsafe {
        let slot = CURRENT;
        let task = &(*addr_of!(TABLE))[slot];
        let root = task.cr3;
        let base = task.mmap_base;
        if root == 0 || base == 0 || addr < base {
            return None;
        }
        let offset = addr - base;
        if offset % 4096 != 0 {
            return None;
        }
        let start = (offset / 4096) as usize;
        if start + pages > MMAP_PAGES {
            return None;
        }
        let mut freed = 0u64;
        let mut i = 0usize;
        while i < pages {
            let page = start + i;
            i += 1;
            if !bit_get(slot, page) {
                continue;
            }
            let va = base + (page as u64) * 4096;
            if let Some(pa) = paging::translate(root, va) {
                paging::unmap(root, va);
                pmm::free(pa & paging::ADDR_MASK);
                freed += 1;
            }
            bit_set(slot, page, false);
        }
        Some(freed)
    }
}

pub fn mprotect_current(addr: u64, len: u64, flags: u64) -> bool {
    let write = flags & 2 != 0;
    let exec = flags & 4 != 0;
    if write && exec {
        return false;
    }
    if addr % 4096 != 0 || len == 0 || len > layout::CODE_SPAN + layout::MMAP_SPAN {
        return false;
    }
    let pages = ((len + 4095) / 4096) as usize;
    unsafe {
        let task = &(*addr_of!(TABLE))[CURRENT];
        let root = task.cr3;
        if root == 0 {
            return false;
        }
        let stack_lo = task.guard;
        let stack_hi = task.guard + (layout::STACK_PAGES + 1) * 4096;
        let mut prot = paging::USER;
        if write {
            prot |= paging::WRITABLE;
        }
        if !exec {
            prot |= paging::NOEXEC;
        }
        let mut i = 0usize;
        while i < pages {
            let va = addr + (i as u64) * 4096;
            i += 1;
            if exec && va >= stack_lo && va < stack_hi {
                return false;
            }
            let pa = match paging::translate_user(root, va) {
                Some(p) => p & paging::ADDR_MASK,
                None => return false,
            };
            if !paging::map_4k(root, va, pa, prot) {
                return false;
            }
        }
    }
    true
}

unsafe fn seed(slot: usize, ring: u8, entry: u64, user_stack: u64) -> u64 {
    let top = stack_top(slot);
    let mut sp = top;
    let mut push = |value: u64| {
        sp -= 8;
        *(sp as *mut u64) = value;
    };
    if ring == 3 {
        push(0x1B);
        push(user_stack);
        push(0x202);
        push(0x23);
    } else {
        push(0x10);
        push(top);
        push(0x202);
        push(0x08);
    }
    push(entry);
    let mut i = 0;
    while i < 15 {
        push(0);
        i += 1;
    }
    sp
}

fn free_slot() -> Option<usize> {
    unsafe {
        let table = addr_of!(TABLE);
        let mut slot = 1usize;
        while slot < MAX_TASKS {
            let state = (*table)[slot].state;
            if (state == State::Empty || state == State::Done) && (*table)[slot].cr3 == 0 {
                return Some(slot);
            }
            slot += 1;
        }
    }
    None
}

pub fn init() {
    unsafe {
        let table = addr_of_mut!(TABLE);
        let mut slot = 0usize;
        while slot < MAX_TASKS {
            (*table)[slot].state = State::Empty;
            (*table)[slot].cr3 = 0;
            clear_mmap(slot);
            crate::fs::fd::clear(slot);
            slot += 1;
        }
        (*table)[0] = Task {
            pid: 0,
            name: "kernel",
            state: State::Running,
            entry: || {},
            ring: 0,
            class: Class::High,
            cr3: 0,
            exit: 0,
            max_latency: 0,
            sum_latency: 0,
            dispatches: 0,
            cpu_us: 0,
            last_run: tsc::micros(),
            wake_us: 0,
            ready_at: 0,
            ctx: 0,
            kstack: gdt::kernel_stack_top(),
            guard: 0,
            parent: 0,
            wait_child: 0,
            mmap_base: 0,
            switches: 0,
            slices: 0,
        };
        CURRENT = 0;
        DEADLINE = 0;
    }
    REQUEST.store(false, Ordering::Relaxed);
    ARMED.store(false, Ordering::Relaxed);
    interrupts::set_handler(0x20, ozvyx_timer_stub as *const () as u64);
}

pub fn spawn(name: &'static str, entry: fn()) -> Option<u32> {
    let slot = free_slot()?;
    unsafe {
        clear_mmap(slot);
        crate::fs::fd::clear(slot);
        let ctx = seed(slot, 0, trampoline as *const () as u64, 0);
        (*addr_of_mut!(TABLE))[slot] = Task {
            pid: slot as u32,
            name,
            state: State::Ready,
            entry,
            ring: 0,
            class: Class::Normal,
            cr3: 0,
            exit: 0,
            max_latency: 0,
            sum_latency: 0,
            dispatches: 0,
            cpu_us: 0,
            last_run: 0,
            wake_us: 0,
            ready_at: pit::ticks(),
            ctx,
            kstack: stack_top(slot),
            guard: 0,
            parent: 0,
            wait_child: 0,
            mmap_base: 0,
            switches: 0,
            slices: 0,
        };
    }
    unsafe { (*addr_of_mut!(TABLE))[slot].parent = CURRENT as u32 };
    Some(slot as u32)
}

pub fn attach(name: &'static str, cr3: u64, entry: u64, user_stack: u64, guard: u64, mmap: u64) -> Option<u32> {
    let slot = free_slot()?;
    unsafe {
        clear_mmap(slot);
        crate::fs::fd::clear(slot);
        let ctx = seed(slot, 3, entry, user_stack);
        (*addr_of_mut!(TABLE))[slot] = Task {
            pid: slot as u32,
            name,
            state: State::Ready,
            entry: || {},
            ring: 3,
            class: Class::Normal,
            cr3,
            exit: 0,
            max_latency: 0,
            sum_latency: 0,
            dispatches: 0,
            cpu_us: 0,
            last_run: 0,
            wake_us: 0,
            ready_at: pit::ticks(),
            ctx,
            kstack: stack_top(slot),
            guard,
            parent: 0,
            wait_child: 0,
            mmap_base: mmap,
            switches: 0,
            slices: 0,
        };
    }
    unsafe { (*addr_of_mut!(TABLE))[slot].parent = CURRENT as u32 };
    Some(slot as u32)
}

pub fn set_class(pid: u32, value: u64, restricted: bool) -> bool {
    let class = match Class::parse(value) {
        Some(c) => c,
        None => return false,
    };
    let slot = pid as usize;
    if slot >= MAX_TASKS {
        return false;
    }
    unsafe {
        let table = addr_of_mut!(TABLE);
        let state = (*table)[slot].state;
        if state == State::Empty || state == State::Done {
            return false;
        }
        if restricted && (slot != CURRENT || class > (*table)[slot].class) {
            return false;
        }
        (*table)[slot].class = class;
    }
    true
}

pub fn class_of(pid: u32) -> Option<Class> {
    let slot = pid as usize;
    if slot >= MAX_TASKS {
        return None;
    }
    unsafe {
        let task = &(*addr_of!(TABLE))[slot];
        if task.state == State::Empty {
            None
        } else {
            Some(task.class)
        }
    }
}

pub fn arm() {
    ARMED.store(true, Ordering::Relaxed);
}

pub fn current() -> usize {
    unsafe { CURRENT }
}

pub fn current_guard() -> u64 {
    unsafe { (*addr_of!(TABLE))[CURRENT].guard }
}

pub fn in_user_task() -> bool {
    unsafe { (*addr_of!(TABLE))[CURRENT].ring == 3 }
}

pub fn finish_current(code: u64) {
    unsafe {
        let table = addr_of_mut!(TABLE);
        let me = CURRENT as u32;
        (*table)[CURRENT].exit = code;
        (*table)[CURRENT].state = State::Done;
        let mut slot = 1usize;
        while slot < MAX_TASKS {
            if (*table)[slot].state == State::WaitingChild && (*table)[slot].wait_child == me {
                (*table)[slot].state = State::Ready;
                (*table)[slot].ready_at = pit::ticks();
                (*table)[slot].wait_child = 0;
                crate::power::wakeup();
            }
            slot += 1;
        }
    }
}

unsafe fn realtime_pending(cur: usize) -> bool {
    let table = addr_of!(TABLE);
    if (*table)[cur].class == Class::Realtime {
        return false;
    }
    let mut slot = 1usize;
    while slot < MAX_TASKS {
        let task = &(*table)[slot];
        if task.state == State::Ready && task.class == Class::Realtime {
            return true;
        }
        slot += 1;
    }
    false
}

unsafe fn pick_next(cur: usize) -> usize {
    let table = addr_of!(TABLE);
    let now = pit::ticks();
    let mut best = cur;
    let mut best_score = i64::MIN;
    let mut step = 1usize;
    while step < MAX_TASKS {
        let slot = (cur + step) % MAX_TASKS;
        step += 1;
        let task = &(*table)[slot];
        if task.state != State::Ready {
            continue;
        }
        let wait = now.saturating_sub(task.ready_at);
        let age = if wait > AGE_CAP { AGE_CAP as i64 } else { wait as i64 };
        let score = task.class.weight() + age;
        if score > best_score {
            best_score = score;
            best = slot;
        }
    }
    best
}

#[no_mangle]
pub extern "C" fn ozvyx_preempt(frame: u64) -> u64 {
    pit::tick();
    pic::eoi(0);

    if !ARMED.load(Ordering::Relaxed) {
        return frame;
    }

    unsafe {
        let now = pit::ticks();
        let now_us = tsc::micros();
        let acct = addr_of_mut!(TABLE);
        let who = CURRENT;
        let span = now_us.saturating_sub((*acct)[who].last_run);
        if IN_IDLE.load(Ordering::Relaxed) {
            IDLE_US.fetch_add(span, Ordering::Relaxed);
        } else {
            (*acct)[who].cpu_us += span;
        }
        (*acct)[who].last_run = now_us;
        let table = addr_of_mut!(TABLE);
        let mut wslot = 1usize;
        while wslot < MAX_TASKS {
            if (*table)[wslot].state == State::Sleeping && now_us >= (*table)[wslot].wake_us {
                (*table)[wslot].state = State::Ready;
                (*table)[wslot].ready_at = now;
            }
            wslot += 1;
        }

        let mut runnable = false;
        let mut probe = 1usize;
        while probe < MAX_TASKS {
            let state = (*addr_of!(TABLE))[probe].state;
            if state == State::Ready || state == State::Running {
                runnable = true;
                break;
            }
            probe += 1;
        }
        crate::power::tick(!runnable);
        let cur = CURRENT;
        let requested = REQUEST.swap(false, Ordering::Relaxed);
        let urgent = realtime_pending(cur);
        if !requested && !urgent && now < DEADLINE {
            return frame;
        }

        let next = pick_next(cur);
        DEADLINE = now + (*table)[next].class.quantum();
        if next == cur {
            return frame;
        }

        if (*table)[cur].state == State::Running {
            (*table)[cur].state = State::Ready;
            (*table)[cur].ready_at = now;
        }
        (*table)[cur].ctx = frame;

        let latency = now.saturating_sub((*table)[next].ready_at);
        if latency > (*table)[next].max_latency {
            (*table)[next].max_latency = latency;
        }
        (*table)[next].sum_latency += latency;
        (*table)[next].dispatches += 1;
        (*table)[next].state = State::Running;
        (*table)[next].switches += 1;
        (*table)[next].slices += 1;
        (*table)[next].ready_at = now;
        (*table)[next].last_run = now_us;
        CURRENT = next;

        let kstack = (*table)[next].kstack;
        gdt::set_rsp0(kstack);
        syscall::set_kernel_rsp(kstack);

        let cr3 = (*table)[next].cr3;
        let target = if cr3 != 0 { cr3 } else { vmm::root() };
        if paging::current_root() != target {
            paging::activate(target);
        }

        (*table)[next].ctx
    }
}

pub fn block_on_port() -> bool {
    unsafe {
        if CURRENT == 0 {
            return false;
        }
        (*addr_of_mut!(TABLE))[CURRENT].state = State::Waiting;
    }
    REQUEST.store(true, Ordering::Relaxed);
    unsafe { asm!("sti", "hlt") };
    true
}

pub fn wake_port(slot: usize) {
    if slot >= MAX_TASKS {
        return;
    }
    unsafe {
        let table = addr_of_mut!(TABLE);
        if (*table)[slot].state == State::Waiting {
            (*table)[slot].state = State::Ready;
            (*table)[slot].ready_at = pit::ticks();
            crate::power::wakeup();
        }
    }
}

pub fn sleep_us(duration_us: u64) {
    unsafe {
        if CURRENT == 0 {
            return;
        }
        crate::power::wakeup();
        let table = addr_of_mut!(TABLE);
        (*table)[CURRENT].wake_us = tsc::micros() + duration_us;
        (*table)[CURRENT].state = State::Sleeping;
    }
    REQUEST.store(true, Ordering::Relaxed);
    unsafe { asm!("hlt") };
}

pub fn idle() {
    IN_IDLE.store(true, Ordering::Relaxed);
    unsafe { asm!("hlt") };
    IN_IDLE.store(false, Ordering::Relaxed);
}

pub fn idle_us() -> u64 {
    IDLE_US.load(Ordering::Relaxed)
}

pub fn current_cpu_us() -> u64 {
    unsafe { (*addr_of!(TABLE))[CURRENT].cpu_us }
}

pub fn yield_now() {
    REQUEST.store(true, Ordering::Relaxed);
    unsafe { asm!("hlt") };
}

pub fn wait_child(pid: u32, block: bool) -> Option<u64> {
    let slot = pid as usize;
    if slot == 0 || slot >= MAX_TASKS {
        return None;
    }
    loop {
        unsafe {
            let table = addr_of_mut!(TABLE);
            if (*table)[slot].parent != CURRENT as u32 {
                return None;
            }
            let state = (*table)[slot].state;
            if state == State::Empty {
                return None;
            }
            if state == State::Done {
                let code = (*table)[slot].exit;
                if (*table)[slot].cr3 != 0 {
                    crate::proc::destroy_space((*table)[slot].cr3);
                    (*table)[slot].cr3 = 0;
                    (*table)[slot].mmap_base = 0;
                    clear_mmap(slot);
                    crate::fs::fd::clear(slot);
                }
                (*table)[slot].state = State::Empty;
                return Some(code);
            }
        }
        if !block || unsafe { CURRENT } == 0 {
            return None;
        }
        unsafe {
            let table = addr_of_mut!(TABLE);
            (*table)[CURRENT].wait_child = pid;
            (*table)[CURRENT].state = State::WaitingChild;
        }
        REQUEST.store(true, Ordering::Relaxed);
        unsafe { asm!("sti", "hlt") };
    }
}

pub fn reap_orphans() -> usize {
    let mut freed = 0usize;
    unsafe {
        let table = addr_of_mut!(TABLE);
        let mut slot = 1usize;
        while slot < MAX_TASKS {
            if (*table)[slot].state == State::Done && (*table)[slot].cr3 != 0 {
                let p = (*table)[slot].parent as usize;
                let alive = p < MAX_TASKS
                    && p != slot
                    && (*table)[p].state != State::Empty
                    && (*table)[p].state != State::Done;
                if !alive {
                    crate::proc::destroy_space((*table)[slot].cr3);
                    (*table)[slot].cr3 = 0;
                    (*table)[slot].mmap_base = 0;
                    clear_mmap(slot);
                    crate::fs::fd::clear(slot);
                    (*table)[slot].state = State::Empty;
                    freed += 1;
                }
            }
            slot += 1;
        }
    }
    freed
}

pub fn kill(pid: u32) -> bool {
    let slot = pid as usize;
    if slot == 0 || slot >= MAX_TASKS {
        return false;
    }
    unsafe {
        let table = addr_of_mut!(TABLE);
        let state = (*table)[slot].state;
        if state == State::Empty || state == State::Done || slot == CURRENT {
            return false;
        }
        (*table)[slot].state = State::Done;
        (*table)[slot].wake_us = 0;
    }
    true
}

pub fn reap() -> usize {
    let mut freed = 0usize;
    unsafe {
        let table = addr_of_mut!(TABLE);
        let mut slot = 1usize;
        while slot < MAX_TASKS {
            if (*table)[slot].state == State::Done && (*table)[slot].cr3 != 0 {
                crate::proc::destroy_space((*table)[slot].cr3);
                (*table)[slot].cr3 = 0;
                (*table)[slot].mmap_base = 0;
                clear_mmap(slot);
                crate::fs::fd::clear(slot);
                freed += 1;
            }
            slot += 1;
        }
    }
    freed
}

pub fn report() {
    unsafe {
        let table = addr_of!(TABLE);
        let mut slot = 0usize;
        while slot < MAX_TASKS {
            let t = &(*table)[slot];
            if t.state != State::Empty {
                kprintln!(
                    "{:<3} {:<8} r{} {:<5} {:<5} sw{:<4} sl{:<4} {:#x}",
                    t.pid, t.name, t.ring, t.class.label(), t.state.label(),
                    t.switches, t.slices, t.cr3
                );
            }
            slot += 1;
        }
    }
}

pub fn latency_report() {
    unsafe {
        let table = addr_of!(TABLE);
        let mut slot = 0usize;
        while slot < MAX_TASKS {
            let t = &(*table)[slot];
            if t.state != State::Empty && t.dispatches > 0 {
                kprintln!(
                    "{:<3} {:<8} {:<5} max {:<4} avg {}",
                    t.pid, t.name, t.class.label(), t.max_latency,
                    t.sum_latency / t.dispatches as u64
                );
            }
            slot += 1;
        }
    }
}

pub fn cpu_report() {
    let span = tsc::micros().max(1);
    let idle = IDLE_US.load(Ordering::Relaxed);
    kprintln!("idle {:<9} {}%", idle, idle * 100 / span);
    let total = span;
    unsafe {
        let table = addr_of!(TABLE);
        let mut slot = 0usize;
        while slot < MAX_TASKS {
            let t = &(*table)[slot];
            if t.state != State::Empty {
                kprintln!(
                    "{:<3} {:<8} {:<5} cpu {:<9} {}%",
                    t.pid, t.name, t.class.label(), t.cpu_us,
                    t.cpu_us * 100 / total
                );
            }
            slot += 1;
        }
    }
}
