use super::cmos;

pub struct DateTime {
    pub year: u16,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
}

fn bcd(value: u8) -> u8 {
    (value & 0x0F) + (value >> 4) * 10
}

pub fn now() -> DateTime {
    while cmos::read(0x0A) & 0x80 != 0 {}
    let status = cmos::read(0x0B);
    let binary = status & 0x04 != 0;
    let hour24 = status & 0x02 != 0;
    let mut second = cmos::read(0x00);
    let mut minute = cmos::read(0x02);
    let raw_hour = cmos::read(0x04);
    let mut day = cmos::read(0x07);
    let mut month = cmos::read(0x08);
    let mut year = cmos::read(0x09);
    let pm = raw_hour & 0x80 != 0;
    let mut hour = raw_hour & 0x7F;
    if !binary {
        second = bcd(second);
        minute = bcd(minute);
        hour = bcd(hour);
        day = bcd(day);
        month = bcd(month);
        year = bcd(year);
    }
    if !hour24 && pm {
        hour = (hour % 12) + 12;
    }
    DateTime {
        year: 2000 + year as u16,
        month,
        day,
        hour,
        minute,
        second,
    }
}
