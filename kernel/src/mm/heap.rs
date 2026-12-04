use super::vmm;
use core::alloc::{GlobalAlloc, Layout};
use core::mem::size_of;
use core::ptr;

pub const HEAP_BASE: u64 = 0x0000_0001_0000_0000;
const HEAP_PAGES: u64 = 1024;
const HEAP_SIZE: usize = (HEAP_PAGES * 4096) as usize;
const ALIGN: usize = 16;
const HEADER: usize = size_of::<Block>();

#[repr(C)]
struct Block {
    size: usize,
    next: *mut Block,
}

static mut HEAD: *mut Block = ptr::null_mut();

fn align_up(value: usize, align: usize) -> usize {
    (value + align - 1) & !(align - 1)
}

pub fn init() -> bool {
    unsafe {
        let mut page = 0;
        while page < HEAP_PAGES {
            if vmm::map_new(HEAP_BASE + page * 4096, true).is_none() {
                return false;
            }
            page += 1;
        }
        let head = HEAP_BASE as *mut Block;
        (*head).size = HEAP_SIZE - HEADER;
        (*head).next = ptr::null_mut();
        HEAD = head;
    }
    true
}

unsafe fn allocate(layout: Layout) -> *mut u8 {
    if HEAD.is_null() || layout.align() > ALIGN {
        return ptr::null_mut();
    }
    let size = align_up(layout.size().max(1), ALIGN);
    let mut prev: *mut Block = ptr::null_mut();
    let mut cur = HEAD;
    while !cur.is_null() {
        if (*cur).size >= size {
            let needed = size + HEADER;
            if (*cur).size >= needed + ALIGN {
                let split = (cur as *mut u8).add(needed) as *mut Block;
                (*split).size = (*cur).size - needed;
                (*split).next = (*cur).next;
                (*cur).size = size;
                if prev.is_null() {
                    HEAD = split;
                } else {
                    (*prev).next = split;
                }
            } else if prev.is_null() {
                HEAD = (*cur).next;
            } else {
                (*prev).next = (*cur).next;
            }
            return (cur as *mut u8).add(HEADER);
        }
        prev = cur;
        cur = (*cur).next;
    }
    ptr::null_mut()
}

unsafe fn deallocate(raw: *mut u8) {
    if raw.is_null() {
        return;
    }
    let block = raw.sub(HEADER) as *mut Block;
    (*block).size = align_up((*block).size.max(1), ALIGN);
    let mut prev: *mut Block = ptr::null_mut();
    let mut cur = HEAD;
    while !cur.is_null() && (cur as usize) < (block as usize) {
        prev = cur;
        cur = (*cur).next;
    }
    (*block).next = cur;
    if prev.is_null() {
        HEAD = block;
    } else {
        (*prev).next = block;
    }
    if !cur.is_null() && (block as *mut u8).add(HEADER + (*block).size) == cur as *mut u8 {
        (*block).size += HEADER + (*cur).size;
        (*block).next = (*cur).next;
    }
    if !prev.is_null() && (prev as *mut u8).add(HEADER + (*prev).size) == block as *mut u8 {
        (*prev).size += HEADER + (*block).size;
        (*prev).next = (*block).next;
    }
}

pub struct KernelHeap;

unsafe impl GlobalAlloc for KernelHeap {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        allocate(layout)
    }

    unsafe fn dealloc(&self, raw: *mut u8, _layout: Layout) {
        deallocate(raw);
    }
}

#[global_allocator]
static ALLOCATOR: KernelHeap = KernelHeap;
