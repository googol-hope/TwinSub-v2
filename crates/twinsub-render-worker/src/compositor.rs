use twinsub_render_client::Rect;

use crate::libass_ffi::AssImage;

/// Clear ONLY the previous dirty rectangle in the target slot buffer (fast scanline fill).
pub fn clear_rect(dst: &mut [u8], canvas_w: u32, canvas_h: u32, rect: Rect) {
    if rect.is_empty() {
        return;
    }
    let x0 = rect.x.min(canvas_w) as usize;
    let y0 = rect.y.min(canvas_h) as usize;
    let x1 = rect.x.saturating_add(rect.width).min(canvas_w) as usize;
    let y1 = rect.y.saturating_add(rect.height).min(canvas_h) as usize;
    if x1 <= x0 || y1 <= y0 {
        return;
    }
    let row_stride = canvas_w as usize * 4;
    let span_bytes = (x1 - x0) * 4;
    for y in y0..y1 {
        let start = y * row_stride + x0 * 4;
        let end = start + span_bytes;
        if end <= dst.len() {
            dst[start..end].fill(0);
        }
    }
}

/// Composite an `ASS_Image` linked list into Premultiplied RGBA inside `dst`,
/// clearing only `prev_dirty` and returning the new tight bounding `DirtyRect`.
pub fn composite_ass_images(
    mut img_ptr: *const AssImage,
    dst: &mut [u8],
    canvas_w: u32,
    canvas_h: u32,
    prev_dirty: Option<Rect>,
    crop_rect: Option<Rect>,
) -> Option<Rect> {
    if let Some(old) = prev_dirty {
        clear_rect(dst, canvas_w, canvas_h, old);
    }

    if img_ptr.is_null() {
        return None;
    }

    let clip_x0 = crop_rect.map_or(0, |r| r.x.min(canvas_w)) as i32;
    let clip_y0 = crop_rect.map_or(0, |r| r.y.min(canvas_h)) as i32;
    let clip_x1 = crop_rect
        .map_or(canvas_w, |r| r.x.saturating_add(r.width).min(canvas_w)) as i32;
    let clip_y1 = crop_rect
        .map_or(canvas_h, |r| r.y.saturating_add(r.height).min(canvas_h)) as i32;

    let stride_px = canvas_w as usize;
    let mut dirty: Option<Rect> = None;

    while !img_ptr.is_null() {
        let img = unsafe { &*img_ptr };
        img_ptr = img.next;

        if img.w <= 0 || img.h <= 0 || img.bitmap.is_null() || img.stride <= 0 {
            continue;
        }

        // libass color is 0xRRGGBBAA where AA is inverted transparency (0x00 opaque, 0xFF transparent).
        let c = img.color;
        let src_r = ((c >> 24) & 0xFF) as u32;
        let src_g = ((c >> 16) & 0xFF) as u32;
        let src_b = ((c >> 8) & 0xFF) as u32;
        let opacity = 255u32.saturating_sub(c & 0xFF);
        if opacity == 0 {
            continue;
        }

        let sx0 = img.dst_x.max(clip_x0);
        let sy0 = img.dst_y.max(clip_y0);
        let sx1 = (img.dst_x.saturating_add(img.w)).min(clip_x1);
        let sy1 = (img.dst_y.saturating_add(img.h)).min(clip_y1);
        if sx1 <= sx0 || sy1 <= sy0 {
            continue;
        }

        let layer_rect = Rect {
            x: sx0 as u32,
            y: sy0 as u32,
            width: (sx1 - sx0) as u32,
            height: (sy1 - sy0) as u32,
        };
        dirty = Some(match dirty {
            Some(d) => d.union(layer_rect),
            None => layer_rect,
        });

        let off_x = (sx0 - img.dst_x) as usize;
        let off_y = (sy0 - img.dst_y) as usize;
        let draw_w = (sx1 - sx0) as usize;
        let bmp_stride = img.stride as usize;

        for dy in 0..(sy1 - sy0) as usize {
            let src_row_ptr = unsafe { img.bitmap.add((off_y + dy) * bmp_stride + off_x) };
            let src_row = unsafe { std::slice::from_raw_parts(src_row_ptr, draw_w) };

            let dst_row_start = ((sy0 as usize + dy) * stride_px + sx0 as usize) * 4;
            let dst_row_end = dst_row_start + draw_w * 4;
            let dst_row = &mut dst[dst_row_start..dst_row_end];

            for (px, &cov) in dst_row.chunks_exact_mut(4).zip(src_row.iter()) {
                if cov == 0 {
                    continue;
                }
                let eff_a = (cov as u32 * opacity + 127) / 255;
                if eff_a == 0 {
                    continue;
                }
                // Premultiplied source RGB
                let sp_r = (src_r * eff_a + 127) / 255;
                let sp_g = (src_g * eff_a + 127) / 255;
                let sp_b = (src_b * eff_a + 127) / 255;

                if eff_a == 255 {
                    px[0] = sp_r as u8;
                    px[1] = sp_g as u8;
                    px[2] = sp_b as u8;
                    px[3] = 255;
                } else {
                    let inv_a = 255 - eff_a;
                    px[0] = (sp_r + (px[0] as u32 * inv_a + 127) / 255).min(255) as u8;
                    px[1] = (sp_g + (px[1] as u32 * inv_a + 127) / 255).min(255) as u8;
                    px[2] = (sp_b + (px[2] as u32 * inv_a + 127) / 255).min(255) as u8;
                    px[3] = (eff_a + (px[3] as u32 * inv_a + 127) / 255).min(255) as u8;
                }
            }
        }
    }

    dirty
}
