use crate::arch::x86_64::port::inb;
use crate::drivers::input;
use core::sync::atomic::{AtomicBool, Ordering};

const DATA: u16 = 0x60;

static EXTENDED: AtomicBool = AtomicBool::new(false);
static SHIFT: AtomicBool = AtomicBool::new(false);

const KEYMAP: [u8; 59] = [
    0, 27, b'1', b'2', b'3', b'4', b'5', b'6', b'7', b'8', b'9', b'0', b'-', b'=', 8, 9,
    b'q', b'w', b'e', b'r', b't', b'y', b'u', b'i', b'o', b'p', b'[', b']', b'\n', 0,
    b'a', b's', b'd', b'f', b'g', b'h', b'j', b'k', b'l', b';', b'\'', b'`', 0, b'\\',
    b'z', b'x', b'c', b'v', b'b', b'n', b'm', b',', b'.', b'/', 0, b'*', 0, b' ', 0,
];

fn shifted(code: u8) -> u8 {
    match code {
        b'1' => b'!',
        b'2' => b'@',
        b'3' => b'#',
        b'4' => b'$',
        b'5' => b'%',
        b'6' => b'^',
        b'7' => b'&',
        b'8' => b'*',
        b'9' => b'(',
        b'0' => b')',
        b'-' => b'_',
        b'=' => b'+',
        b'[' => b'{',
        b']' => b'}',
        b';' => b':',
        b'\'' => b'"',
        b'`' => b'~',
        b'\\' => b'|',
        b',' => b'<',
        b'.' => b'>',
        b'/' => b'?',
        b'a'..=b'z' => code - 32,
        _ => code,
    }
}

pub fn handle() {
    let code = unsafe { inb(DATA) };
    if code == 0xE0 {
        EXTENDED.store(true, Ordering::Relaxed);
        return;
    }
    if EXTENDED.swap(false, Ordering::Relaxed) {
        return;
    }
    let released = code & 0x80 != 0;
    let index = (code & 0x7F) as usize;
    if index == 0x2A || index == 0x36 {
        SHIFT.store(!released, Ordering::Relaxed);
        return;
    }
    if released || index >= KEYMAP.len() {
        return;
    }
    let base = KEYMAP[index];
    if base == 0 {
        return;
    }
    let ch = if SHIFT.load(Ordering::Relaxed) { shifted(base) } else { base };
    input::push(ch);
}
