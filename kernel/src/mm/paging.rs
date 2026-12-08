use super::pmm;
use core::arch::asm;
use core::ptr;

pub const PRESENT: u64 = 1;
pub const WRITABLE: u64 = 2;
pub const USER: u64 = 1 << 2;
pub const HUGE: u64 = 1 << 7;
pub const NOEXEC: u64 = 1 << 63;
pub const ADDR_MASK: u64 = 0x000F_FFFF_FFFF_F000;
const HUGE_MASK: u64 = 0x000F_FFFF_FFE0_0000;
const IDENTITY_GIB: u64 = 4;

fn index(virt: u64, level: usize) -> usize {
    ((virt >> (12 + 9 * level)) & 0x1FF) as usize
}

pub unsafe fn current_root() -> u64 {
    let value: u64;
    asm!("mov {}, cr3", out(reg) value, options(nostack, preserves_flags));
    value & ADDR_MASK
}

pub unsafe fn build_identity_root() -> Option<u64> {
    let root = pmm::alloc()?;
    let pdpt = pmm::alloc()?;
    ptr::write_volatile(root as *mut u64, pdpt | PRESENT | WRITABLE);
    let mut g = 0u64;
    while g < IDENTITY_GIB {
        let pd = pmm::alloc()?;
        ptr::write_volatile((pdpt as *mut u64).add(g as usize), pd | PRESENT | WRITABLE);
        let mut slot = 0u64;
        while slot < 512 {
            let phys = g * 0x4000_0000 + slot * 0x20_0000;
            ptr::write_volatile((pd as *mut u64).add(slot as usize), phys | PRESENT | WRITABLE | HUGE);
            slot += 1;
        }
        g += 1;
    }
    Some(root)
}

pub unsafe fn activate(root: u64) {
    asm!("mov cr3, {}", in(reg) root, options(nostack, preserves_flags));
}

pub unsafe fn flush(virt: u64) {
    asm!("invlpg [{}]", in(reg) virt, options(nostack, preserves_flags));
}

pub unsafe fn map_4k(root: u64, virt: u64, phys: u64, flags: u64) -> bool {
    let user_bit = flags & USER;
    let mut current = root;
    let mut level = 3;
    while level > 0 {
        let slot = (current as *mut u64).add(index(virt, level));
        let value = ptr::read_volatile(slot);
        if value & PRESENT == 0 {
            let frame = match pmm::alloc() {
                Some(frame) => frame,
                None => return false,
            };
            ptr::write_volatile(slot, frame | PRESENT | WRITABLE | user_bit);
            current = frame;
        } else if value & HUGE != 0 {
            if level != 1 {
                return false;
            }
            let table = match pmm::alloc() {
                Some(frame) => frame,
                None => return false,
            };
            let base = value & HUGE_MASK;
            let inherit = (value & 0xFFF) & !HUGE;
            let mut i = 0u64;
            while i < 512 {
                ptr::write_volatile((table as *mut u64).add(i as usize), (base + i * 4096) | inherit);
                i += 1;
            }
            ptr::write_volatile(slot, table | PRESENT | WRITABLE | user_bit);
            current = table;
        } else {
            if user_bit != 0 && value & USER == 0 {
                ptr::write_volatile(slot, value | USER);
            }
            current = value & ADDR_MASK;
        }
        level -= 1;
    }
    let slot = (current as *mut u64).add(index(virt, 0));
    ptr::write_volatile(slot, (phys & ADDR_MASK) | flags | PRESENT);
    flush(virt);
    true
}

pub unsafe fn translate(root: u64, virt: u64) -> Option<u64> {
    let mut current = root;
    let mut level = 3;
    while level > 0 {
        let slot = (current as *mut u64).add(index(virt, level));
        let value = ptr::read_volatile(slot);
        if value & PRESENT == 0 {
            return None;
        }
        if value & HUGE != 0 {
            if level == 1 {
                return Some((value & HUGE_MASK) + (virt & 0x1F_FFFF));
            }
            return None;
        }
        current = value & ADDR_MASK;
        level -= 1;
    }
    let slot = (current as *mut u64).add(index(virt, 0));
    let value = ptr::read_volatile(slot);
    if value & PRESENT == 0 {
        return None;
    }
    Some((value & ADDR_MASK) + (virt & 0xFFF))
}

pub unsafe fn translate_user(root: u64, virt: u64) -> Option<u64> {
    let mut current = root;
    let mut level = 3;
    while level > 0 {
        let slot = (current as *mut u64).add(index(virt, level));
        let value = ptr::read_volatile(slot);
        if value & PRESENT == 0 || value & USER == 0 || value & HUGE != 0 {
            return None;
        }
        current = value & ADDR_MASK;
        level -= 1;
    }
    let slot = (current as *mut u64).add(index(virt, 0));
    let value = ptr::read_volatile(slot);
    if value & PRESENT == 0 || value & USER == 0 {
        return None;
    }
    Some((value & ADDR_MASK) + (virt & 0xFFF))
}

pub unsafe fn leaf_flags(root: u64, virt: u64) -> Option<u64> {
    let mut current = root;
    let mut level = 3;
    while level > 0 {
        let slot = (current as *mut u64).add(index(virt, level));
        let value = ptr::read_volatile(slot);
        if value & PRESENT == 0 || value & HUGE != 0 {
            return None;
        }
        current = value & ADDR_MASK;
        level -= 1;
    }
    let slot = (current as *mut u64).add(index(virt, 0));
    let value = ptr::read_volatile(slot);
    if value & PRESENT == 0 {
        None
    } else {
        Some(value)
    }
}

pub unsafe fn unmap(root: u64, virt: u64) -> bool {
    let mut current = root;
    let mut level = 3;
    while level > 0 {
        let slot = (current as *mut u64).add(index(virt, level));
        let value = ptr::read_volatile(slot);
        if value & PRESENT == 0 || value & HUGE != 0 {
            return false;
        }
        current = value & ADDR_MASK;
        level -= 1;
    }
    let slot = (current as *mut u64).add(index(virt, 0));
    ptr::write_volatile(slot, 0);
    flush(virt);
    true
}
