use super::layout::{self, Layout, CODE_REGION, CODE_SPAN, STACK_PAGES};
use super::{destroy_space, new_user_root};
use crate::kprintln;
use crate::mm::{paging, pmm};
use core::ptr;

const MAX_SEGMENTS: usize = 16;

pub struct Image {
    pub root: u64,
    pub entry: u64,
    pub stack_top: u64,
    pub guard: u64,
    pub mmap: u64,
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

unsafe fn map_segments(
    bytes: &[u8],
    root: u64,
    phoff: usize,
    phnum: usize,
    base: u64,
) -> Option<usize> {
    let mut count = 0usize;
    let mut i = 0usize;
    while i < phnum {
        let hdr = phoff + i * 56;
        i += 1;
        if rd32(bytes, hdr)? != 1 {
            continue;
        }
        let pflags = rd32(bytes, hdr + 4)?;
        let offset = rd64(bytes, hdr + 8)?;
        let raw_va = rd64(bytes, hdr + 16)?;
        let filesz = rd64(bytes, hdr + 32)?;
        let memsz = rd64(bytes, hdr + 40)?;

        if filesz > memsz || memsz == 0 {
            return None;
        }
        let vaddr = base.checked_add(raw_va)?;
        if vaddr < CODE_REGION {
            return None;
        }
        let end = vaddr.checked_add(memsz)?;
        if end > CODE_REGION + CODE_SPAN {
            return None;
        }
        if offset.checked_add(filesz)? > bytes.len() as u64 {
            return None;
        }

        let mut prot = paging::USER;
        if pflags & 2 != 0 {
            prot |= paging::WRITABLE;
        }
        if pflags & 1 == 0 {
            prot |= paging::NOEXEC;
        }

        let mut page = vaddr & !0xFFF;
        while page < end {
            let frame = match paging::translate(root, page) {
                Some(existing) => {
                    let old = paging::leaf_flags(root, page).unwrap_or(0);
                    let merged = (old & (paging::WRITABLE | paging::NOEXEC)) & prot;
                    paging::map_4k(root, page, existing, paging::USER | merged);
                    existing
                }
                None => {
                    let fresh = pmm::alloc()?;
                    if !paging::map_4k(root, page, fresh, prot) {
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
                ptr::copy_nonoverlapping(bytes.as_ptr().add(src), (frame as *mut u8).add(dst), len);
            }
            let bss_from = if page > file_end { page } else { file_end };
            let bss_to = if page + 4096 < end { page + 4096 } else { end };
            if bss_to > bss_from {
                let len = (bss_to - bss_from) as usize;
                let dst = (bss_from - page) as usize;
                ptr::write_bytes((frame as *mut u8).add(dst), 0, len);
            }
            page += 4096;
        }
        count += 1;
    }
    Some(count)
}

pub fn describe(bytes: &[u8]) {
    kprintln!(
        "elf: len {} type {} phnum {}",
        bytes.len(),
        rd16(bytes, 16).unwrap_or(0),
        rd16(bytes, 56).unwrap_or(0)
    );
}

pub fn load(bytes: &[u8]) -> Option<Image> {
    if bytes.len() < 64 || bytes.get(0..4)? != b"\x7fELF" {
        return None;
    }
    if bytes[4] != 2 || bytes[5] != 1 {
        return None;
    }
    let etype = rd16(bytes, 16)?;
    if (etype != 2 && etype != 3) || rd16(bytes, 18)? != 0x3E {
        return None;
    }
    let raw_entry = rd64(bytes, 24)?;
    let phoff = rd64(bytes, 32)? as usize;
    let phentsize = rd16(bytes, 54)? as usize;
    let phnum = rd16(bytes, 56)? as usize;
    if phentsize != 56 || phnum == 0 || phnum > MAX_SEGMENTS {
        return None;
    }
    if phoff.checked_add(phnum.checked_mul(56)?)? > bytes.len() {
        return None;
    }

    let plan: Layout = layout::generate();
    let base = if etype == 3 { plan.code } else { 0 };
    let entry = base.checked_add(raw_entry)?;
    if entry < CODE_REGION || entry >= CODE_REGION + CODE_SPAN {
        return None;
    }

    unsafe {
        let root = new_user_root()?;
        let segments = match map_segments(bytes, root, phoff, phnum, base) {
            Some(value) if value > 0 => value,
            _ => {
                destroy_space(root);
                return None;
            }
        };
        let mut page = plan.guard + 4096;
        let stop = page + STACK_PAGES * 4096;
        while page < stop {
            let frame = match pmm::alloc() {
                Some(f) => f,
                None => {
                    destroy_space(root);
                    return None;
                }
            };
            if !paging::map_4k(root, page, frame, paging::WRITABLE | paging::USER | paging::NOEXEC) {
                pmm::free(frame);
                destroy_space(root);
                return None;
            }
            page += 4096;
        }
        if paging::translate(root, plan.guard).is_some() {
            destroy_space(root);
            return None;
        }
        if let Some(pa) = paging::translate_user(root, entry) {
            kprintln!("elf: code {:02x} {:02x}", *(pa as *const u8), *((pa + 1) as *const u8));
        }
        if paging::translate_user(root, entry).is_none()
            || paging::translate_user(root, plan.stack_top - 8).is_none()
        {
            destroy_space(root);
            return None;
        }
        kprintln!("elf: base {:#x} stack {:#x} guard {:#x}", plan.code, plan.stack_top, plan.guard);
        Some(Image {
            root,
            entry,
            stack_top: plan.stack_top,
            guard: plan.guard,
            mmap: plan.mmap,
            segments,
        })
    }
}
