use crate::arch::x86_64::vga;
use crate::drivers::pit;
use crate::kprintln;
use crate::mm::pmm;

pub fn execute(line: &str) {
    let mut parts = line.splitn(2, ' ');
    let cmd = parts.next().unwrap_or("");
    let arg = parts.next().unwrap_or("");
    match cmd {
        "" => {}
        "help" => {
            kprintln!("help   - command list");
            kprintln!("echo   - print text");
            kprintln!("clear  - clear vga");
            kprintln!("ticks  - timer state");
            kprintln!("mem    - frame stats");
        }
        "echo" => kprintln!("{}", arg),
        "clear" => vga::clear(),
        "ticks" => kprintln!("{} ticks, {} s", pit::ticks(), pit::seconds()),
        "mem" => kprintln!("{} / {} frames free", pmm::free_frames(), pmm::total_frames()),
        _ => kprintln!("unknown: {}", cmd),
    }
}
