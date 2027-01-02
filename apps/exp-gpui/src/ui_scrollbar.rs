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
    let thumb_h = (track_h * (viewport_h / content_h)).clamp(22.0, track_h);
    let usable = (track_h - thumb_h).max(1.0);
    let progress = (-offset_y / max_scroll).clamp(0.0, 1.0);
    let thumb_top = progress * usable;
    let bounds_top = handle.bounds().top().as_f32() + 2.0;

    let track_bg = if pal.is_light {
        rgba(0x0F172A0E)
    } else {
        rgba(0xFFFFFF0D)
    };
    let thumb_bg = if dragging_this {
        pal.accent
    } else if pal.is_light {
        rgba(0x64748B88)
    } else {
        rgba(0x94A3B866)
    };
    let thumb_hover = if pal.is_light {
        rgba(0x475569BB)
    } else {
        rgba(0xCBD5E199)
    };

    div()
        .id(SharedString::from(format!("vsb-{target:?}")))
        .absolute()
        .top(px(2.))
        .bottom(px(2.))
        .right(px(2.))
        .w(px(8.))
        .occlude()
        .flex()
        .justify_center()
        .cursor_pointer()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                let local_y = ev.position.y.as_f32() - bounds_top;
                let start_offset_y = if local_y >= thumb_top && local_y <= thumb_top + thumb_h {
                    offset_y
                } else {
                    let ratio = ((local_y - thumb_h * 0.5) / usable).clamp(0.0, 1.0);
                    let jumped_y = -ratio * max_scroll;
                    this.scroll_handle_for(target)
                        .set_offset(point(px(0.), px(jumped_y)));
                    jumped_y
                };
                this.dragging = Some(DragInteraction::Scrollbar {
                    target,
                    start_y: ev.position.y.as_f32(),
                    start_offset_y,
                    usable_track_h: usable,
                    max_scroll,
                });
                cx.notify();
            }),
        )
        .child(
            div()
                .relative()
                .w(px(5.))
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
