use std::sync::Arc;

use gpui::RenderImage;
use image::{Frame, RgbaImage};
use smallvec::SmallVec;
use twinsub_app::fit_aspect_into_box;

use crate::theme::hsv_to_rgb;

pub const NORMAL_MAX_W: u32 = 1280;
pub const NORMAL_MAX_H: u32 = 720;
pub const FOCUS_MAX_W: u32 = 1920;
pub const FOCUS_MAX_H: u32 = 1080;
pub const MAX_STAGE_CSS_W: f32 = 1024.0;

/// Fit `PlayRes` aspect ratio inside `(avail_w, avail_h)` without clipping vertically.
pub fn fit_stage_box(play_res_x: u32, play_res_y: u32, avail_w: f32, avail_h: f32) -> (f32, f32) {
    let aspect = (play_res_x.max(1) as f32) / (play_res_y.max(1) as f32);
    let max_w = avail_w.clamp(120.0, MAX_STAGE_CSS_W);
    let max_h = avail_h.max(120.0);
    if max_w / max_h > aspect {
        let h = max_h;
        (h * aspect, h)
    } else {
        let w = max_w;
        (w, w / aspect)
    }
}

/// Compute crisp `libass` rasterization dimensions for the current stage size & DPI.
/// `PlayRes` only controls aspect ratio — never down-cap rasterization to `384x288`.
pub fn compute_preview_render_size(
    play_res_x: u32,
    play_res_y: u32,
    box_w: f32,
    box_h: f32,
    scale_factor: f32,
    zoom_focus: bool,
) -> (u32, u32) {
    if zoom_focus {
        return fit_aspect_into_box(play_res_x, play_res_y, FOCUS_MAX_W, FOCUS_MAX_H);
    }
    if box_w <= 1.0 || box_h <= 1.0 {
        return fit_aspect_into_box(play_res_x, play_res_y, NORMAL_MAX_W, NORMAL_MAX_H);
    }
    let eff_dpr = scale_factor.clamp(1.0, 2.0);
    let desired_w = (box_w * eff_dpr).round().max(64.0) as u32;
    let desired_h = (box_h * eff_dpr).round().max(64.0) as u32;
    fit_aspect_into_box(
        play_res_x,
        play_res_y,
        desired_w.min(NORMAL_MAX_W).max(64),
        desired_h.min(NORMAL_MAX_H).max(64),
    )
}

/// Convert a dirty-rect straight RGBA buffer into a full-size straight BGRA `RenderImage`
/// required by GPUI 0.3.0.
pub fn dirty_straight_rgba_to_render_image(
    width: u32,
    height: u32,
    dirty_x: u32,
    dirty_y: u32,
    dirty_w: u32,
    dirty_h: u32,
    dirty_rgba: &[u8],
) -> Option<Arc<RenderImage>> {
    let full_w = width as usize;
    let full_h = height as usize;
    let mut bgra = vec![0u8; full_w.checked_mul(full_h)?.checked_mul(4)?];

    if dirty_w > 0 && dirty_h > 0 {
        let rw = dirty_w as usize;
        let rh = dirty_h as usize;
        let x0 = dirty_x as usize;
        let y0 = dirty_y as usize;
        let full_stride = full_w * 4;
        let dirty_stride = rw * 4;

        for dy in 0..rh {
            if y0 + dy >= full_h {
                break;
            }
            let src_start = dy * dirty_stride;
            let src_end = src_start + dirty_stride;
            if src_end > dirty_rgba.len() {
                break;
            }
            let dst_row_start = (y0 + dy) * full_stride + x0 * 4;
            let copy_w = rw.min(full_w.saturating_sub(x0));
            for dx in 0..copy_w {
                let s = src_start + dx * 4;
                let d = dst_row_start + dx * 4;
                bgra[d] = dirty_rgba[s + 2];
                bgra[d + 1] = dirty_rgba[s + 1];
                bgra[d + 2] = dirty_rgba[s];
                bgra[d + 3] = dirty_rgba[s + 3];
            }
        }
    }

    let img_buf = RgbaImage::from_raw(width, height, bgra)?;
    Some(Arc::new(RenderImage::new(SmallVec::from_elem(
        Frame::new(img_buf),
        1,
    ))))
}

/// Build a 64x48 straight BGRA HSV saturation/value gradient square for the given hue (0..360).
pub fn build_color_sv_image(hue_deg: f32) -> Option<Arc<RenderImage>> {
    let w = 64u32;
    let h = 48u32;
    let mut bgra = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        let v = 1.0 - (y as f32 / (h - 1) as f32);
        for x in 0..w {
            let s = x as f32 / (w - 1) as f32;
            let (r, g, b) = hsv_to_rgb(hue_deg, s, v);
            let idx = ((y * w + x) * 4) as usize;
            bgra[idx] = b;
            bgra[idx + 1] = g;
            bgra[idx + 2] = r;
            bgra[idx + 3] = 255;
        }
    }
    let img_buf = RgbaImage::from_raw(w, h, bgra)?;
    Some(Arc::new(RenderImage::new(SmallVec::from_elem(
        Frame::new(img_buf),
        1,
    ))))
}

/// Build a 180x1 straight BGRA hue spectrum rainbow bar (cached once per app lifetime).
pub fn build_color_hue_bar_image() -> Option<Arc<RenderImage>> {
    let w = 180u32;
    let h = 1u32;
    let mut bgra = vec![0u8; (w * h * 4) as usize];
    for x in 0..w {
        let hue = (x as f32 / (w - 1) as f32) * 360.0;
        let (r, g, b) = hsv_to_rgb(hue, 1.0, 1.0);
        let idx = (x * 4) as usize;
        bgra[idx] = b;
        bgra[idx + 1] = g;
        bgra[idx + 2] = r;
        bgra[idx + 3] = 255;
    }
    let img_buf = RgbaImage::from_raw(w, h, bgra)?;
    Some(Arc::new(RenderImage::new(SmallVec::from_elem(
        Frame::new(img_buf),
        1,
    ))))
}
