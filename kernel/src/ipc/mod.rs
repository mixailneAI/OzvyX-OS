use crate::arch::x86_64::interrupts;
use crate::kprintln;
use crate::mm::paging;
use crate::proc::sched::{self, MAX_TASKS};
use core::ptr::{addr_of, addr_of_mut};

pub const PAYLOAD: usize = 64;
const SLOTS: usize = 8;

#[derive(Clone, Copy)]
pub struct Msg {
    pub from: u32,
    pub len: u32,
    pub data: [u8; PAYLOAD],
}

#[derive(Clone, Copy)]
struct Port {
    open: bool,
    head: usize,
    tail: usize,
    ring: [Msg; SLOTS],
}

const EMPTY: Msg = Msg { from: 0, len: 0, data: [0; PAYLOAD] };
const CLOSED: Port = Port { open: false, head: 0, tail: 0, ring: [EMPTY; SLOTS] };

static mut PORTS: [Port; MAX_TASKS] = [CLOSED; MAX_TASKS];

pub fn open(slot: usize) -> bool {
    if slot >= MAX_TASKS {
        return false;
    }
    let flags = unsafe { interrupts::save_disable() };
    unsafe {
        let ports = addr_of_mut!(PORTS);
        (*ports)[slot].open = true;
        (*ports)[slot].head = 0;
        (*ports)[slot].tail = 0;
        interrupts::restore(flags);
    }
    true
}

pub fn is_open(slot: usize) -> bool {
    if slot >= MAX_TASKS {
        return false;
    }
    unsafe { (*addr_of!(PORTS))[slot].open }
}

pub fn pending(slot: usize) -> usize {
    if slot >= MAX_TASKS {
        return 0;
    }
    unsafe {
        let p = &(*addr_of!(PORTS))[slot];
        (p.head + SLOTS - p.tail) % SLOTS
    }
}

pub fn deliver(from: u32, to: usize, bytes: &[u8]) -> bool {
    if to >= MAX_TASKS || bytes.is_empty() || bytes.len() > PAYLOAD {
        return false;
    }
    let flags = unsafe { interrupts::save_disable() };
    let ok = unsafe {
        let ports = addr_of_mut!(PORTS);
        let port = &mut (*ports)[to];
        let next = (port.head + 1) % SLOTS;
        if !port.open || next == port.tail {
            false
        } else {
            let slot = port.head;
            port.ring[slot].from = from;
            port.ring[slot].len = bytes.len() as u32;
            let mut i = 0;
            while i < bytes.len() {
                port.ring[slot].data[i] = bytes[i];
                i += 1;
            }
            port.head = next;
            sched::wake_port(to);
            true
        }
    };
    unsafe { interrupts::restore(flags) };
    ok
}

pub fn take(slot: usize) -> Option<(u32, Msg)> {
    if slot >= MAX_TASKS {
        return None;
    }
    let flags = unsafe { interrupts::save_disable() };
    let out = unsafe {
        let ports = addr_of_mut!(PORTS);
        let port = &mut (*ports)[slot];
        if !port.open || port.head == port.tail {
            None
        } else {
            let idx = port.tail;
            let msg = port.ring[idx];
            port.tail = (idx + 1) % SLOTS;
            Some((msg.from, msg))
        }
    };
    unsafe { interrupts::restore(flags) };
    out
}

pub fn read_user(ptr: u64, len: u64) -> Option<[u8; PAYLOAD]> {
    if len == 0 || len > PAYLOAD as u64 {
        return None;
    }
    let end = ptr.checked_add(len)?;
    let root = unsafe { paging::current_root() };
    let mut buf = [0u8; PAYLOAD];
    let mut va = ptr;
    let mut i = 0usize;
    while va < end {
        let pa = unsafe { paging::translate_user(root, va) }?;
        buf[i] = unsafe { *(pa as *const u8) };
        va += 1;
        i += 1;
    }
    Some(buf)
}

pub fn write_user(ptr: u64, bytes: &[u8]) -> bool {
    let len = bytes.len() as u64;
    let end = match ptr.checked_add(len) {
        Some(v) => v,
        None => return false,
    };
    let root = unsafe { paging::current_root() };
    let mut va = ptr;
    let mut i = 0usize;
    while va < end {
        let flags = match unsafe { paging::leaf_flags(root, va) } {
            Some(f) => f,
            None => return false,
        };
        if flags & paging::USER == 0 || flags & paging::WRITABLE == 0 {
            return false;
        }
        let pa = match unsafe { paging::translate_user(root, va) } {
            Some(p) => p,
            None => return false,
        };
        unsafe { *(pa as *mut u8) = bytes[i] };
        va += 1;
        i += 1;
    }
    true
}

pub fn sys_send(from: u32, to: u32, ptr: u64, len: u64) -> bool {
    let buf = match read_user(ptr, len) {
        Some(b) => b,
        None => return false,
    };
    deliver(from, to as usize, &buf[..len as usize])
}

pub fn sys_recv(slot: usize, ptr: u64, cap: u64) -> Option<(u32, u64)> {
    loop {
        if let Some((from, msg)) = take(slot) {
            let len = msg.len as u64;
            if cap < len || !write_user(ptr, &msg.data[..len as usize]) {
                deliver(from, slot, &msg.data[..len as usize]);
                return None;
            }
            return Some((from, len));
        }
        if !sched::block_on_port() {
            return None;
        }
    }
}

pub fn recv_blocking(slot: usize) -> Option<(u32, Msg)> {
    loop {
        if let Some(value) = take(slot) {
            return Some(value);
        }
        if !sched::block_on_port() {
            return None;
        }
    }
}

pub fn drain(slot: usize) -> usize {
    let mut n = 0usize;
    while let Some((from, msg)) = take(slot) {
        let len = msg.len as usize;
        match core::str::from_utf8(&msg.data[..len]) {
            Ok(text) => kprintln!("ipc: from {} len {} [{}]", from, len, text),
            Err(_) => kprintln!("ipc: from {} len {} binary", from, len),
        }
        n += 1;
    }
    n
}
