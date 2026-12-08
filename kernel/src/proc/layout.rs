use crate::arch::x86_64::syscall::USER_BASE;
use crate::sec::rand;

pub const CODE_REGION: u64 = USER_BASE;
pub const CODE_SPAN: u64 = 0x100_0000;
const CODE_SLIDE: u64 = 3072;

pub const STACK_REGION: u64 = USER_BASE + 0x1000_0000;
const STACK_SLIDE: u64 = 3072;
pub const STACK_PAGES: u64 = 4;

pub const MMAP_REGION: u64 = USER_BASE + 0x2000_0000;
pub const MMAP_SPAN: u64 = 0x40_0000;
const MMAP_SLIDE: u64 = 256;

pub struct Layout {
    pub code: u64,
    pub guard: u64,
    pub stack_top: u64,
    pub mmap: u64,
}

pub fn generate() -> Layout {
    let code = CODE_REGION + rand::pages(CODE_SLIDE) * 4096;
    let guard = STACK_REGION + rand::pages(STACK_SLIDE) * 4096;
    let stack_top = guard + 4096 + STACK_PAGES * 4096;
    let mmap = MMAP_REGION + rand::pages(MMAP_SLIDE) * 4096;
    Layout { code, guard, stack_top, mmap }
}
