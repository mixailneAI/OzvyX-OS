use super::{destroy_space, new_user_root};
use crate::arch::x86_64::syscall::USER_BASE;
use crate::kprintln;
use crate::mm::{paging, pmm};
use core::ptr;

pub const LOAD_LIMIT: u64 = USER_BASE + 0x10_0000;
pub const STACK_VA: u64 = USER_BASE + 0x10_0000;
pub const STACK_TOP: u64 = USER_BASE + 0x10_1000;
const MAX_SEGMENTS: usize = 16;

pub struct Image {
    pub root: u64,
    pub entry: u64,
    pub stack_top: u64,
    pub segments: usize,
}

fn rd16(b: &[u8], off: usize) -> Option<u16> {
    let s = b.get(off..off.checked_add(2)?)?;
    Some(u16::from_le_bytes([s[0], s[1]]))
}

fn rd32(b: &[u8], off: usize) -> Option<u32> {
    let s = b.get(off..off.checked_add(4)?)?;
    Some(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

fn rd64(b: &[u8], off: usize) -> Option<u64> {
    let s = b.get(off..off.checked_add(8)?)?;
    let mut buf = [0u8; 8];
    buf.copy_from_slice(s);
    Some(u64::from_le_bytes(buf))
}

unsafe fn map_segments(bytes: &[u8], root: u64, phoff: usize, phnum: usize) -> Option<usize> {
    let mut count = 0usize;
    let mut i = 0usize;
    while i < phnum {
        let base = phoff + i * 56;
        i += 1;
        if rd32(bytes, base)? != 1 {
            continue;
        }
        let offset = rd64(bytes, base + 8)?;
        let vaddr = rd64(bytes, base + 16)?;
        let filesz = rd64(bytes, base + 32)?;
        let memsz = rd64(bytes, base + 40)?;

        if filesz > memsz || memsz == 0 {
            return None;
        }
        if vaddr < USER_BASE {
            return None;
        }
        let end = vaddr.checked_add(memsz)?;
        if end > LOAD_LIMIT {
            return None;
        }
        let src_end = offset.checked_add(filesz)?;
        if src_end > bytes.len() as u64 {
            return None;
        }

        let mut page = vaddr & !0xFFF;
        while page < end {
            let frame = match paging::translate(root, page) {
                Some(existing) => existing,
                None => {
                    let fresh = pmm::alloc()?;
                    if !paging::map_4k(root, page, fresh, paging::WRITABLE | paging::USER) {
                        pmm::free(fresh);
                        return None;
                    }
                    fresh
                }
            };
            let file_end = vaddr + filesz;
            let from = if page > vaddr { page } else { vaddr };
            let to = if page + 4096 < file_end { page + 4096 } else { file_end };
            if to > from {
                let len = (to - from) as usize;
                let src = offset as usize + (from - vaddr) as usize;
                let dst = (from - page) as usize;
                ptr::copy_nonoverlapping(
                    bytes.as_ptr().add(src),
                    (frame as *mut u8).add(dst),
                    len,
                );
            }
            page += 4096;
        }
        count += 1;
    }
    Some(count)
}

pub fn describe(bytes: &[u8]) {
    kprintln!("elf: len {} phnum {}", bytes.len(), rd16(bytes, 56).unwrap_or(0));
    kprintln!("elf: entry {:#x}", rd64(bytes, 24).unwrap_or(0));
    let phoff = rd64(bytes, 32).unwrap_or(0) as usize;
    let phnum = rd16(bytes, 56).unwrap_or(0) as usize;
    let mut i = 0usize;
    while i < phnum && i < MAX_SEGMENTS {
        let base = phoff + i * 56;
        kprintln!(
            "elf: ph{} t{:#x} off{:#x} va{:#x} f{:#x} m{:#x}",
            i,
            rd32(bytes, base).unwrap_or(0),
            rd64(bytes, base + 8).unwrap_or(0),
            rd64(bytes, base + 16).unwrap_or(0),
            rd64(bytes, base + 32).unwrap_or(0),
            rd64(bytes, base + 40).unwrap_or(0)
        );
        i += 1;
    }
}

pub fn load(bytes: &[u8]) -> Option<Image> {
    if bytes.len() < 64 || bytes.get(0..4)? != b"\x7fELF" {
        return None;
    }
    if bytes[4] != 2 || bytes[5] != 1 {
        return None;
    }
    if rd16(bytes, 16)? != 2 || rd16(bytes, 18)? != 0x3E {
        return None;
    }
    let entry = rd64(bytes, 24)?;
    let phoff = rd64(bytes, 32)? as usize;
    let phentsize = rd16(bytes, 54)? as usize;
    let phnum = rd16(bytes, 56)? as usize;

    if phentsize != 56 || phnum == 0 || phnum > MAX_SEGMENTS {
        return None;
    }
    if phoff.checked_add(phnum.checked_mul(56)?)? > bytes.len() {
        return None;
    }
    if entry < USER_BASE || entry >= LOAD_LIMIT {
        return None;
    }

    unsafe {
        let root = new_user_root()?;
        let segments = match map_segments(bytes, root, phoff, phnum) {
            Some(value) if value > 0 => value,
            _ => {
                destroy_space(root);
                return None;
            }
        };
        let stack = match pmm::alloc() {
            Some(frame) => frame,
            None => {
                destroy_space(root);
                return None;
            }
        };
        if !paging::map_4k(root, STACK_VA, stack, paging::WRITABLE | paging::USER) {
            pmm::free(stack);
            destroy_space(root);
            return None;
        }
        if let Some(pa) = paging::translate_user(root, entry) {
            let b0 = *(pa as *const u8);
            let b1 = *((pa + 1) as *const u8);
            kprintln!("elf: code {:02x} {:02x}", b0, b1);
        }
        let entry_ok = paging::translate_user(root, entry).is_some();
        let stack_ok = paging::translate_user(root, STACK_TOP - 8).is_some();
        if !entry_ok || !stack_ok {
            kprintln!("elf: verify entry {} stack {}", entry_ok, stack_ok);
            destroy_space(root);
            return None;
        }
        Some(Image { root, entry, stack_top: STACK_TOP, segments })
    }
}
