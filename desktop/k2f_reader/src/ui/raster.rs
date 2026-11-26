use image::RgbaImage;

#[derive(Debug, Clone)]
pub struct Raster {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u32>,
}

impl Raster {
    pub fn blank(width: u32, height: u32, color: u32) -> Self {
        let n = width as usize * height as usize;
        Self {
            width,
            height,
            pixels: vec![color; n],
        }
    }

    /// Straight RGB888, row-major. Short buffers are padded white.
    pub fn from_rgb(width: u32, height: u32, rgb: &[u8]) -> Self {
        let n = width as usize * height as usize;
        let mut pixels = Vec::with_capacity(n);
        for px in rgb.chunks_exact(3).take(n) {
            pixels.push(xrgb(px[0], px[1], px[2]));
        }
        pixels.resize(n, 0x00FF_FFFF);
        Self {
            width,
            height,
            pixels,
        }
    }

    pub fn from_rgba(img: &RgbaImage) -> Self {
        Self::from_rgba_bytes(img.width(), img.height(), img.as_raw())
    }

    /// Straight RGBA8888, row-major. Alpha is dropped; only R, G, and B are kept.
    pub fn from_rgba_bytes(width: u32, height: u32, rgba: &[u8]) -> Self {
        let mut pixels = Vec::with_capacity(rgba.len() / 4);
        for px in rgba.chunks_exact(4) {
            pixels.push(xrgb(px[0], px[1], px[2]));
        }
        Self {
            width,
            height,
            pixels,
        }
    }

    pub fn get(&self, x: u32, y: u32) -> Option<u32> {
        if x >= self.width || y >= self.height {
            return None;
        }
        Some(self.pixels[(y as usize) * (self.width as usize) + x as usize])
    }
}

pub fn decode_png(bytes: &[u8]) -> anyhow::Result<RgbaImage> {
    Ok(image::load_from_memory(bytes)?.to_rgba8())
}

pub fn xrgb(r: u8, g: u8, b: u8) -> u32 {
    ((r as u32) << 16) | ((g as u32) << 8) | (b as u32)
}
