//! PNG <-> Windows DIB (CF_DIB) conversion helpers for the clipboard (pure, testable).

use std::io::Cursor;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rgba {
    pub width: u32,
    pub height: u32,
    /// RGBA8, top-to-bottom rows.
    pub pixels: Vec<u8>,
}

pub fn encode_png(img: &Rgba) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, img.width, img.height);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut w = enc.write_header().ok()?;
        w.write_image_data(&img.pixels).ok()?;
    }
    Some(out)
}

pub fn decode_png(bytes: &[u8]) -> Option<Rgba> {
    let mut dec = png::Decoder::new(Cursor::new(bytes));
    dec.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = dec.read_info().ok()?;
    let mut buf = vec![0u8; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buf).ok()?;
    let (w, h) = (info.width, info.height);
    let data = &buf[..info.buffer_size()];
    let px = (w as usize) * (h as usize);
    let mut rgba = Vec::with_capacity(px * 4);
    match info.color_type {
        png::ColorType::Rgba => rgba.extend_from_slice(data),
        png::ColorType::Rgb => {
            for c in data.chunks_exact(3) {
                rgba.extend_from_slice(&[c[0], c[1], c[2], 255]);
            }
        }
        png::ColorType::Grayscale => {
            for &g in data {
                rgba.extend_from_slice(&[g, g, g, 255]);
            }
        }
        png::ColorType::GrayscaleAlpha => {
            for c in data.chunks_exact(2) {
                rgba.extend_from_slice(&[c[0], c[0], c[0], c[1]]);
            }
        }
        png::ColorType::Indexed => return None,
    }
    if rgba.len() != px * 4 {
        return None;
    }
    Some(Rgba { width: w, height: h, pixels: rgba })
}

fn le_u16(b: &[u8], o: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(o..o + 2)?.try_into().ok()?))
}
fn le_u32(b: &[u8], o: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(o..o + 4)?.try_into().ok()?))
}
fn le_i32(b: &[u8], o: usize) -> Option<i32> {
    Some(i32::from_le_bytes(b.get(o..o + 4)?.try_into().ok()?))
}

/// Decodes a packed DIB (BITMAPINFOHEADER/V4/V5 + pixels, as in CF_DIB/CF_DIBV5).
/// Supports 24 and 32 bpp, BI_RGB / BI_BITFIELDS with the standard BGRA masks.
pub fn dib_to_rgba(dib: &[u8]) -> Option<Rgba> {
    let header_size = le_u32(dib, 0)? as usize;
    if header_size < 40 || dib.len() < header_size {
        return None;
    }
    let width = le_i32(dib, 4)?;
    let height = le_i32(dib, 8)?;
    let bpp = le_u16(dib, 14)?;
    let compression = le_u32(dib, 16)?;
    let clr_used = le_u32(dib, 32)? as usize;
    if width <= 0 || height == 0 || !(bpp == 24 || bpp == 32) {
        return None;
    }
    if compression != 0 && compression != 3 {
        return None;
    }
    let mut offset = header_size + clr_used * 4;
    if compression == 3 {
        if header_size == 40 {
            // three DWORD masks follow the header
            let rm = le_u32(dib, 40)?;
            let gm = le_u32(dib, 44)?;
            let bm = le_u32(dib, 48)?;
            if (rm, gm, bm) != (0x00FF_0000, 0x0000_FF00, 0x0000_00FF) {
                return None;
            }
            offset += 12;
        } else if header_size >= 52 {
            let rm = le_u32(dib, 40)?;
            let gm = le_u32(dib, 44)?;
            let bm = le_u32(dib, 48)?;
            if (rm, gm, bm) != (0x00FF_0000, 0x0000_FF00, 0x0000_00FF) {
                return None;
            }
        }
    }
    let w = width as usize;
    let h = height.unsigned_abs() as usize;
    let top_down = height < 0;
    let bytes_pp = (bpp / 8) as usize;
    let stride = (w * bytes_pp + 3) & !3;
    let needed = offset.checked_add(stride.checked_mul(h)?)?;
    if dib.len() < needed {
        return None;
    }
    let mut out = vec![0u8; w * h * 4];
    let mut any_alpha = false;
    for row in 0..h {
        let src_row = if top_down { row } else { h - 1 - row };
        let src = &dib[offset + src_row * stride..offset + src_row * stride + w * bytes_pp];
        for x in 0..w {
            let s = &src[x * bytes_pp..];
            let d = (row * w + x) * 4;
            out[d] = s[2];
            out[d + 1] = s[1];
            out[d + 2] = s[0];
            let a = if bytes_pp == 4 { s[3] } else { 255 };
            if a != 0 {
                any_alpha = true;
            }
            out[d + 3] = a;
        }
    }
    if !any_alpha {
        // 32bpp BI_RGB bitmaps usually leave the 4th byte unused (zero): treat as opaque.
        for px in out.chunks_exact_mut(4) {
            px[3] = 255;
        }
    }
    Some(Rgba { width: w as u32, height: h as u32, pixels: out })
}

