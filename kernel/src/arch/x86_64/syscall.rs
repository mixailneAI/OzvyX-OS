use super::gdt;
use crate::drivers::pit;
use crate::kprint;
use crate::mm::{paging, pmm};
use alloc::vec::Vec;
use core::arch::{asm, global_asm};
use core::ptr::addr_of;
use core::sync::atomic::{AtomicU64, Ordering};

const EFER: u32 = 0xC000_0080;
const STAR: u32 = 0xC000_0081;
const LSTAR: u32 = 0xC000_0082;
const SFMASK: u32 = 0xC000_0084;
const KERNEL_GS_BASE: u32 = 0xC000_0102;

pub const USER_BASE: u64 = 0x0000_1000_0000_0000;

pub const SYS_IDENT: u64 = 0;
pub const SYS_WRITE: u64 = 1;
pub const SYS_FRAMES: u64 = 2;
pub const SYS_TICKS: u64 = 3;
pub const SYS_EXIT: u64 = 4;
pub const SYS_SETPRIO: u64 = 5;
pub const SYS_CLOCK: u64 = 6;
pub const SYS_MMAP: u64 = 7;
pub const SYS_MUNMAP: u64 = 8;
pub const SYS_MPROTECT: u64 = 9;
pub const SYS_GETUSAGE: u64 = 10;
pub const SYS_PORT_OPEN: u64 = 11;
pub const SYS_SEND: u64 = 12;
pub const SYS_RECV: u64 = 13;
pub const SYS_OPEN: u64 = 14;
pub const SYS_READ: u64 = 15;
pub const SYS_WRITEF: u64 = 16;
pub const SYS_CLOSE: u64 = 17;
pub const SYS_SPAWN: u64 = 18;
pub const SYS_SEEK: u64 = 19;
pub const SYS_FSTAT: u64 = 20;
pub const DENIED: u64 = u64::MAX;
const WRITE_MAX: u64 = 256;

#[repr(C)]
pub struct CpuLocal {
    user_rsp: u64,
    kernel_rsp: u64,
}

static mut CPU: CpuLocal = CpuLocal { user_rsp: 0, kernel_rsp: 0 };
static EXIT_CODE: AtomicU64 = AtomicU64::new(0);

#[no_mangle]
static mut OZVYX_RESUME_RSP: u64 = 0;
#[no_mangle]
static mut OZVYX_RESUME_RIP: u64 = 0;

extern "C" {
    fn syscall_entry();
    pub fn ozvyx_run_user(entry: u64, stack: u64);
    fn ozvyx_exit_to_kernel() -> !;
}

global_asm!(
    ".global syscall_entry",
    "syscall_entry:",
    "swapgs",
    "mov gs:[0], rsp",
    "mov rsp, gs:[8]",
    "push rcx",
    "push r11",
    "push rdi",
    "push rsi",
    "push rdx",
    "push r8",
    "push r9",
    "push r10",
    "push rbx",
    "push rbp",
    "push r12",
    "push r13",
    "push r14",
    "push r15",
    "mov rcx, r10",
    "call syscall_dispatch",
    "pop r15",
    "pop r14",
    "pop r13",
    "pop r12",
    "pop rbp",
    "pop rbx",
    "pop r10",
    "pop r9",
    "pop r8",
    "pop rdx",
    "pop rsi",
    "pop rdi",
    "pop r11",
    "pop rcx",
    "mov r10, 0x100000000000",
    "cmp rcx, r10",
    "jae .Lsysret",
    "mov r10, gs:[0]",
    "swapgs",
    "push 0x10",
    "push r10",
    "push r11",
    "push 0x08",
    "push rcx",
    "iretq",
    ".Lsysret:",
    "mov rsp, gs:[0]",
    "swapgs",
    "sysretq",
    options(raw)
);

global_asm!(
    ".global ozvyx_run_user",
    "ozvyx_run_user:",
    "mov [rip + OZVYX_RESUME_RSP], rsp",
    "lea rax, [rip + .Lresume]",
    "mov [rip + OZVYX_RESUME_RIP], rax",
    "push 0x1B",
    "push rsi",
    "push 0x202",
    "push 0x23",
    "push rdi",
    "iretq",
    ".Lresume:",
    "ret",
    ".global ozvyx_exit_to_kernel",
    "ozvyx_exit_to_kernel:",
    "mov rsp, [rip + OZVYX_RESUME_RSP]",
    "swapgs",
    "sti",
    "mov rax, [rip + OZVYX_RESUME_RIP]",
    "jmp rax",
    options(raw)
);

unsafe fn wrmsr(msr: u32, value: u64) {
    asm!("wrmsr", in("ecx") msr, in("eax") value as u32, in("edx") (value >> 32) as u32, options(nomem, nostack));
}

unsafe fn rdmsr(msr: u32) -> u64 {
    let low: u32;
    let high: u32;
    asm!("rdmsr", in("ecx") msr, out("eax") low, out("edx") high, options(nomem, nostack));
    ((high as u64) << 32) | low as u64
}

fn copy_user(ptr: u64, len: u64) -> Option<Vec<u8>> {
    if len == 0 || len > WRITE_MAX {
        return None;
    }
    let end = ptr.checked_add(len)?;
    let root = unsafe { paging::current_root() };
    let mut out = Vec::with_capacity(len as usize);
    let mut va = ptr;
    while va < end {
        let pa = unsafe { paging::translate_user(root, va) }?;
        out.push(unsafe { *(pa as *const u8) });
        va += 1;
    }
    Some(out)
}

fn sys_write(ptr: u64, len: u64) -> u64 {
    let bytes = match copy_user(ptr, len) {
        Some(value) => value,
        None => return DENIED,
    };
    match core::str::from_utf8(&bytes) {
        Ok(text) => {
            kprint!("{}", text);
            bytes.len() as u64
        }
        Err(_) => DENIED,
    }
}

