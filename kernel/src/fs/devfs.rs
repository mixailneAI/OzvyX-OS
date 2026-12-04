use super::Node;
use crate::arch::x86_64::serial;
use crate::graphics::splash;
use alloc::format;
use alloc::vec::Vec;

pub fn populate(root: &mut Node) {
    let mut dev = Node::dir("dev");
    dev.add(Node::device("serial", "serial"));
    dev.add(Node::device("null", "null"));
    dev.add(Node::device("fb", "fb"));
    dev.add(Node::device("kbd", "kbd"));
    root.add(dev.system(false));
}

pub fn read(tag: &str) -> Vec<u8> {
    match tag {
        "serial" => b"COM1 115200 8N1\n".to_vec(),
        "fb" => {
            let (base, pitch) = splash::info();
            format!("lfb {:#x} pitch {}\n", base, pitch).into_bytes()
        }
        _ => Vec::new(),
    }
}

pub fn write(tag: &str, data: &[u8]) -> usize {
    match tag {
        "serial" => {
            if let Ok(text) = core::str::from_utf8(data) {
                serial::write_str(text);
            }
            data.len()
        }
        "null" => data.len(),
        _ => 0,
    }
}
