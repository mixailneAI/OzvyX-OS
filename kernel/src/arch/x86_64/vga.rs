use core::fmt;
use core::ptr::addr_of_mut;

const COLS: usize = 80;
const ROWS: usize = 25;
const BUFFER: *mut u16 = 0xB8000 as *mut u16;
const ATTR: u16 = 0x0F00;
const BLANK: u16 = ATTR | 0x20;

pub struct Writer {
    col: usize,
    row: usize,
}

impl Writer {
    pub const fn new() -> Self {
        Writer { col: 0, row: 0 }
    }

    fn cell(&self, row: usize, col: usize) -> *mut u16 {
        unsafe { BUFFER.add(row * COLS + col) }
    }

    pub fn clear(&mut self) {
        for row in 0..ROWS {
            for col in 0..COLS {
                unsafe { self.cell(row, col).write_volatile(BLANK) };
            }
        }
        self.col = 0;
        self.row = 0;
    }

    fn scroll(&mut self) {
        unsafe {
            core::ptr::copy(BUFFER.add(COLS), BUFFER, COLS * (ROWS - 1));
            let last = BUFFER.add(COLS * (ROWS - 1));
            for col in 0..COLS {
                last.add(col).write_volatile(BLANK);
            }
        }
        self.row = ROWS - 1;
    }

    fn newline(&mut self) {
        self.col = 0;
        self.row += 1;
        if self.row == ROWS {
            self.scroll();
        }
    }

    pub fn write_byte(&mut self, byte: u8) {
        match byte {
            b'\n' => self.newline(),
            8 => {
                if self.col > 0 {
                    self.col -= 1;
                    unsafe { self.cell(self.row, self.col).write_volatile(BLANK) };
                }
            }
            _ => {
                unsafe { self.cell(self.row, self.col).write_volatile(ATTR | byte as u16) };
                self.col += 1;
                if self.col == COLS {
                    self.newline();
                }
            }
        }
    }

    pub fn write_raw(&mut self, text: &str) {
        for byte in text.bytes() {
            self.write_byte(byte);
        }
    }
}

impl fmt::Write for Writer {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        self.write_raw(text);
        Ok(())
    }
}

static mut WRITER: Writer = Writer::new();

pub fn writer() -> &'static mut Writer {
    unsafe { &mut *addr_of_mut!(WRITER) }
}

pub fn clear() {
    writer().clear();
}
