use std::rc::Rc;

use gpui::{
    Context, CursorStyle, ExternalPaths, FontWeight, MouseButton, MouseDownEvent, ObjectFit,
    SharedString, canvas, checkerboard, div, img, linear_color_stop, linear_gradient, point,
    prelude::*, px, rgb, rgba,
};

use crate::TwinSubApp;
use crate::model::{BackdropKind, CompareMode, DragInteraction, ReviewFilter, ScrollbarTarget};
use crate::theme::{ThemePalette, pick_fallback_font};
use crate::ui_scrollbar::render_v_scrollbar;

impl TwinSubApp {
    pub(crate) fn render_preview_stage(
        &self,
        pal: &ThemePalette,
        box_w: f32,
        box_h: f32,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let app_bg = pal.bg_app;
        let panel_bg = pal.bg_panel;
        let input_bg = pal.bg_input;
        let hover_bg = pal.bg_hover;
        let border = pal.border_subtle;
        let border_strong = pal.border_strong;
        let text_pri = pal.text_primary;
        let text_sec = pal.text_secondary;
        let text_muted = pal.text_muted;
        let accent = pal.accent;
        let accent_soft = pal.accent_soft;
        let accent_border = pal.accent_border;
        let info = pal.info;
        let info_soft = pal.info_soft;
        let success = pal.success;
        let danger = pal.danger;
        let danger_soft = pal.danger_soft;
        let warning = pal.warning;
        let warning_soft = pal.warning_soft;

        let active_file = self.active_file();
        let events = active_file.map(|f| f.events.as_slice()).unwrap_or(&[]);
        let current_idx = events
            .iter()
            .position(|e| e.id == self.active_event_id)
            .unwrap_or(0);
        let current_ev = events.get(current_idx);
        let needs_conf_cnt = active_file
            .map(|f| f.needs_confirmation_count)
            .unwrap_or(0);
        let excluded_events = active_file
            .map(|f| {
                f.events
                    .iter()
                    .filter(|e| e.excluded)
                    .map(|e| e.id)
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();

        let dragging_margin = matches!(self.dragging, Some(DragInteraction::MarginBottom { .. }));
        let zoom_focus = self.zoom_focus;
        let split_x = (box_w * (self.split_pct / 100.0)).clamp(8.0, (box_w - 8.0).max(8.0));
        let margin_pct =
            (self.preset.layout.margin_bottom / self.preset.reference_canvas.height.max(1) as f32)
                .clamp(0.0, 0.88);
        let margin_line_bottom = box_h * margin_pct;
        let render_ms = self.render_time_us as f64 / 1000.0;
        let stage_bounds_ref = Rc::clone(&self.stage_box_bounds);

        // Scaled subtitle overlay dimensions for zoom_focus (1.65x anchored toward bottom center)
        let (ov_w, ov_h, ov_left, ov_top) = if zoom_focus {
            let s = 1.65f32;
            (box_w * s, box_h * s, -box_w * 0.325, -box_h * 0.56)
        } else {
            (box_w, box_h, 0.0, 0.0)
        };

        let backdrop_layer = match self.backdrop {
            BackdropKind::Midnight => div().absolute().inset_0().bg(linear_gradient(
                180.,
                linear_color_stop(rgb(0x07111F), 0.),
                linear_color_stop(rgb(0x162944), 1.),
            )),
            BackdropKind::Snow => div().absolute().inset_0().bg(linear_gradient(
                160.,
                linear_color_stop(rgb(0xCFDCEB), 0.),
                linear_color_stop(rgb(0xF8FAFC), 1.),
            )),
            BackdropKind::Texture => div()
                .absolute()
                .inset_0()
                .bg(checkerboard(rgba(0x47556966), 28.)),
            BackdropKind::Cinema => div().absolute().inset_0().bg(rgb(0x050608)),
            BackdropKind::Custom => div().absolute().inset_0().bg(rgb(0x0B0E14)),
        };

        div()
            .id("center-stage-root")
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .bg(app_bg)
            .on_drop(cx.listener(|this, paths: &ExternalPaths, window, cx| {
                this.handle_external_drop(paths.paths(), window, cx);
            }))
            // Stage top toolbar (backdrops + zoom focus)
            .child(
                div()
                    .flex_shrink_0()
                    .px(px(14.))
                    .py(px(8.))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.))
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap(px(6.))
                            .children(BackdropKind::BUILTINS.into_iter().map(|b| {
                                let active = self.backdrop == b;
                                let swatch = match b {
                                    BackdropKind::Midnight => linear_gradient(
                                        135.,
                                        linear_color_stop(rgb(0x0F172A), 0.),
                                        linear_color_stop(rgb(0x1E3A5F), 1.),
                                    ),
                                    BackdropKind::Snow => linear_gradient(
                                        135.,
                                        linear_color_stop(rgb(0xCBD5E1), 0.),
                                        linear_color_stop(rgb(0xF8FAFC), 1.),
                                    ),
                                    BackdropKind::Texture => linear_gradient(
                                        135.,
                                        linear_color_stop(rgb(0x334155), 0.),
                                        linear_color_stop(rgb(0xD97706), 1.),
                                    ),
                                    _ => linear_gradient(
                                        135.,
                                        linear_color_stop(rgb(0x050608), 0.),
                                        linear_color_stop(rgb(0x181B22), 1.),
                                    ),
                                };
                                div()
                                    .id(SharedString::from(format!("bd-{}", b.as_pref_str())))
                                    .px(px(9.))
                                    .py(px(3.))
                                    .rounded_full()
                                    .border_1()
                                    .bg(if active { panel_bg } else { app_bg })
                                    .border_color(if active { accent } else { border })
                                    .flex()
                                    .items_center()
                                    .gap(px(5.))
                                    .text_xs()
                                    .text_color(if active { text_pri } else { text_sec })
                                    .cursor_pointer()
                                    .hover(move |s| s.border_color(accent))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.set_backdrop(b, cx);
                                    }))
                                    .child(
                                        div()
                                            .w(px(9.))
                                            .h(px(9.))
                                            .rounded_full()
                                            .border_1()
                                            .border_color(rgba(0xFFFFFF44))
                                            .bg(swatch),
                                    )
                                    .child(b.label())
                            }))
                            .child(
                                div()
                                    .id("bd-custom")
                                    .px(px(9.))
                                    .py(px(3.))
                                    .rounded_full()
                                    .border_1()
                                    .bg(if self.backdrop == BackdropKind::Custom {
                                        accent_soft
                                    } else {
                                        app_bg
                                    })
                                    .border_color(if self.backdrop == BackdropKind::Custom {
                                        accent
                                    } else {
                                        border
                                    })
                                    .text_xs()
                                    .text_color(if self.backdrop == BackdropKind::Custom {
                                        accent
                                    } else {
                                        text_sec
                                    })
                                    .cursor_pointer()
                                    .hover(move |s| s.border_color(accent))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.open_custom_backdrop_dialog(window, cx);
                                    }))
                                    .child("自定义底图"),
                            ),
                    )
                    .child(
                        div()
                            .id("stage-btn-zoom")
                            .px(px(10.))
                            .py(px(3.))
                            .rounded_md()
                            .border_1()
                            .bg(if zoom_focus { accent_soft } else { panel_bg })
                            .border_color(if zoom_focus { accent } else { border })
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(if zoom_focus { accent } else { text_sec })
                            .cursor_pointer()
                            .hover(move |s| s.border_color(accent))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.toggle_zoom_focus(window, cx);
                            }))
                            .child(if zoom_focus { "完整画布" } else { "聚焦描边" }),
                    ),
            )
            // Centered stage viewport
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .px(px(16.))
                    .pb(px(10.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        div()
                            .id("stage-box")
                            .relative()
                            .w(px(box_w))
                            .h(px(box_h))
                            .rounded_xl()
                            .overflow_hidden()
                            .border_1()
                            .border_color(border_strong)
                            .cursor(if dragging_margin {
                                CursorStyle::ResizeUpDown
                            } else {
                                CursorStyle::OpenHand
                            })
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                                    this.dragging = Some(DragInteraction::MarginBottom {
                                        start_y: ev.position.y.as_f32(),
                                        start_margin: this.preset.layout.margin_bottom,
                                        stage_height: box_h.max(1.0),
                                        start_preset: this.preset.clone(),
                                    });
                                    cx.notify();
                                }),
                            )
                            // Record exact bounds
                            .child(
                                canvas(
                                    move |bounds, _window, _cx| {
                                        *stage_bounds_ref.borrow_mut() = Some(bounds);
                                    },
                                    |_, _, _, _| {},
                                )
                                .absolute()
                                .inset_0(),
                            )
                            // Backdrop layer
                            .child(backdrop_layer)
                            .when_some(
                                if self.backdrop == BackdropKind::Custom {
                                    self.custom_backdrop_path.clone()
                                } else {
                                    None
                                },
                                |el, path| {
                                    el.child(
                                        img(path)
                                            .absolute()
                                            .inset_0()
                                            .size_full()
                                            .object_fit(ObjectFit::Cover),
                                    )
                                },
                            )
                            // Subtitle layers (After / Before / Split)
                            .when(self.compare_mode == CompareMode::After, |el| {
                                el.when_some(self.after_image.clone(), |el, image| {
                                    el.child(
                                        img(image)
                                            .absolute()
                                            .left(px(ov_left))
                                            .top(px(ov_top))
                                            .w(px(ov_w))
                                            .h(px(ov_h))
                                            .object_fit(ObjectFit::Fill),
                                    )
                                })
                            })
                            .when(self.compare_mode == CompareMode::Before, |el| {
                                el.when_some(self.before_image.clone(), |el, image| {
                                    el.child(
                                        img(image)
                                            .absolute()
                                            .left(px(ov_left))
                                            .top(px(ov_top))
                                            .w(px(ov_w))
                                            .h(px(ov_h))
                                            .object_fit(ObjectFit::Fill),
                                    )
                                })
                            })
                            .when(self.compare_mode == CompareMode::Split, |el| {
                                let right_w = (box_w - split_x).max(0.0);
                                el.child(
                                    // Left clipped: Before
                                    div()
                                        .absolute()
                                        .top_0()
                                        .left_0()
                                        .w(px(split_x))
                                        .h(px(box_h))
                                        .overflow_hidden()
                                        .when_some(self.before_image.clone(), |el, image| {
                                            el.child(
                                                img(image)
                                                    .absolute()
                                                    .left(px(ov_left))
                                                    .top(px(ov_top))
                                                    .w(px(ov_w))
                                                    .h(px(ov_h))
                                                    .object_fit(ObjectFit::Fill),
                                            )
                                        }),
                                )
                                .child(
                                    // Right clipped: After
                                    div()
                                        .absolute()
                                        .top_0()
                                        .left(px(split_x))
                                        .w(px(right_w))
                                        .h(px(box_h))
                                        .overflow_hidden()
                                        .when_some(self.after_image.clone(), |el, image| {
                                            el.child(
                                                img(image)
                                                    .absolute()
                                                    .left(px(ov_left - split_x))
                                                    .top(px(ov_top))
                                                    .w(px(ov_w))
                                                    .h(px(ov_h))
                                                    .object_fit(ObjectFit::Fill),
                                            )
                                        }),
                                )
                                // Corner labels
                                .child(
                                    div()
                                        .absolute()
                                        .top(px(10.))
                                        .left(px(10.))
                                        .px(px(6.))
                                        .py(px(2.))
                                        .rounded(px(4.))
                                        .bg(rgba(0x000000CC))
                                        .text_xs()
                                        .text_color(rgb(0xFFFFFF))
                                        .child("原字幕"),
                                )
                                .child(
                                    div()
                                        .absolute()
                                        .top(px(10.))
                                        .right(px(10.))
                                        .px(px(6.))
                                        .py(px(2.))
                                        .rounded(px(4.))
                                        .bg(accent)
                                        .text_xs()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(pal.accent_fg)
                                        .child("新样式"),
                                )
                                // Draggable split handle
                                .child(
                                    div()
                                        .id("split-drag-handle")
                                        .absolute()
                                        .top_0()
                                        .bottom_0()
                                        .left(px(split_x - 8.))
                                        .w(px(16.))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .cursor(CursorStyle::ResizeLeftRight)
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(|this, _, _, cx| {
                                                cx.stop_propagation();
                                                this.dragging = Some(DragInteraction::SplitHandle);
                                                cx.notify();
                                            }),
                                        )
                                        .child(
                                            div()
                                                .w(px(2.))
                                                .h_full()
                                                .bg(accent),
                                        )
                                        .child(
                                            div()
                                                .absolute()
                                                .w(px(24.))
                                                .h(px(24.))
                                                .rounded_full()
                                                .bg(accent)
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .text_xs()
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(rgb(0x0B0E14))
                                                .child("⇄"),
                                        ),
                                )
                            })
                            // Margin dashed guide ruler while dragging vertically
                            .when(dragging_margin, |el| {
                                el.child(
                                    div()
                                        .absolute()
                                        .left_0()
                                        .right_0()
                                        .bottom(px(margin_line_bottom))
                                        .border_t_1()
                                        .border_dashed()
                                        .border_color(accent)
                                        .child(
                                            div()
                                                .absolute()
                                                .right(px(10.))
                                                .top(px(-20.))
                                                .px(px(6.))
                                                .py(px(1.))
                                                .rounded(px(4.))
                                                .bg(accent)
                                                .text_xs()
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(rgb(0x0B0E14))
                                                .child(format!(
                                                    "marginBottom: {:.0}px",
                                                    self.preset.layout.margin_bottom
                                                )),
                                        ),
                                )
                            })
                            // Loading placeholder
                            .when(
                                self.after_image.is_none() && self.before_image.is_none(),
                                |el| {
                                    el.child(
                                        div()
                                            .absolute()
                                            .inset_0()
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .text_xs()
                                            .text_color(rgb(0x94A3B8))
                                            .child("正在渲染 libass 预览帧..."),
                                    )
                                },
                            )
                            // Missing font non-blocking toast (top-right inside stage)
                            .when(!self.missing_fonts.is_empty(), |el| {
                                let mf_list = self.missing_fonts.clone();
                                let mf_cnt = mf_list.len();
                                let mf_text = mf_list.join("、");
                                let sys_fonts = self.system_fonts.clone();
                                el.child(
                                    div()
                                        .id("missing-font-toast")
                                        .absolute()
                                        .top(px(10.))
                                        .right(px(10.))
                                        .max_w(px(280.))
                                        .p(px(10.))
                                        .rounded_lg()
                                        .occlude()
                                        .bg(rgba(0x13161DF0))
                                        .border_1()
                                        .border_color(rgba(0xF59E0B77))
                                        .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                            cx.stop_propagation();
                                        })
                                        .flex()
                                        .flex_col()
                                        .gap(px(6.))
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .justify_between()
                                                .gap(px(8.))
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .font_weight(FontWeight::SEMIBOLD)
                                                        .text_color(rgb(0xFCD34D))
                                                        .child(format!("检测到缺失字体 ({mf_cnt})")),
                                                )
                                                .child(
                                                    div()
                                                        .id("mf-dismiss-x")
                                                        .px(px(3.))
                                                        .text_xs()
                                                        .text_color(rgb(0xCBD5E1))
                                                        .cursor_pointer()
                                                        .on_click(cx.listener(|this, _, _, cx| {
                                                            this.dismiss_missing_fonts(cx);
                                                        }))
                                                        .child("×"),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(rgb(0xCBD5E1))
                                                .child(mf_text),
                                        )
                                        .child(
                                            div()
                                                .flex()
                                                .flex_wrap()
                                                .gap(px(5.))
                                                .child(
                                                    div()
                                                        .id("mf-btn-override")
                                                        .px(px(7.))
                                                        .py(px(3.))
                                                        .rounded(px(4.))
                                                        .bg(rgb(0xF59E0B))
                                                        .text_xs()
                                                        .font_weight(FontWeight::SEMIBOLD)
                                                        .text_color(rgb(0x0B0E14))
                                                        .cursor_pointer()
                                                        .on_click(cx.listener(move |this, _, window, cx| {
                                                            for m in &mf_list {
                                                                let rep = pick_fallback_font(m, &sys_fonts);
                                                                this.font_overrides.insert(m.clone(), rep);
                                                            }
                                                            this.dismissed_missing_key.clear();
                                                            this.missing_fonts.clear();
                                                            this.show_toast(
                                                                crate::model::ToastKind::Info,
                                                                "已临时替换预览（导出仍保留原字体名）",
                                                                window,
                                                                cx,
                                                            );
                                                            this.request_render(window, cx);
                                                        }))
                                                        .child("临时替换预览"),
                                                )
                                                .child(
                                                    div()
                                                        .id("mf-btn-keep")
                                                        .px(px(7.))
                                                        .py(px(3.))
                                                        .rounded(px(4.))
                                                        .border_1()
                                                        .border_color(rgba(0xFFFFFF2E))
                                                        .text_xs()
                                                        .text_color(rgb(0xE2E8F0))
                                                        .cursor_pointer()
                                                        .on_click(cx.listener(|this, _, _, cx| {
                                                            this.dismiss_missing_fonts(cx);
                                                        }))
                                                        .child("保留原名导出"),
                                                )
                                                .child(
                                                    div()
                                                        .id("mf-btn-refresh")
                                                        .px(px(7.))
                                                        .py(px(3.))
                                                        .rounded(px(4.))
                                                        .border_1()
                                                        .border_color(rgba(0xFFFFFF2E))
                                                        .text_xs()
                                                        .text_color(rgb(0xE2E8F0))
                                                        .cursor_pointer()
                                                        .on_click(cx.listener(|this, _, window, cx| {
                                                            this.refresh_fonts(window, cx);
                                                        }))
                                                        .child("刷新字体"),
                                                ),
                                        ),
                                )
                            })
                            // Crash recovery / error banner
                            .when_some(self.crash_notice.clone(), |el, notice| {
                                el.child(
                                    div()
                                        .absolute()
                                        .top(px(10.))
                                        .left(px(10.))
                                        .max_w(px(300.))
                                        .px(px(10.))
                                        .py(px(6.))
                                        .rounded_lg()
                                        .bg(rgba(0x0F172AE8))
                                        .border_1()
                                        .border_color(rgba(0x38BDF866))
                                        .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                            cx.stop_propagation();
                                        })
                                        .text_xs()
                                        .text_color(rgb(0xBAE6FD))
                                        .child(notice),
                                )
                            }),
                    ),
            )
            // Bottom transport strip
            .child(
                div()
                    .h(px(40.))
                    .flex_shrink_0()
                    .px(px(14.))
                    .flex()
                    .items_center()
                    .justify_between()
                    .bg(panel_bg)
                    .border_t_1()
                    .border_color(border)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(
                                div()
                                    .id("stage-btn-prev")
                                    .w(px(26.))
                                    .h(px(24.))
                                    .rounded(px(5.))
                                    .border_1()
                                    .border_color(border)
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_xs()
                                    .text_color(text_sec)
                                    .when(current_idx > 0, move |el| {
                                        el.cursor_pointer().hover(move |s| s.bg(hover_bg).text_color(text_pri))
                                    })
                                    .when(current_idx == 0, |el| el.opacity(0.35))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.step_event(-1, window, cx);
                                    }))
                                    .child("‹"),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(text_sec)
                                    .child(match current_ev {
                                        Some(ev) => format!(
                                            "#{} · {} → {}",
                                            ev.id, ev.start_str, ev.end_str
                                        ),
                                        None => "未选择条目".to_string(),
                                    }),
                            )
                            .child(
                                div()
                                    .id("stage-btn-next")
                                    .w(px(26.))
                                    .h(px(24.))
                                    .rounded(px(5.))
                                    .border_1()
                                    .border_color(border)
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_xs()
                                    .text_color(text_sec)
                                    .when(current_idx + 1 < events.len(), move |el| {
                                        el.cursor_pointer().hover(move |s| s.bg(hover_bg).text_color(text_pri))
                                    })
                                    .when(current_idx + 1 >= events.len(), |el| el.opacity(0.35))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.step_event(1, window, cx);
                                    }))
                                    .child("›"),
                            )
                            .when(self.active_overlap_count > 1, |el| {
                                el.child(
                                    div()
                                        .px(px(6.))
                                        .py(px(1.))
                                        .rounded(px(4.))
                                        .bg(info_soft)
                                        .text_xs()
                                        .text_color(info)
                                        .child(format!("同轴重叠 {} 条", self.active_overlap_count)),
                                )
                            }),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .when(self.render_time_us > 0, |el| {
                                el.child(
                                    div()
                                        .px(px(7.))
                                        .py(px(2.))
                                        .rounded(px(4.))
                                        .bg(input_bg)
                                        .text_xs()
                                        .text_color(text_muted)
                                        .child(format!(
                                            "{render_ms:.2} ms · {}×{} · {} B",
                                            self.render_w, self.render_h, self.micro_ass_bytes
                                        )),
                                )
                            })
                            .child(
                                div()
                                    .id("stage-btn-review")
                                    .px(px(9.))
                                    .py(px(3.))
                                    .rounded_md()
                                    .border_1()
                                    .bg(if needs_conf_cnt > 0 { warning_soft } else { input_bg })
                                    .border_color(if needs_conf_cnt > 0 {
                                        accent_border
                                    } else {
                                        border
                                    })
                                    .text_xs()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(if needs_conf_cnt > 0 { warning } else { text_sec })
                                    .cursor_pointer()
                                    .hover(move |s| s.border_color(accent))
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.review_open = !this.review_open;
                                        if this.review_open {
                                            this.review_filter = if needs_conf_cnt > 0 {
                                                ReviewFilter::NeedsConfirmation
                                            } else {
                                                ReviewFilter::All
                                            };
                                            this.review_scroll.set_offset(point(px(0.), px(0.)));
                                            this.schedule_next_frame_notify(window, cx);
                                        }
                                        cx.notify();
                                    }))
                                    .child(if needs_conf_cnt > 0 {
                                        format!("{needs_conf_cnt} 条需确认")
                                    } else {
                                        "核查列表".to_string()
                                    }),
                            ),
                    ),
            )
            // Slide-over ReviewDrawer
            .when(self.review_open, |el| {
                let q = self.review_query.trim().to_ascii_lowercase();
                let filter = self.review_filter;
                let filtered: Vec<_> = events
                    .iter()
                    .filter(|ev| {
                        let is_excl = excluded_events.contains(&ev.id);
                        match filter {
                            ReviewFilter::NeedsConfirmation if ev.status != "needs_confirmation" => {
                                return false;
                            }
                            ReviewFilter::Protected if ev.status != "protected" => return false,
                            ReviewFilter::Excluded if !is_excl => return false,
                            _ => {}
                        }
                        if !q.is_empty()
                            && !ev.visible_text.to_ascii_lowercase().contains(&q)
                            && !ev.style_name.to_ascii_lowercase().contains(&q)
                        {
                            return false;
                        }
                        true
                    })
                    .cloned()
                    .collect();

                let dragging_review_sb = matches!(
                    self.dragging,
                    Some(DragInteraction::Scrollbar {
                        target: ScrollbarTarget::ReviewRows,
                        ..
                    })
                );

                el.child(
                    div()
                        .id("review-drawer")
                        .absolute()
                        .left_0()
                        .right_0()
                        .bottom_0()
                        .h(px(270.))
                        .occlude()
                        .flex()
                        .flex_col()
                        .bg(panel_bg)
                        .border_t_1()
                        .border_color(border_strong)
                        // Header
                        .child(
                            div()
                                .flex_shrink_0()
                                .px(px(12.))
                                .py(px(7.))
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(8.))
                                .border_b_1()
                                .border_color(border)
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(8.))
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(text_pri)
                                                .child("条目核查"),
                                        )
                                        .children([
                                            (ReviewFilter::NeedsConfirmation, "需确认", "rf-conf"),
                                            (ReviewFilter::Protected, "已保护", "rf-prot"),
                                            (ReviewFilter::Excluded, "已排除", "rf-excl"),
                                            (ReviewFilter::All, "全部", "rf-all"),
                                        ].into_iter().map(|(fk, label, id)| {
                                            let active = self.review_filter == fk;
                                            div()
                                                .id(SharedString::from(id))
                                                .px(px(7.))
                                                .py(px(2.))
                                                .rounded(px(4.))
                                                .text_xs()
                                                .bg(if active { accent_soft } else { panel_bg })
                                                .text_color(if active { accent } else { text_sec })
                                                .cursor_pointer()
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.review_filter = fk;
                                                    this.review_scroll
                                                        .set_offset(point(px(0.), px(0.)));
                                                    cx.notify();
                                                }))
                                                .child(label)
                                        })),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(8.))
                                        .child(div().w(px(150.)).child(self.review_search_input.clone()))
                                        .child(
                                            div()
                                                .id("review-btn-close")
                                                .px(px(6.))
                                                .py(px(2.))
                                                .rounded(px(4.))
                                                .text_xs()
                                                .text_color(text_sec)
                                                .cursor_pointer()
                                                .hover(move |s| s.bg(hover_bg).text_color(text_pri))
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    this.review_open = false;
                                                    window.focus(&this.focus_handle, cx);
                                                    cx.notify();
                                                }))
                                                .child("×"),
                                        ),
                                ),
                        )
                        // Rows (scrollable with custom draggable scrollbar)
                        .child(
                            div()
                                .relative()
                                .flex_1()
                                .min_h_0()
                                .w_full()
                                .child(
                                    div()
                                        .id("review-rows-scroll")
                                        .size_full()
                                        .overflow_y_scroll()
                                        .track_scroll(&self.review_scroll)
                                        .occlude()
                                        .child(
                                            div()
                                                .w_full()
                                                .pr(px(10.))
                                                .flex()
                                                .flex_col()
                                                .when(filtered.is_empty(), |el| {
                                    el.child(
                                        div()
                                            .flex_shrink_0()
                                            .py(px(28.))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .text_xs()
                                            .text_color(text_muted)
                                            .child("当前筛选下没有条目"),
                                    )
                                })
                                .children(filtered.into_iter().map(|ev| {
                                    let ev_id = ev.id;
                                    let is_active = ev_id == self.active_event_id;
                                    let is_excl = ev.excluded;
                                    let ov = ev.order_override;
                                    let is_prot = ev.status == "protected";
                                    let is_conf = ev.status == "needs_confirmation";
                                    let text_line = ev.visible_text.replace('\n', " / ");

                                    div()
                                        .id(SharedString::from(format!("rev-row-{ev_id}")))
                                        .flex_shrink_0()
                                        .px(px(12.))
                                        .py(px(6.))
                                        .border_b_1()
                                        .border_color(border)
                                        .bg(if is_active { accent_soft } else { panel_bg })
                                        .flex()
                                        .items_center()
                                        .gap(px(8.))
                                        .cursor_pointer()
                                        .when(!is_active, move |el| el.hover(move |s| s.bg(hover_bg)))
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            this.active_event_id = ev_id;
                                            this.request_render(window, cx);
                                        }))
                                        .child(
                                            div()
                                                .w(px(34.))
                                                .flex_shrink_0()
                                                .text_xs()
                                                .text_color(text_muted)
                                                .child(format!("#{ev_id}")),
                                        )
                                        .child(
                                            div()
                                                .w(px(74.))
                                                .flex_shrink_0()
                                                .text_xs()
                                                .text_color(text_sec)
                                                .child(ev.start_str),
                                        )
                                        .child(
                                            div()
                                                .min_w_0()
                                                .flex_1()
                                                .flex()
                                                .flex_col()
                                                .gap(px(2.))
                                                .child(
                                                    div()
                                                        .truncate()
                                                        .text_xs()
                                                        .text_color(if is_excl { text_muted } else { text_pri })
                                                        .when(is_excl, |el| el.line_through())
                                                        .child(text_line),
                                                )
                                                .child(
                                                    div()
                                                        .flex()
                                                        .items_center()
                                                        .gap(px(6.))
                                                        .text_xs()
                                                        .text_color(text_muted)
                                                        .child(ev.style_name)
                                                        .when(is_conf, |el| {
                                                            el.child(div().text_color(warning).child("语种需确认"))
                                                        })
                                                        .when(is_prot, |el| {
                                                            el.child(div().text_color(success).child("特效已保护"))
                                                        }),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .flex()
                                                .flex_shrink_0()
                                                .items_center()
                                                .gap(px(4.))
                                                .when(!is_prot, |el| {
                                                    let ov_label = match ov {
                                                        Some(true) => "中上",
                                                        Some(false) => "英上",
                                                        None => "默认",
                                                    };
                                                    el.child(
                                                        div()
                                                            .id(SharedString::from(format!("rev-ov-{ev_id}")))
                                                            .px(px(7.))
                                                            .py(px(2.))
                                                            .rounded(px(4.))
                                                            .border_1()
                                                            .bg(if ov.is_some() { accent_soft } else { input_bg })
                                                            .border_color(if ov.is_some() { accent_border } else { border })
                                                            .text_xs()
                                                            .text_color(if ov.is_some() { accent } else { text_sec })
                                                            .cursor_pointer()
                                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                                cx.stop_propagation();
                                                                this.cycle_event_order_override(ev_id, window, cx);
                                                            }))
                                                            .child(ov_label),
                                                    )
                                                })
                                                .child(
                                                    div()
                                                        .id(SharedString::from(format!("rev-ex-{ev_id}")))
                                                        .px(px(7.))
                                                        .py(px(2.))
                                                        .rounded(px(4.))
                                                        .border_1()
                                                        .bg(if is_excl { danger_soft } else { input_bg })
                                                        .border_color(if is_excl { danger } else { border })
                                                        .text_xs()
                                                        .text_color(if is_excl { danger } else { text_sec })
                                                        .cursor_pointer()
                                                        .on_click(cx.listener(move |this, _, window, cx| {
                                                            cx.stop_propagation();
                                                            this.toggle_event_excluded(ev_id, window, cx);
                                                        }))
                                                        .child(if is_excl { "已排除" } else { "排除" }),
                                                ),
                                        )
                                })),
                                        ),
                                )
                                .child(render_v_scrollbar(
                                    ScrollbarTarget::ReviewRows,
                                    &self.review_scroll,
                                    dragging_review_sb,
                                    pal,
                                    cx,
                                )),
                        ),
                )
            })
    }
}
