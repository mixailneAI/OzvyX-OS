use crate::arch::x86_64::{gdt, interrupts, syscall};
use crate::drivers::{pic, pit};
use crate::kprintln;
use crate::mm::{paging, vmm};
use core::arch::{asm, global_asm};
use core::ptr::{addr_of, addr_of_mut};
use core::sync::atomic::{AtomicBool, Ordering};

pub const MAX_TASKS: usize = 8;
const STACK_SIZE: usize = 16384;
const QUANTUM: u64 = 2;

#[derive(Clone, Copy, PartialEq)]
pub enum State {
    Empty,
    Ready,
    Running,
    Done,
}

impl State {
    pub fn label(self) -> &'static str {
        match self {
            State::Empty => "empty",
            State::Ready => "ready",
            State::Running => "run",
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
    pub cr3: u64,
    pub exit: u64,
    ctx: u64,
    kstack: u64,
    switches: u32,
    pub slices: u32,
}

#[repr(C, align(16))]
struct Stacks([u8; STACK_SIZE * MAX_TASKS]);

static mut STACKS: Stacks = Stacks([0; STACK_SIZE * MAX_TASKS]);
static mut TABLE: [Task; MAX_TASKS] = [Task {
    pid: 0,
    name: "",
    state: State::Empty,
    entry: || {},
    ring: 0,
    cr3: 0,
    exit: 0,
    ctx: 0,
    kstack: 0,
    switches: 0,
    slices: 0,
}; MAX_TASKS];
static mut CURRENT: usize = 0;
static mut DEADLINE: u64 = 0;
static ARMED: AtomicBool = AtomicBool::new(false);
static REQUEST: AtomicBool = AtomicBool::new(false);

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
            slot += 1;
        }
        (*table)[0] = Task {
            pid: 0,
            name: "kernel",
            state: State::Running,
            entry: || {},
            ring: 0,
            cr3: 0,
            exit: 0,
            ctx: 0,
            kstack: gdt::kernel_stack_top(),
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
        let ctx = seed(slot, 0, trampoline as *const () as u64, 0);
        (*addr_of_mut!(TABLE))[slot] = Task {
            pid: slot as u32,
            name,
            state: State::Ready,
            entry,
            ring: 0,
            cr3: 0,
            exit: 0,
            ctx,
            kstack: stack_top(slot),
            switches: 0,
            slices: 0,
        };
    }
    Some(slot as u32)
}

pub fn attach(name: &'static str, cr3: u64, entry: u64, user_stack: u64) -> Option<u32> {
    let slot = free_slot()?;
    unsafe {
        let ctx = seed(slot, 3, entry, user_stack);
        (*addr_of_mut!(TABLE))[slot] = Task {
            pid: slot as u32,
            name,
            state: State::Ready,
            entry: || {},
            ring: 3,
            cr3,
            exit: 0,
            ctx,
            kstack: stack_top(slot),
            switches: 0,
            slices: 0,
        };
    }
    Some(slot as u32)
}

pub fn arm() {
    ARMED.store(true, Ordering::Relaxed);
}

pub fn current() -> usize {
    unsafe { CURRENT }
}

pub fn in_user_task() -> bool {
    unsafe { (*addr_of!(TABLE))[CURRENT].ring == 3 }
}

pub fn finish_current(code: u64) {
    unsafe {
        let table = addr_of_mut!(TABLE);
        (*table)[CURRENT].exit = code;
        (*table)[CURRENT].state = State::Done;
    }
}

unsafe fn pick_next(current: usize) -> usize {
    let table = addr_of!(TABLE);
    let mut step = 1usize;
    while step <= MAX_TASKS {
        let slot = (current + step) % MAX_TASKS;
        let state = (*table)[slot].state;
        if state == State::Ready || state == State::Running {
            return slot;
        }
        step += 1;
    }
    current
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
        let requested = REQUEST.swap(false, Ordering::Relaxed);
        if !requested && now < DEADLINE {
            return frame;
        }

        let cur = CURRENT;
        let next = pick_next(cur);
        DEADLINE = now + QUANTUM;
        if next == cur {
            return frame;
        }

        let table = addr_of_mut!(TABLE);
        if (*table)[cur].state == State::Running {
            (*table)[cur].state = State::Ready;
        }
        (*table)[cur].ctx = frame;
        (*table)[next].state = State::Running;
        (*table)[next].switches += 1;
        (*table)[next].slices += 1;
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

pub fn yield_now() {
    REQUEST.store(true, Ordering::Relaxed);
    unsafe { asm!("hlt") };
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
                freed += 1;
            }
            slot += 1;
        }
    }
    freed
}

pub fn pending() -> bool {
    unsafe {
        let table = addr_of!(TABLE);
        let mut slot = 1usize;
        while slot < MAX_TASKS {
            let state = (*table)[slot].state;
            if state == State::Ready || state == State::Running {
                return true;
            }
            slot += 1;
        }
    }
    false
}

pub fn report() {
    unsafe {
        let table = addr_of!(TABLE);
        let mut slot = 0usize;
        while slot < MAX_TASKS {
            let t = &(*table)[slot];
            if t.state != State::Empty {
                kprintln!(
                    "{:<3} {:<8} r{} {:<5} sw{:<4} sl{:<4} {:#x}",
                    t.pid, t.name, t.ring, t.state.label(), t.switches, t.slices, t.cr3
                );
            }
            slot += 1;
        }
    }
}
