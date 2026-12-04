use core::ptr;

pub struct Framebuffer {
    base: *mut u32,
    pub width: usize,
    pub height: usize,
    pitch: usize,
}

pub fn lerp(a: u32, b: u32, t: u32) -> u32 {
    let inv = 255 - t;
    let r = (((a >> 16) & 255) * inv + ((b >> 16) & 255) * t) / 255;
    let g = (((a >> 8) & 255) * inv + ((b >> 8) & 255) * t) / 255;
    let bl = ((a & 255) * inv + (b & 255) * t) / 255;
    (r << 16) | (g << 8) | bl
}

impl Framebuffer {
    pub unsafe fn new(base: u64, width: usize, height: usize, pitch: usize) -> Self {
        Framebuffer { base: base as *mut u32, width, height, pitch }
    }

    pub fn pixel(&mut self, x: usize, y: usize, color: u32) {
        if x < self.width && y < self.height {
            unsafe { ptr::write_volatile(self.base.add(y * self.pitch + x), color) };
        }
    }

    fn sample(&self, x: usize, y: usize) -> u32 {
        if x < self.width && y < self.height {
            unsafe { ptr::read_volatile(self.base.add(y * self.pitch + x)) }
        } else {
            0
        }
    }

    pub fn rect(&mut self, x: usize, y: usize, w: usize, h: usize, color: u32) {
        let mut row = 0;
        while row < h {
            let mut col = 0;
            while col < w {
                self.pixel(x + col, y + row, color);
                col += 1;
            }
            row += 1;
        }
    }

    pub fn blend(&mut self, x: usize, y: usize, color: u32, alpha: u32) {
        if x >= self.width || y >= self.height {
            return;
        }
        let dst = self.sample(x, y);
        let inv = 255 - alpha;
        let r = (((color >> 16) & 255) * alpha + ((dst >> 16) & 255) * inv) / 255;
        let g = (((color >> 8) & 255) * alpha + ((dst >> 8) & 255) * inv) / 255;
        let b = ((color & 255) * alpha + (dst & 255) * inv) / 255;
        self.pixel(x, y, (r << 16) | (g << 8) | b);
    }

    pub fn rounded(&mut self, x: usize, y: usize, w: usize, h: usize, r: usize, color: u32) {
        if r * 2 > w || r * 2 > h || w == 0 || h == 0 {
            self.rect(x, y, w, h, color);
            return;
        }
        let mut row = 0;
        while row < h {
            let dy = if row < r {
                r - row
            } else if row >= h - r {
                row - (h - r - 1)
            } else {
                0
            };
            let mut col = 0;
            while col < w {
                let dx = if col < r {
                    r - col
                } else if col >= w - r {
                    col - (w - r - 1)
                } else {
                    0
                };
                if dx * dx + dy * dy <= r * r {
                    self.pixel(x + col, y + row, color);
                }
                col += 1;
            }
            row += 1;
        }
    }

    pub fn disc(&mut self, cx: usize, cy: usize, r: usize, color: u32, alpha: u32) {
        let ri = r as i32;
        let mut dy = -ri;
        while dy <= ri {
            let mut dx = -ri;
            while dx <= ri {
                if dx * dx + dy * dy <= ri * ri {
                    let px = cx as i32 + dx;
                    let py = cy as i32 + dy;
                    if px >= 0 && py >= 0 {
                        self.blend(px as usize, py as usize, color, alpha);
                    }
                }
                dx += 1;
            }
            dy += 1;
        }
    }

    pub fn vgradient(&mut self, x: usize, y: usize, w: usize, h: usize, top: u32, bottom: u32) {
        let mut row = 0;
        while row < h {
            let t = if h > 1 { (row * 255 / (h - 1)) as u32 } else { 0 };
            self.rect(x, y + row, w, 1, lerp(top, bottom, t));
            row += 1;
        }
    }
}
