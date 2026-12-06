use crate::arch::x86_64::interrupts;
use crate::drivers::{pic, pit};
use crate::kprintln;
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
    ctx: u64,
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
    ctx: 0,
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

unsafe fn seed(slot: usize) -> u64 {
    let top = stack_top(slot);
    let mut sp = top;
    let mut push = |value: u64| {
        sp -= 8;
        *(sp as *mut u64) = value;
    };
    push(0x10);
    push(top);
    push(0x202);
    push(0x08);
    push(trampoline as *const () as u64);
    let mut i = 0;
    while i < 15 {
        push(0);
        i += 1;
    }
    sp
}

pub fn init() {
    unsafe {
        let table = addr_of_mut!(TABLE);
        (*table)[0] = Task {
            pid: 0,
            name: "kernel",
            state: State::Running,
            entry: || {},
            ctx: 0,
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
    unsafe {
        let table = addr_of_mut!(TABLE);
        let mut slot = 1usize;
        while slot < MAX_TASKS {
            let state = (*table)[slot].state;
            if state == State::Empty || state == State::Done {
                let ctx = seed(slot);
                (*table)[slot] = Task {
                    pid: slot as u32,
                    name,
                    state: State::Ready,
                    entry,
                    ctx,
                    switches: 0,
                    slices: 0,
                };
                return Some(slot as u32);
            }
            slot += 1;
        }
    }
    None
}

pub fn arm() {
    ARMED.store(true, Ordering::Relaxed);
}

pub fn current() -> usize {
    unsafe { CURRENT }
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
        (*table)[next].ctx
    }
}

pub fn yield_now() {
    REQUEST.store(true, Ordering::Relaxed);
    unsafe { asm!("hlt") };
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

pub fn run() {
    arm();
    while pending() {
        unsafe { asm!("hlt") };
    }
}

pub fn kill(pid: u32) -> bool {
    let slot = pid as usize;
    if slot == 0 || slot >= MAX_TASKS {
        return false;
    }
    unsafe {
        let table = addr_of_mut!(TABLE);
        let state = (*table)[slot].state;
        if state == State::Empty || state == State::Done {
            return false;
        }
        if slot == CURRENT {
            return false;
        }
        (*table)[slot].state = State::Done;
    }
    true
}

pub fn report() {
    unsafe {
        let table = addr_of!(TABLE);
        let mut slot = 0usize;
        while slot < MAX_TASKS {
            let task = &(*table)[slot];
            if task.state != State::Empty {
                kprintln!(
                    "{:<3} {:<8} {:<6} sw {:<4} sl {}",
                    task.pid,
                    task.name,
                    task.state.label(),
                    task.switches,
                    task.slices
                );
            }
            slot += 1;
        }
    }
}