pub fn set_kernel_rsp(top: u64) {
    unsafe { CPU.kernel_rsp = top };
}

pub fn reset_exit() {
    EXIT_CODE.store(0, Ordering::Relaxed);
}

pub fn exit_code() -> u64 {
    EXIT_CODE.load(Ordering::Relaxed)
}

#[no_mangle]
pub extern "C" fn syscall_dispatch(number: u64, arg0: u64, arg1: u64, _arg2: u64) -> u64 {
    match number {
        SYS_IDENT => 0x4F5A_5659,
        SYS_WRITE => sys_write(arg0, arg1),
        SYS_FRAMES => pmm::free_frames(),
        SYS_TICKS => pit::ticks(),
        SYS_CLOCK => crate::drivers::tsc::micros(),
        SYS_SPAWN => {
            let buf = match crate::ipc::read_user(arg0, arg1) {
                Some(b) => b,
                None => return DENIED,
            };
            let text = match core::str::from_utf8(&buf[..arg1 as usize]) {
                Ok(t) => t,
                Err(_) => return DENIED,
            };
            let bytes = match crate::fs::read(text) {
                Ok(b) => b,
                Err(_) => return DENIED,
            };
            match crate::proc::spawn_elf("spawned", &bytes) {
                Some(pid) => pid as u64,
                None => DENIED,
            }
        }
        SYS_SEEK => {
            let slot = crate::proc::sched::current();
            match crate::fs::fd::seek(slot, arg0, arg1 as i64, _arg2) {
                Some(pos) => pos,
                None => DENIED,
            }
        }
        SYS_FSTAT => {
            let slot = crate::proc::sched::current();
            if crate::fs::fd::fstat(slot, arg0, arg1) {
                0
            } else {
                DENIED
            }
        }
        SYS_OPEN => {
            let slot = crate::proc::sched::current();
            match crate::fs::fd::open(slot, arg0, arg1, _arg2 != 0) {
                Some(fd) => fd,
                None => DENIED,
            }
        }
        SYS_READ => {
            let slot = crate::proc::sched::current();
            match crate::fs::fd::read(slot, arg0, arg1, _arg2) {
                Some(n) => n,
                None => DENIED,
            }
        }
        SYS_WRITEF => {
            let slot = crate::proc::sched::current();
            match crate::fs::fd::write(slot, arg0, arg1, _arg2) {
                Some(n) => n,
                None => DENIED,
            }
        }
        SYS_CLOSE => {
            if crate::fs::fd::close(crate::proc::sched::current(), arg0) {
                0
            } else {
                DENIED
            }
        }
        SYS_GETUSAGE => crate::proc::sched::current_cpu_us(),
        SYS_PORT_OPEN => {
            if crate::ipc::open(crate::proc::sched::current()) {
                0
            } else {
                DENIED
            }
        }
        SYS_SEND => {
            let from = crate::proc::sched::current() as u32;
            if crate::ipc::sys_send(from, arg0 as u32, arg1, _arg2) {
                0
            } else {
                DENIED
            }
        }
        SYS_RECV => {
            let slot = crate::proc::sched::current();
            match crate::ipc::sys_recv(slot, arg0, arg1) {
                Some((from, len)) => (from as u64) << 32 | len,
                None => DENIED,
            }
        }
        SYS_MMAP => match crate::proc::sched::mmap_current(arg0) {
            Some(addr) => addr,
            None => DENIED,
        },
        SYS_MUNMAP => match crate::proc::sched::munmap_current(arg0, arg1) {
            Some(pages) => pages,
            None => DENIED,
        },
        SYS_MPROTECT => {
            if crate::proc::sched::mprotect_current(arg0, arg1, _arg2) {
                0
            } else {
                DENIED
            }
        }
        SYS_EXIT => {
            EXIT_CODE.store(arg0, Ordering::Relaxed);
            if crate::proc::sched::in_user_task() {
                crate::proc::sched::finish_current(arg0);
                0
            } else {
                unsafe { ozvyx_exit_to_kernel() }
            }
        }
        SYS_SETPRIO => {
            let restricted = crate::proc::sched::in_user_task();
            if crate::proc::sched::set_class(arg0 as u32, arg1, restricted) {
                0
            } else {
                DENIED
            }
        }
        _ => DENIED,
    }
}

pub fn init() -> bool {
    unsafe {
        CPU.kernel_rsp = gdt::kernel_stack_top();
        wrmsr(KERNEL_GS_BASE, addr_of!(CPU) as u64);
        let star = (((gdt::USER_CODE as u64) - 16) << 48) | ((gdt::KERNEL_CODE as u64) << 32);
        wrmsr(STAR, star);
        wrmsr(LSTAR, syscall_entry as *const () as u64);
        wrmsr(SFMASK, 0x200);
        let efer = rdmsr(EFER);
        wrmsr(EFER, efer | 1 | (1 << 11));
        rdmsr(EFER) & 1 != 0
    }
}

pub unsafe fn call0(number: u64) -> u64 {
    let result: u64;
    asm!("syscall",
        inlateout("rax") number => result,
        in("rdi") number,
        lateout("rcx") _,
        lateout("r11") _,
        options(nostack));
    result
}

pub unsafe fn call2(number: u64, arg0: u64, arg1: u64) -> u64 {
    let result: u64;
    asm!("syscall",
        inlateout("rax") number => result,
        in("rdi") number,
        in("rsi") arg0,
        in("rdx") arg1,
        lateout("rcx") _,
        lateout("r11") _,
        options(nostack));
    result
}
