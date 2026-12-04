use super::Node;
use crate::drivers::pit;
use crate::mm::{heap, pmm};
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

pub fn populate(root: &mut Node) {
    let mut proc = Node::dir("proc");
    proc.add(Node::dynamic("meminfo", "meminfo"));
    proc.add(Node::dynamic("uptime", "uptime"));
    proc.add(Node::dynamic("version", "version"));
    proc.add(Node::dynamic("irq", "irq"));
    root.add(proc.system(false));
}

pub fn generate(tag: &str) -> Vec<u8> {
    let text = match tag {
        "meminfo" => format!(
            "frames_total: {}\nframes_free: {}\npage_size: 4096\nheap_base: {:#x}\n",
            pmm::total_frames(),
            pmm::free_frames(),
            heap::HEAP_BASE
        ),
        "uptime" => format!("ticks: {}\nseconds: {}\nhz: {}\n", pit::ticks(), pit::seconds(), pit::HZ),
        "version" => String::from("OzvyX OS 0.0.6 x86_64 rust no_std\n"),
        "irq" => String::from("0 timer\n1 ps2\n4 serial\n"),
        _ => String::new(),
    };
    text.into_bytes()
}
