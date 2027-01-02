use gpui::{
    AnyElement, Context, MouseButton, MouseDownEvent, ScrollHandle, SharedString, div, point,
    prelude::*, px, rgba,
};

use crate::TwinSubApp;
use crate::model::{DragInteraction, ScrollbarTarget};
use crate::theme::ThemePalette;

/// Lightweight draggable vertical scrollbar overlay paired with a `ScrollHandle`.
/// GPUI 0.3.0's `overflow_y_scroll()` handles clipping and wheel offsets without painting a bar.
pub(crate) fn render_v_scrollbar(
    target: ScrollbarTarget,
    handle: &ScrollHandle,
    dragging_this: bool,
    pal: &ThemePalette,
    cx: &mut Context<TwinSubApp>,
) -> AnyElement {
    let max_scroll = handle.max_offset().y.as_f32();
    let viewport_h = handle.bounds().size.height.as_f32();
    if max_scroll <= 1.0 || viewport_h <= 1.0 {
        return div().w(px(0.)).h(px(0.)).into_any_element();
    }

    let offset_y = handle.offset().y.as_f32().clamp(-max_scroll, 0.0);
    let track_h = (viewport_h - 4.0).max(20.0);
    let content_h = viewport_h + max_scroll;
    let thumb_h = (track_h * (viewport_h / content_h)).clamp(24.0, track_h);
    let usable = (track_h - thumb_h).max(1.0);
    let progress = (-offset_y / max_scroll).clamp(0.0, 1.0);
    let thumb_top = progress * usable;

    let track_bg = if pal.is_light {
        rgba(0x0F172A12)
    } else {
        rgba(0xFFFFFF12)
    };
    let thumb_bg = if dragging_this {
        pal.accent
    } else if pal.is_light {
        rgba(0x64748B99)
    } else {
        rgba(0x94A3B877)
    };
    let thumb_hover = if pal.is_light {
        rgba(0x475569CC)
    } else {
        rgba(0xCBD5E1AA)
    };
    let track_w = if dragging_this { 7. } else { 6. };

    div()
        .id(SharedString::from(format!("vsb-{target:?}")))
        .absolute()
        .top(px(2.))
        .bottom(px(2.))
        .right(px(0.))
        .w(px(12.))
        .pr(px(2.))
        .block_mouse_except_scroll()
        .flex()
        .justify_end()
        .cursor_pointer()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                let h = this.scroll_handle_for(target);
                let live_max = h.max_offset().y.as_f32();
                let live_vp = h.bounds().size.height.as_f32();
                if live_max <= 1.0 || live_vp <= 1.0 {
                    return;
                }
                let live_offset = h.offset().y.as_f32().clamp(-live_max, 0.0);
                let live_track_h = (live_vp - 4.0).max(20.0);
                let live_thumb_h =
                    (live_track_h * (live_vp / (live_vp + live_max))).clamp(24.0, live_track_h);
                let live_usable = (live_track_h - live_thumb_h).max(1.0);
                let live_thumb_top = ((-live_offset / live_max).clamp(0.0, 1.0)) * live_usable;
                let live_bounds_top = h.bounds().top().as_f32() + 2.0;
                let local_y = ev.position.y.as_f32() - live_bounds_top;

                let start_offset_y =
                    if local_y >= live_thumb_top && local_y <= live_thumb_top + live_thumb_h {
                        live_offset
                    } else {
                        let ratio =
                            ((local_y - live_thumb_h * 0.5) / live_usable).clamp(0.0, 1.0);
                        let jumped_y = -ratio * live_max;
                        h.set_offset(point(px(0.), px(jumped_y)));
                        jumped_y
                    };
                this.dragging = Some(DragInteraction::Scrollbar {
                    target,
                    start_y: ev.position.y.as_f32(),
                    start_offset_y,
                    usable_track_h: live_usable,
                    max_scroll: live_max,
                });
                cx.notify();
            }),
        )
        .child(
            div()
                .relative()
                .w(px(track_w))
                .h_full()
                .rounded_full()
                .bg(track_bg)
                .child(
                    div()
                        .absolute()
                        .left_0()
                        .right_0()
                        .top(px(thumb_top))
                        .h(px(thumb_h))
                        .rounded_full()
                        .bg(thumb_bg)
                        .when(!dragging_this, move |el| el.hover(move |s| s.bg(thumb_hover))),
                ),
        )
        .into_any_element()
}
