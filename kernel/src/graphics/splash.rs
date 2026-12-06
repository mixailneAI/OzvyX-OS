use super::font;
use super::framebuffer::{lerp, Framebuffer};
use core::ptr::{addr_of, addr_of_mut, copy_nonoverlapping};

pub const WIDTH: usize = 800;
pub const HEIGHT: usize = 600;

const TOP: u32 = 0x0B1020;
const BOTTOM: u32 = 0x05070D;
const LOGO: u32 = 0xE8F0FF;
const SUB: u32 = 0x5A7BA8;
const RULE: u32 = 0x2A3A5C;
const TRACK: u32 = 0x1E2740;
const ACCENT: u32 = 0x4DA3FF;
const LABEL: u32 = 0x6B8CB8;
const FOOT: u32 = 0x3A4A66;

const BAR_X: usize = 250;
const BAR_Y: usize = 360;
const BAR_W: usize = 300;
const BAR_H: usize = 6;

const SPIN_X: usize = 400;
const SPIN_Y: usize = 420;
const SPIN_R: usize = 22;
const DOT_R: usize = 3;

const LABEL_Y: usize = 460;
const FOOT_Y: usize = 560;

const OFFSETS: [(i32, i32); 12] = [
    (4096, 0),
    (3547, 2048),
    (2048, 3547),
    (0, 4096),
    (-2048, 3547),
    (-3547, 2048),
    (-4096, 0),
    (-3547, -2048),
    (-2048, -3547),
    (0, -4096),
    (2048, -3547),
    (3547, -2048),
];

static mut BASE: u64 = 0;
static mut PITCH: usize = 0;
static mut PCT: u32 = 0;
static mut LAST: [u8; 24] = [0; 24];
static mut LAST_LEN: usize = 0;

unsafe fn view() -> Framebuffer {
    Framebuffer::new(BASE, WIDTH, HEIGHT, PITCH)
}

unsafe fn band(fb: &mut Framebuffer, x: usize, y: usize, w: usize, h: usize) {
    let mut row = 0;
    while row < h {
        let t = ((y + row) * 255 / (HEIGHT - 1)) as u32;
        fb.rect(x, y + row, w, 1, lerp(TOP, BOTTOM, t));
        row += 1;
    }
}

pub fn info() -> (u64, usize) {
    unsafe { (BASE, PITCH) }
}

pub fn begin(base: u64, pitch: usize) {
    unsafe {
        BASE = base;
        PITCH = pitch;
        PCT = 0;
        LAST_LEN = 0;
        let mut fb = view();
        fb.vgradient(0, 0, WIDTH, HEIGHT, TOP, BOTTOM);
        let logo = "OZVYX";
        font::draw(&mut fb, (WIDTH - font::width(logo, 8)) / 2, 190, logo, LOGO, 8);
        fb.rect(340, 258, 120, 1, RULE);
        let sub = "OPERATING SYSTEM";
        font::draw(&mut fb, (WIDTH - font::width(sub, 2)) / 2, 272, sub, SUB, 2);
        fb.rounded(BAR_X, BAR_Y, BAR_W, BAR_H, 3, TRACK);
        let foot = "OZVYX OS 0.0.12";
        font::draw(&mut fb, (WIDTH - font::width(foot, 2)) / 2, FOOT_Y, foot, FOOT, 2);
    }
}

pub fn progress(pct: u32) {
    unsafe {
        if BASE == 0 {
            return;
        }
        let value = if pct > 100 { 100 } else { pct };
        if value == PCT {
            return;
        }
        let mut fb = view();
        fb.rounded(BAR_X, BAR_Y, BAR_W, BAR_H, 3, TRACK);
        if value > 0 {
            let mut w = BAR_W * value as usize / 100;
            if w < 6 {
                w = 6;
            }
            fb.rounded(BAR_X, BAR_Y, w, BAR_H, 3, ACCENT);
        }
        PCT = value;
    }
}

pub fn label(text: &str) {
    unsafe {
        if BASE == 0 {
            return;
        }
        let bytes = text.as_bytes();
        let n = if bytes.len() > 24 { 24 } else { bytes.len() };
        let old = core::slice::from_raw_parts(addr_of!(LAST) as *const u8, LAST_LEN);
        if n == LAST_LEN && old == &bytes[..n] {
            return;
        }
        let mut fb = view();
        band(&mut fb, 200, LABEL_Y, 400, 16);
        let slice = core::str::from_utf8_unchecked(&bytes[..n]);
        font::draw(&mut fb, (WIDTH - font::width(slice, 2)) / 2, LABEL_Y, slice, LABEL, 2);
        copy_nonoverlapping(bytes.as_ptr(), addr_of_mut!(LAST) as *mut u8, n);
        LAST_LEN = n;
    }
}

pub fn spin(phase: usize) {
    unsafe {
        if BASE == 0 {
            return;
        }
        let mut fb = view();
        let reach = SPIN_R + DOT_R + 2;
        band(&mut fb, SPIN_X - reach, SPIN_Y - reach, reach * 2, reach * 2);
        let mut i = 0;
        while i < 12 {
            let (ox, oy) = OFFSETS[i];
            let px = SPIN_X as i32 + ox * SPIN_R as i32 / 4096;
            let py = SPIN_Y as i32 + oy * SPIN_R as i32 / 4096;
            let dist = (i + 12 - phase % 12) % 12;
            let mut alpha = 230i32 - dist as i32 * 18;
            if dist == 0 {
                alpha = 255;
            }
            if alpha < 35 {
                alpha = 35;
            }
            if px >= 0 && py >= 0 {
                fb.disc(px as usize, py as usize, DOT_R, ACCENT, alpha as u32);
            }
            i += 1;
        }
    }
}

pub fn redraw() {
    unsafe {
        if BASE == 0 {
            return;
        }
        let base = BASE;
        let pitch = PITCH;
        begin(base, pitch);
        progress(100);
        label("READY");
    }
}
