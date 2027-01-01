//! 16×16 dokular için küçük PNG işleri.
use std::io::Cursor;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    /// Satır satır RGBA.
    pub rgba: Vec<u8>,
}

impl Image {
    pub fn new(width: u32, height: u32) -> Self {
        Self { width, height, rgba: vec![0; (width * height * 4) as usize] }
    }

    pub fn set(&mut self, x: u32, y: u32, c: [u8; 4]) {
        let i = ((y * self.width + x) * 4) as usize;
        self.rgba[i..i + 4].copy_from_slice(&c);
    }

    pub fn get(&self, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * self.width + x) * 4) as usize;
        self.rgba[i..i + 4].try_into().unwrap()
    }

    /// En çok 4096×4096; daha büyüğü ya da bozuk dosya okunmaz.
    pub fn read(data: &[u8]) -> Option<Self> {
        let mut d = png::Decoder::new(Cursor::new(data));
        d.set_transformations(png::Transformations::normalize_to_color8() | png::Transformations::ALPHA);
        let mut r = d.read_info().ok()?;
        let (w, h) = (r.info().width, r.info().height);
        if w > 4096 || h > 4096 {
            return None;
        }
        let mut buf = vec![0; r.output_buffer_size()?];
        let info = r.next_frame(&mut buf).ok()?;
        buf.truncate(info.buffer_size());
        let rgba = match info.color_type {
            png::ColorType::Rgba => buf,
            png::ColorType::GrayscaleAlpha => buf.chunks_exact(2).flat_map(|p| [p[0], p[0], p[0], p[1]]).collect(),
            png::ColorType::Rgb => buf.chunks_exact(3).flat_map(|p| [p[0], p[1], p[2], 255]).collect(),
            _ => return None,
        };
        (rgba.len() == (w * h * 4) as usize).then_some(Self { width: w, height: h, rgba })
    }

    pub fn png(&self) -> Vec<u8> {
        let mut out = Vec::new();
        let mut e = png::Encoder::new(&mut out, self.width, self.height);
        e.set_color(png::ColorType::Rgba);
        e.set_depth(png::BitDepth::Eight);
        e.write_header().and_then(|mut w| w.write_image_data(&self.rgba)).expect("bellekte PNG yazımı");
        out
    }

    pub fn cut(&self, x: u32, y: u32, width: u32, height: u32) -> Self {
        let mut out = Self::new(width, height);
        for (a, b) in (0..width).flat_map(|a| (0..height).map(move |b| (a, b))) {
            if x + a < self.width && y + b < self.height {
                out.set(a, b, self.get(x + a, y + b));
            }
        }
        out
    }
}

/// "#rrggbb"
pub fn color(hex: &str) -> Option<[u8; 4]> {
    let h = hex.strip_prefix('#').filter(|h| h.len() == 6 && h.is_ascii())?;
    let n = u32::from_str_radix(h, 16).ok()?;
    Some([(n >> 16) as u8, (n >> 8) as u8, n as u8, 255])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_survive_a_round_trip() {
        let mut i = Image::new(3, 2);
        i.set(1, 1, color("#102030").unwrap());
        assert_eq!(Image::read(&i.png()).unwrap(), i);
        assert_eq!(i.cut(1, 1, 1, 1).rgba, [16, 32, 48, 255]);
        assert!(Image::read(b"x").is_none() && color("#12345").is_none() && color("red").is_none());
    }
}
