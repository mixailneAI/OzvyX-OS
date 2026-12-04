use super::Node;
use crate::kprintln;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::ptr::addr_of_mut;
use core::sync::atomic::{AtomicU32, Ordering};

pub const PREFIX: &str = "/ozvyx/vault";

static VIOLATIONS: AtomicU32 = AtomicU32::new(0);
static mut LOG: Vec<String> = Vec::new();

pub fn populate(root: &mut Node) {
    if let Some(oz) = root.children.iter_mut().find(|c| c.name == "ozvyx") {
        oz.add(Node::vault("vault"));
    }
}

pub fn blocked(path: &str) -> bool {
    path == PREFIX || path.starts_with("/ozvyx/vault/")
}

pub fn audit(path: &str, op: &str) {
    VIOLATIONS.fetch_add(1, Ordering::Relaxed);
    let line = format!("deny {} {}", op, path);
    unsafe {
        let log = &mut *addr_of_mut!(LOG);
        log.push(line.clone());
        if log.len() > 64 {
            log.remove(0);
        }
    }
    kprintln!("vault: {}", line);
}

pub fn violations() -> u32 {
    VIOLATIONS.load(Ordering::Relaxed)
}

pub fn entries() -> Vec<String> {
    unsafe { (*addr_of_mut!(LOG)).clone() }
}
