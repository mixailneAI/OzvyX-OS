use crate::ipc::{self, PAYLOAD};
use crate::proc::sched::MAX_TASKS;
use core::ptr::{addr_of, addr_of_mut};
use core::str;

const MAX_FDS: usize = 8;
pub const IO_MAX: u64 = 256;

#[derive(Clone, Copy)]
struct Handle {
    used: bool,
    write: bool,
    offset: usize,
    plen: usize,
    path: [u8; PAYLOAD],
}

const BLANK: Handle = Handle {
    used: false,
    write: false,
    offset: 0,
    plen: 0,
    path: [0; PAYLOAD],
};

static mut FDS: [[Handle; MAX_FDS]; MAX_TASKS] = [[BLANK; MAX_FDS]; MAX_TASKS];

pub fn clear(slot: usize) {
    if slot >= MAX_TASKS {
        return;
    }
    unsafe {
        let table = addr_of_mut!(FDS);
        let mut i = 0usize;
        while i < MAX_FDS {
            (*table)[slot][i] = BLANK;
            i += 1;
        }
    }
}

unsafe fn snapshot(slot: usize, idx: usize) -> Option<(Handle, [u8; PAYLOAD])> {
    let h = (*addr_of!(FDS))[slot][idx];
    if !h.used {
        return None;
    }
    let mut local = [0u8; PAYLOAD];
    let mut k = 0usize;
    while k < h.plen {
        local[k] = h.path[k];
        k += 1;
    }
    Some((h, local))
}

pub fn open(slot: usize, ptr: u64, len: u64, write: bool) -> Option<u64> {
    if slot >= MAX_TASKS || len == 0 || len > PAYLOAD as u64 {
        return None;
    }
    let buf = ipc::read_user(ptr, len)?;
    let text = str::from_utf8(&buf[..len as usize]).ok()?;
    let info = super::stat(text).ok()?;
    if info.kind == "dir" {
        return None;
    }
    unsafe {
        let table = addr_of_mut!(FDS);
        let mut i = 0usize;
        while i < MAX_FDS {
            if !(*table)[slot][i].used {
                let mut h = BLANK;
                h.used = true;
                h.write = write;
                h.plen = len as usize;
                let mut k = 0usize;
                while k < h.plen {
                    h.path[k] = buf[k];
                    k += 1;
                }
                (*table)[slot][i] = h;
                return Some(i as u64);
            }
            i += 1;
        }
    }
    None
}

pub fn read(slot: usize, fd: u64, ptr: u64, cap: u64) -> Option<u64> {
    if slot >= MAX_TASKS || fd >= MAX_FDS as u64 || cap == 0 || cap > IO_MAX {
        return None;
    }
    let idx = fd as usize;
    let (h, local) = unsafe { snapshot(slot, idx) }?;
    let path = str::from_utf8(&local[..h.plen]).ok()?;
    let data = super::read(path).ok()?;
    if h.offset >= data.len() {
        return Some(0);
    }
    let avail = data.len() - h.offset;
    let n = if (cap as usize) < avail { cap as usize } else { avail };
    if !ipc::write_user(ptr, &data[h.offset..h.offset + n]) {
        return None;
    }
    unsafe {
        (*addr_of_mut!(FDS))[slot][idx].offset = h.offset + n;
    }
    Some(n as u64)
}

pub fn write(slot: usize, fd: u64, ptr: u64, len: u64) -> Option<u64> {
    if slot >= MAX_TASKS || fd >= MAX_FDS as u64 || len == 0 || len > PAYLOAD as u64 {
        return None;
    }
    let idx = fd as usize;
    let (h, local) = unsafe { snapshot(slot, idx) }?;
    if !h.write {
        return None;
    }
    let path = str::from_utf8(&local[..h.plen]).ok()?;
    let bytes = ipc::read_user(ptr, len)?;
    let mut data = super::read(path).ok()?;
    let end = h.offset + len as usize;
    if h.offset > data.len() {
        return None;
    }
    if end > data.len() {
        data.resize(end, 0);
    }
    let mut k = 0usize;
    while k < len as usize {
        data[h.offset + k] = bytes[k];
        k += 1;
    }
    super::write(path, &data).ok()?;
    unsafe {
        (*addr_of_mut!(FDS))[slot][idx].offset = end;
    }
    Some(len)
}

pub fn close(slot: usize, fd: u64) -> bool {
    if slot >= MAX_TASKS || fd >= MAX_FDS as u64 {
        return false;
    }
    let idx = fd as usize;
    unsafe {
        let table = addr_of_mut!(FDS);
        if !(*table)[slot][idx].used {
            return false;
        }
        (*table)[slot][idx] = BLANK;
    }
    true
}

pub fn seek(slot: usize, fd: u64, offset: i64, whence: u64) -> Option<u64> {
    if slot >= MAX_TASKS || fd >= MAX_FDS as u64 || whence > 2 {
        return None;
    }
    let idx = fd as usize;
    let (h, local) = unsafe { snapshot(slot, idx) }?;
    let path = str::from_utf8(&local[..h.plen]).ok()?;
    let size = super::read(path).ok()?.len() as i64;
    let base = match whence {
        0 => 0i64,
        1 => h.offset as i64,
        _ => size,
    };
    let target = base.checked_add(offset)?;
    if target < 0 {
        return None;
    }
    unsafe {
        (*addr_of_mut!(FDS))[slot][idx].offset = target as usize;
    }
    Some(target as u64)
}

pub fn fstat(slot: usize, fd: u64, ptr: u64) -> bool {
    if slot >= MAX_TASKS || fd >= MAX_FDS as u64 {
        return false;
    }
    let idx = fd as usize;
    let (h, local) = match unsafe { snapshot(slot, idx) } {
        Some(v) => v,
        None => return false,
    };
    let path = match str::from_utf8(&local[..h.plen]) {
        Ok(t) => t,
        Err(_) => return false,
    };
    let size = match super::read(path) {
        Ok(bytes) => bytes.len() as u64,
        Err(_) => return false,
    };
    let mut buf = [0u8; 16];
    buf[..8].copy_from_slice(&size.to_le_bytes());
    buf[8..].copy_from_slice(&(h.offset as u64).to_le_bytes());
    ipc::write_user(ptr, &buf)
}
