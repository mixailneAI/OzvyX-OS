use super::{Kind, Node};
use crate::kprintln;
use core::ptr::addr_of_mut;
use core::sync::atomic::{AtomicU32, Ordering};

static REPAIRS: AtomicU32 = AtomicU32::new(0);
static FAILURES: AtomicU32 = AtomicU32::new(0);

pub struct Record {
    pub path: &'static str,
    pub dir: bool,
    pub body: &'static [u8],
}

pub struct Report {
    pub total: usize,
    pub missing: usize,
    pub altered: usize,
}

const MANIFEST: &[Record] = &[
    Record { path: "/etc", dir: true, body: b"" },
    Record { path: "/etc/hostname", dir: false, body: b"ozvyx\n" },
    Record { path: "/etc/motd", dir: false, body: b"OzvyX OS - zero trust mobile system\n" },
    Record { path: "/bin", dir: true, body: b"" },
    Record { path: "/ozvyx", dir: true, body: b"" },
    Record { path: "/home", dir: true, body: b"" },
    Record { path: "/tmp", dir: true, body: b"" },
];

fn hash(data: &[u8]) -> u64 {
    let mut state: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in data {
        state ^= *byte as u64;
        state = state.wrapping_mul(0x0000_0100_0000_01b3);
    }
    state
}

fn intact(node: &Node, rec: &Record) -> bool {
    if rec.dir {
        node.kind == Kind::Dir
    } else if node.kind != Kind::File {
        false
    } else {
        hash(&node.data) == hash(rec.body)
    }
}

pub fn scan() -> Report {
    let mut report = Report { total: 0, missing: 0, altered: 0 };
    for rec in MANIFEST {
        report.total += 1;
        let names = super::parts(rec.path);
        unsafe {
            match super::walk(&names) {
                None => report.missing += 1,
                Some(node) => {
                    if !intact(node, rec) {
                        report.altered += 1;
                    }
                }
            }
        }
    }
    report
}

unsafe fn restore(rec: &Record) -> bool {
    let names = super::parts(rec.path);
    if names.is_empty() {
        return false;
    }
    let mut cur = match (*addr_of_mut!(super::ROOT)).as_mut() {
        Some(node) => node,
        None => return false,
    };
    for (i, name) in names.iter().enumerate() {
        let last = i + 1 == names.len();
        match cur.children.iter().position(|c| c.name == *name) {
            Some(idx) => {
                if last {
                    let node = &mut cur.children[idx];
                    if rec.dir {
                        if node.kind != Kind::Dir {
                            return false;
                        }
                        node.pinned = true;
                        node.readonly = true;
                    } else {
                        node.kind = Kind::File;
                        node.tag = "";
                        node.data = rec.body.to_vec();
                    }
                    return true;
                }
                if cur.children[idx].kind != Kind::Dir {
                    return false;
                }
                cur = &mut cur.children[idx];
            }
            None => {
                let mut node = if last && !rec.dir {
                    Node::file(*name, rec.body)
                } else {
                    Node::dir(*name)
                };
                if rec.dir || !last {
                    node.pinned = true;
                    node.readonly = true;
                }
                cur.children.push(node);
                if last {
                    return true;
                }
                let idx = cur.children.len() - 1;
                cur = &mut cur.children[idx];
            }
        }
    }
    false
}

pub fn repair() -> usize {
    let mut fixed = 0usize;
    for rec in MANIFEST {
        let names = super::parts(rec.path);
        unsafe {
            let ok = match super::walk(&names) {
                None => false,
                Some(node) => intact(node, rec),
            };
            if ok {
                continue;
            }
            if restore(rec) {
                fixed += 1;
                REPAIRS.fetch_add(1, Ordering::Relaxed);
                kprintln!("repair: restored {}", rec.path);
            } else {
                FAILURES.fetch_add(1, Ordering::Relaxed);
                kprintln!("repair: FAILED {}", rec.path);
            }
        }
    }
    fixed
}

pub fn selftest() {
    unsafe {
        let names = super::parts("/etc/hostname");
        if let Some(node) = super::walk(&names) {
            node.data = b"corrupted\n".to_vec();
        }
    }
    let damaged = scan();
    kprintln!("selftest: altered {}", damaged.altered);
    let fixed = repair();
    let after = scan();
    kprintln!("selftest: fixed {} altered {}", fixed, after.altered);
    kprintln!("selftest: {}", if after.altered == 0 && after.missing == 0 { "PASS" } else { "FAIL" });
}

pub fn repairs() -> u32 {
    REPAIRS.load(Ordering::Relaxed)
}

pub fn failures() -> u32 {
    FAILURES.load(Ordering::Relaxed)
}
