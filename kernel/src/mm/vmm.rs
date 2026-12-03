use super::paging;
use super::pmm;

static mut ROOT: u64 = 0;

pub unsafe fn init() -> bool {
    match paging::build_identity_root() {
        Some(root) => {
            paging::activate(root);
            ROOT = root;
            true
        }
        None => false,
    }
}

pub fn root() -> u64 {
    unsafe { ROOT }
}

pub unsafe fn map(virt: u64, phys: u64, writable: bool) -> bool {
    let flags = if writable { paging::WRITABLE } else { 0 };
    paging::map_4k(ROOT, virt, phys, flags)
}

pub unsafe fn map_new(virt: u64, writable: bool) -> Option<u64> {
    let frame = pmm::alloc()?;
    if map(virt, frame, writable) {
        Some(frame)
    } else {
        pmm::free(frame);
        None
    }
}

pub unsafe fn unmap(virt: u64) -> bool {
    paging::unmap(ROOT, virt)
}

pub unsafe fn translate(virt: u64) -> Option<u64> {
    paging::translate(ROOT, virt)
}
