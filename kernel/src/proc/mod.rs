pub mod elf;
pub mod layout;
pub mod sched;

use crate::arch::x86_64::syscall::{self, USER_BASE};
use crate::kprintln;
use crate::mm::{paging, pmm, vmm};
use core::ptr;

const CODE_VA: u64 = USER_BASE;
const DATA_VA: u64 = USER_BASE + 0x1000;
const STACK_VA: u64 = USER_BASE + 0x2000;
const STACK_TOP: u64 = USER_BASE + 0x3000;
const USER_PML4_SLOT: usize = 32;

const PROGRAM: [u8; 33] = [
    0xBF, 0x01, 0x00, 0x00, 0x00,
    0x48, 0x8D, 0x35, 0xF4, 0x0F, 0x00, 0x00,
    0xBA, 0x11, 0x00, 0x00, 0x00,
    0x0F, 0x05,
    0xBF, 0x04, 0x00, 0x00, 0x00,
    0xBE, 0x2A, 0x00, 0x00, 0x00,
    0x0F, 0x05,
    0xEB, 0xFE,
];

const MESSAGE: &[u8] = b"hello from ring3\n";

unsafe fn build_space() -> Option<u64> {
    let root = pmm::alloc()?;
    let shared = ptr::read_volatile(vmm::root() as *const u64);
    ptr::write_volatile(root as *mut u64, shared);

    let flags = paging::WRITABLE | paging::USER;
    let code = pmm::alloc()?;
    let data = pmm::alloc()?;
    let stack = pmm::alloc()?;

    if !paging::map_4k(root, CODE_VA, code, flags) {
        return None;
    }
    if !paging::map_4k(root, DATA_VA, data, flags) {
        return None;
    }
    if !paging::map_4k(root, STACK_VA, stack, flags) {
        return None;
    }

    ptr::copy_nonoverlapping(PROGRAM.as_ptr(), code as *mut u8, PROGRAM.len());
    ptr::copy_nonoverlapping(MESSAGE.as_ptr(), data as *mut u8, MESSAGE.len());
    Some(root)
}

unsafe fn free_tree(frame: u64, depth: usize) {
    let mut i = 0usize;
    while i < 512 {
        let value = ptr::read_volatile((frame as *const u64).add(i));
        if value & paging::PRESENT != 0 {
            let child = value & paging::ADDR_MASK;
            if depth == 0 {
                pmm::free(child);
            } else {
                free_tree(child, depth - 1);
            }
        }
        i += 1;
    }
    pmm::free(frame);
}

pub unsafe fn destroy_space(root: u64) {
    let entry = ptr::read_volatile((root as *const u64).add(USER_PML4_SLOT));
    if entry & paging::PRESENT != 0 {
        free_tree(entry & paging::ADDR_MASK, 2);
    }
    pmm::free(root);
}

const PROGRAM_SPIN: [u8; 21] = [
    0xBF, 0x01, 0x00, 0x00, 0x00,
    0x48, 0x8D, 0x35, 0xF4, 0x0F, 0x00, 0x00,
    0xBA, 0x11, 0x00, 0x00, 0x00,
    0x0F, 0x05,
    0xEB, 0xFE,
];

pub fn spawn_user(name: &'static str, message: &[u8], spin: bool) -> Option<u32> {
    if message.is_empty() || message.len() > 200 {
        return None;
    }
    unsafe {
        let root = pmm::alloc()?;
        let shared = ptr::read_volatile(vmm::root() as *const u64);
        ptr::write_volatile(root as *mut u64, shared);

        let plan = layout::generate();
        let code_va = plan.code;
        let data_va = plan.code + 0x1000;
        let flags = paging::WRITABLE | paging::USER | paging::NOEXEC;
        let code = pmm::alloc()?;
        let data = pmm::alloc()?;
        let stack = pmm::alloc()?;
        let ok_code = paging::map_4k(root, code_va, code, paging::USER);
        let ok_data = ok_code && paging::map_4k(root, data_va, data, flags);
        let ok_stack = ok_data && paging::map_4k(root, plan.guard + 4096, stack, flags);
        if !ok_stack {
            if !ok_code {
                pmm::free(code);
            }
            if !ok_data {
                pmm::free(data);
            }
            pmm::free(stack);
            destroy_space(root);
            return None;
        }

        let template: &[u8] = if spin { &PROGRAM_SPIN } else { &PROGRAM };
        ptr::copy_nonoverlapping(template.as_ptr(), code as *mut u8, template.len());
        *((code + 13) as *mut u8) = message.len() as u8;
        ptr::copy_nonoverlapping(message.as_ptr(), data as *mut u8, message.len());

        sched::attach(name, root, code_va, plan.guard + 4096 + 4096, plan.guard, plan.mmap)
    }
}

pub fn spawn_demo() -> u64 {
    unsafe {
        let kernel_root = vmm::root();
        let before = pmm::free_frames();
        let f0 = pmm::free_frames();
        let root = match build_space() {
            Some(value) => value,
            None => {
                kprintln!("proc: address space failed");
                return u64::MAX;
            }
        };
        kprintln!("proc: build cost {} frames", f0 - pmm::free_frames());
        kprintln!("proc: cr3 {:#x} entry {:#x}", root, CODE_VA);
        syscall::reset_exit();
        paging::activate(root);
        syscall::ozvyx_run_user(CODE_VA, STACK_TOP);
        paging::activate(kernel_root);
        let code = syscall::exit_code();
        let f1 = pmm::free_frames();
        destroy_space(root);
        kprintln!("proc: frames before {} after {}", before, pmm::free_frames());
        kprintln!("proc: destroy returned {} frames", pmm::free_frames() - f1);
        code
    }
}

pub const DEMO: &[u8] = include_bytes!("../../../build/demo.elf");

pub unsafe fn new_user_root() -> Option<u64> {
    let root = pmm::alloc()?;
    let shared = ptr::read_volatile(vmm::root() as *const u64);
    ptr::write_volatile(root as *mut u64, shared);
    Some(root)
}

pub fn spawn_elf(name: &'static str, bytes: &[u8]) -> Option<u32> {
    let image = elf::load(bytes)?;
    match sched::attach(name, image.root, image.entry, image.stack_top, image.guard, image.mmap) {
        Some(pid) => Some(pid),
        None => {
            unsafe { destroy_space(image.root) };
            None
        }
    }
}

pub const CRASH: &[u8] = include_bytes!("../../../build/crash.elf");