/// Builds a packed 32bpp bottom-up BI_RGB DIB (BITMAPINFOHEADER + BGRA pixels) for CF_DIB.
pub fn rgba_to_dib(img: &Rgba) -> Vec<u8> {
    let (w, h) = (img.width as usize, img.height as usize);
    let mut out = Vec::with_capacity(40 + w * h * 4);
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&(w as i32).to_le_bytes());
    out.extend_from_slice(&(h as i32).to_le_bytes()); // positive = bottom-up
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&32u16.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes()); // BI_RGB
    out.extend_from_slice(&((w * h * 4) as u32).to_le_bytes());
    out.extend_from_slice(&0i32.to_le_bytes());
    out.extend_from_slice(&0i32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    for row in (0..h).rev() {
        for x in 0..w {
            let p = &img.pixels[(row * w + x) * 4..(row * w + x) * 4 + 4];
            out.extend_from_slice(&[p[2], p[1], p[0], p[3]]);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Rgba {
        Rgba {
            width: 3,
            height: 2,
            pixels: vec![
                255, 0, 0, 255, 0, 255, 0, 200, 0, 0, 255, 128, //
                10, 20, 30, 255, 40, 50, 60, 255, 70, 80, 90, 255,
            ],
        }
    }

    #[test]
    fn png_roundtrip() {
        let img = sample();
        let png = encode_png(&img).unwrap();
        assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
        assert_eq!(decode_png(&png).unwrap(), img);
    }

    #[test]
    fn dib_roundtrip_preserves_pixels_and_orientation() {
        let img = sample();
        let dib = rgba_to_dib(&img);
        assert_eq!(dib_to_rgba(&dib).unwrap(), img);
    }

    #[test]
    fn opaque_when_alpha_channel_unused() {
        let mut img = sample();
        for p in img.pixels.chunks_exact_mut(4) {
            p[3] = 0;
        }
        let dib = rgba_to_dib(&img);
        let back = dib_to_rgba(&dib).unwrap();
        assert!(back.pixels.chunks_exact(4).all(|p| p[3] == 255));
    }

    #[test]
    fn decodes_24bpp_with_row_padding() {
        // 1x2 image, 24bpp: stride = 4 bytes per row
        let mut dib = Vec::new();
        dib.extend_from_slice(&40u32.to_le_bytes());
        dib.extend_from_slice(&1i32.to_le_bytes());
        dib.extend_from_slice(&2i32.to_le_bytes());
        dib.extend_from_slice(&1u16.to_le_bytes());
        dib.extend_from_slice(&24u16.to_le_bytes());
        dib.extend_from_slice(&[0u8; 24]);
        dib.extend_from_slice(&[1, 2, 3, 0]); // bottom row BGR
        dib.extend_from_slice(&[4, 5, 6, 0]); // top row BGR
        let img = dib_to_rgba(&dib).unwrap();
        assert_eq!(img.pixels, vec![6, 5, 4, 255, 3, 2, 1, 255]);
    }

    #[test]
    fn rejects_garbage() {
        assert!(dib_to_rgba(&[1, 2, 3]).is_none());
        assert!(decode_png(b"not a png").is_none());
    }
}
