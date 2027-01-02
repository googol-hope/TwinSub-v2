use gpui::{Context, FontWeight, SharedString, Window, div, linear_color_stop, linear_gradient, prelude::*, px, rgb};

use crate::TwinSubApp;
use crate::model::{CompareMode, ToastKind};
use crate::theme::ThemePalette;

impl TwinSubApp {
    pub(crate) fn render_topbar(
        &self,
        pal: &ThemePalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let exportable_count = self.files.iter().filter(|f| !f.is_demo).count();
        let can_undo = self.undo_stack.can_undo();
        let can_redo = self.undo_stack.can_redo();
        let has_active = self.active_file().is_some();
        let exporting = self.exporting;
        let is_light = pal.is_light;

        let panel_bg = pal.bg_panel;
        let elev_bg = pal.bg_panel_elevated;
        let input_bg = pal.bg_input;
        let hover_bg = pal.bg_hover;
        let border = pal.border_subtle;
        let text_pri = pal.text_primary;
        let text_sec = pal.text_secondary;
        let accent = pal.accent;
        let accent_hover = pal.accent_hover;
        let accent_soft = pal.accent_soft;
        let accent_fg = pal.accent_fg;

        div()
            .h(px(46.))
            .flex_shrink_0()
            .px(px(14.))
            .flex()
            .items_center()
            .justify_between()
            .bg(panel_bg)
            .border_b_1()
            .border_color(border)
            // Left: brand + open
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(
                                div()
                                    .w(px(26.))
                                    .h(px(26.))
                                    .rounded_lg()
                                    .bg(linear_gradient(
                                        135.,
                                        linear_color_stop(rgb(0xFBBF24), 0.),
                                        linear_color_stop(rgb(0xF97316), 1.),
                                    ))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_xs()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(rgb(0x0B0E14))
                                    .child("TS"),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(5.))
                                    .child(
                                        div()
                                            .text_sm()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(text_pri)
                                            .child("TwinSub"),
                                    )
                                    .child(
                                        div()
                                            .px(px(5.))
                                            .py(px(1.))
                                            .rounded(px(4.))
                                            .bg(accent_soft)
                                            .text_xs()
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(accent)
                                            .child("v2"),
                                    ),
                            ),
                    )
                    .child(div().w(px(1.)).h(px(16.)).bg(border))
                    .child(
                        div()
                            .id("top-btn-open")
                            .h(px(28.))
                            .px(px(10.))
                            .rounded_md()
                            .bg(elev_bg)
                            .border_1()
                            .border_color(border)
                            .flex()
                            .items_center()
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(text_pri)
                            .cursor_pointer()
                            .hover(move |s| s.bg(hover_bg))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.open_files_dialog(window, cx);
                            }))
                            .child("打开字幕"),
                    ),
            )
            // Center: Before | Split | After segmented switch
            .child(
                div()
                    .flex()
                    .items_center()
                    .p(px(2.))
                    .rounded_lg()
                    .bg(input_bg)
                    .border_1()
                    .border_color(border)
                    .children([
                        (CompareMode::Before, "原字幕", "cmp-before"),
                        (CompareMode::Split, "分屏对比", "cmp-split"),
                        (CompareMode::After, "新样式", "cmp-after"),
                    ].into_iter().map(|(mode, label, id)| {
                        let active = self.compare_mode == mode;
                        div()
                            .id(SharedString::from(id))
                            .px(px(12.))
                            .py(px(4.))
                            .rounded_md()
                            .text_xs()
                            .font_weight(if active { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM })
                            .bg(if active { elev_bg } else { input_bg })
                            .text_color(if active { text_pri } else { text_sec })
                            .cursor_pointer()
                            .when(!active, move |el| el.hover(move |s| s.text_color(text_pri)))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.set_compare_mode(mode, window, cx);
                            }))
                            .child(label)
                    })),
            )
            // Right: Undo/Redo, Theme, Batch, Export
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(
                        div()
                            .id("top-btn-undo")
                            .h(px(28.))
                            .px(px(8.))
                            .rounded_md()
                            .flex()
                            .items_center()
                            .text_xs()
                            .text_color(if can_undo { text_sec } else { pal.text_muted })
                            .when(can_undo, move |el| {
                                el.cursor_pointer().hover(move |s| s.bg(hover_bg).text_color(text_pri))
                            })
                            .when(!can_undo, |el| el.opacity(0.4))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.perform_undo(window, cx);
                            }))
                            .child("撤销"),
                    )
                    .child(
                        div()
                            .id("top-btn-redo")
                            .h(px(28.))
                            .px(px(8.))
                            .rounded_md()
                            .flex()
                            .items_center()
                            .text_xs()
                            .text_color(if can_redo { text_sec } else { pal.text_muted })
                            .when(can_redo, move |el| {
                                el.cursor_pointer().hover(move |s| s.bg(hover_bg).text_color(text_pri))
                            })
                            .when(!can_redo, |el| el.opacity(0.4))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.perform_redo(window, cx);
                            }))
                            .child("重做"),
                    )
                    .child(
                        div()
                            .id("top-btn-theme")
                            .h(px(28.))
                            .px(px(8.))
                            .rounded_md()
                            .bg(elev_bg)
                            .border_1()
                            .border_color(border)
                            .flex()
                            .items_center()
                            .text_xs()
                            .text_color(text_sec)
                            .cursor_pointer()
                            .hover(move |s| s.bg(hover_bg).text_color(text_pri))
                            .on_click(cx.listener(|this, _, window: &mut Window, cx| {
                                this.toggle_theme(window, cx);
                            }))
                            .child(if is_light { "深色" } else { "浅色" }),
                    )
                    .when(exportable_count >= 2, |el| {
                        el.child(
                            div()
                                .id("top-btn-batch")
                                .h(px(28.))
                                .px(px(10.))
                                .rounded_md()
                                .bg(elev_bg)
                                .border_1()
                                .border_color(border)
                                .flex()
                                .items_center()
                                .text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(text_pri)
                                .cursor_pointer()
                                .hover(move |s| s.border_color(accent))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.show_toast(
                                        ToastKind::Info,
                                        "批量导出弹窗将在 Phase 3 接入，当前可先单文件导出",
                                        window,
                                        cx,
                                    );
                                }))
                                .child(format!("批量 ({exportable_count})")),
                        )
                    })
                    .child(
                        div()
                            .id("top-btn-export")
                            .h(px(28.))
                            .px(px(12.))
                            .rounded_md()
                            .bg(accent)
                            .flex()
                            .items_center()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(accent_fg)
                            .when(has_active && !exporting, move |el| {
                                el.cursor_pointer().hover(move |s| s.bg(accent_hover))
                            })
                            .when(!has_active || exporting, |el| el.opacity(0.5))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.export_single_dialog(window, cx);
                            }))
                            .child(if exporting { "导出中..." } else { "导出 ASS" }),
                    ),
            )
    }
}
