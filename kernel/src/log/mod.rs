use crate::arch::x86_64::interrupts;
use core::fmt;
use core::fmt::Write;

pub struct KWriter;

impl fmt::Write for KWriter {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        crate::arch::x86_64::vga::writer().write_raw(text);
        crate::arch::x86_64::serial::write_str(text);
        Ok(())
    }
}

pub fn _kprint(args: fmt::Arguments) {
    let flags = unsafe { interrupts::save_disable() };
    let mut writer = KWriter;
    let _ = writer.write_fmt(args);
    unsafe { interrupts::restore(flags) };
}

#[macro_export]
macro_rules! kprint {
    ($($arg:tt)*) => { $crate::log::_kprint(format_args!($($arg)*)) };
}

#[macro_export]
macro_rules! kprintln {
    ($($arg:tt)*) => { $crate::kprint!("{}\n", format_args!($($arg)*)) };
}
