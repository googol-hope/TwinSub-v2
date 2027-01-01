use std::io::Cursor;

use crate::supervisor::RenderClientError;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackdropMode {
    Transparent,
    Dark,
    Light,
    SolidRgba([u8; 4]),
}

/// Convert a single premultiplied RGBA pixel to straight RGBA with accurate rounding.
#[inline]
pub fn unpremultiply_rgba_pixel(r: u8, g: u8, b: u8, a: u8) -> [u8; 4] {
    if a == 0 {
        return [0, 0, 0, 0];
    }
    if a == 255 {
        return [r, g, b, 255];
    }
    let af = a as u32;
    let half = af / 2;
    let ur = ((r as u32 * 255 + half) / af).min(255) as u8;
    let ug = ((g as u32 * 255 + half) / af).min(255) as u8;
    let ub = ((b as u32 * 255 + half) / af).min(255) as u8;
    [ur, ug, ub, a]
}

/// Composite premultiplied RGBA over a backdrop color, producing straight RGBA bytes for PNG output.
pub fn composite_over_backdrop(
    premul_rgba: &[u8],
    width: u32,
    height: u32,
    backdrop: BackdropMode,
) -> Vec<u8> {
    let expected = width as usize * height as usize * 4;
    let len = premul_rgba.len().min(expected);
    let mut out = vec![0u8; expected];

    match backdrop {
        BackdropMode::Transparent => {
            for (dst, src) in out[..len].chunks_exact_mut(4).zip(premul_rgba[..len].chunks_exact(4)) {
                dst.copy_from_slice(&unpremultiply_rgba_pixel(src[0], src[1], src[2], src[3]));
            }
        }
        other => {
            let [br, bg, bb, ba] = match other {
                BackdropMode::Dark => [18, 22, 28, 255],
                BackdropMode::Light => [242, 244, 247, 255],
                BackdropMode::SolidRgba(c) => c,
                BackdropMode::Transparent => unreachable!(),
            };
            let bg_r = (br as u32 * ba as u32 + 127) / 255;
            let bg_g = (bg as u32 * ba as u32 + 127) / 255;
            let bg_b = (bb as u32 * ba as u32 + 127) / 255;

            for (dst, src) in out[..len].chunks_exact_mut(4).zip(premul_rgba[..len].chunks_exact(4)) {
                let sr = src[0] as u32;
                let sg = src[1] as u32;
                let sb = src[2] as u32;
                let sa = src[3] as u32;
                let inv_a = 255 - sa;
                let pr = (sr + (bg_r * inv_a + 127) / 255).min(255) as u8;
                let pg = (sg + (bg_g * inv_a + 127) / 255).min(255) as u8;
                let pb = (sb + (bg_b * inv_a + 127) / 255).min(255) as u8;
                let pa = (sa + (ba as u32 * inv_a + 127) / 255).min(255) as u8;
                dst.copy_from_slice(&unpremultiply_rgba_pixel(pr, pg, pb, pa));
            }
        }
    }

    out
}

pub fn encode_rgba_to_png(
    premul_rgba: &[u8],
    width: u32,
    height: u32,
    backdrop: BackdropMode,
) -> Result<Vec<u8>, RenderClientError> {
    let straight = composite_over_backdrop(premul_rgba, width, height, backdrop);
    let mut png_bytes = Vec::new();
    {
        let mut encoder = png::Encoder::new(Cursor::new(&mut png_bytes), width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder
            .write_header()
            .map_err(|e| RenderClientError::Png(e.to_string()))?;
        writer
            .write_image_data(&straight)
            .map_err(|e| RenderClientError::Png(e.to_string()))?;
    }
    Ok(png_bytes)
}
