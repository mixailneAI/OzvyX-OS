use crate::kprintln;
use core::arch::global_asm;
use core::ptr::{addr_of, addr_of_mut};

pub const MAX_TASKS: usize = 8;
const STACK_SIZE: usize = 16384;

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
}; MAX_TASKS];
static mut CURRENT: usize = 0;

extern "C" {
    fn ozvyx_switch(current_ctx: *mut u64, next_ctx: u64);
}

global_asm!(
    ".global ozvyx_switch",
    "ozvyx_switch:",
    "push rbp",
    "push rbx",
    "push r12",
    "push r13",
    "push r14",
    "push r15",
    "mov [rdi], rsp",
    "mov rsp, rsi",
    "pop r15",
    "pop r14",
    "pop r13",
    "pop r12",
    "pop rbx",
    "pop rbp",
    "ret",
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
        };
        CURRENT = 0;
    }
}

pub fn spawn(name: &'static str, entry: fn()) -> Option<u32> {
    unsafe {
        let table = addr_of_mut!(TABLE);
        let mut slot = 1usize;
        while slot < MAX_TASKS {
            if (*table)[slot].state == State::Empty || (*table)[slot].state == State::Done {
                let ret_slot = stack_top(slot) - 16;
                *(ret_slot as *mut u64) = trampoline as *const () as u64;
                let mut sp = ret_slot - 48;
                let mut i = 0;
                while i < 6 {
                    *(sp as *mut u64) = 0;
                    sp += 8;
                    i += 1;
                }
                (*table)[slot] = Task {
                    pid: slot as u32,
                    name,
                    state: State::Ready,
                    entry,
                    ctx: ret_slot - 48,
                    switches: 0,
                };
                return Some(slot as u32);
            }
            slot += 1;
        }
    }
    None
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

pub fn yield_now() {
    unsafe {
        let current = CURRENT;
        let next = pick_next(current);
        if next == current {
            return;
        }
        let table = addr_of_mut!(TABLE);
        if current != 0 && (*table)[current].state == State::Running {
            (*table)[current].state = State::Ready;
        }
        (*table)[next].state = State::Running;
        (*table)[next].switches += 1;
        CURRENT = next;
        let slot = addr_of_mut!((*table)[current].ctx);
        ozvyx_switch(slot, (*table)[next].ctx);
    }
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
    while pending() {
        yield_now();
    }
}

pub fn report() {
    unsafe {
        let table = addr_of!(TABLE);
        let mut slot = 0usize;
        while slot < MAX_TASKS {
            let task = &(*table)[slot];
            if task.state != State::Empty {
                kprintln!("{:<3} {:<8} {:<6} {}", task.pid, task.name, task.state.label(), task.switches);
            }
            slot += 1;
        }
    }
}
