use gpui::{Context, ExternalPaths, FontWeight, SharedString, div, prelude::*, px};
use twinsub_core::TransformMode;

use crate::TwinSubApp;
use crate::model::{DragInteraction, ScrollbarTarget, ToastKind};
use crate::theme::ThemePalette;
use crate::ui_scrollbar::render_v_scrollbar;

impl TwinSubApp {
    pub(crate) fn render_left_panel(
        &self,
        pal: &ThemePalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let panel_bg = pal.bg_panel;
        let elev_bg = pal.bg_panel_elevated;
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
        let success = pal.success;
        let success_soft = pal.success_soft;
        let warning = pal.warning;
        let warning_soft = pal.warning_soft;
        let danger = pal.danger;
        let danger_soft = pal.danger_soft;
        let info = pal.info;
        let info_soft = pal.info_soft;
        let violet = pal.violet;
        let violet_soft = pal.violet_soft;

        let file_count = self.files.len();
        let active_id = self.active_file_id.clone();
        let active_file_snapshot = self.active_file().cloned();
        let adv_open = self.advanced_mode_open;
        let scanning = self.scanning;
        let scan_progress = self.scan_progress;
        let dragging_queue_sb = matches!(
            self.dragging,
            Some(DragInteraction::Scrollbar {
                target: ScrollbarTarget::Queue,
                ..
            })
        );
        let dragging_style_sb = matches!(
            self.dragging,
            Some(DragInteraction::Scrollbar {
                target: ScrollbarTarget::StyleScope,
                ..
            })
        );

        div()
            .id("left-panel-root")
            .w(px(236.))
            .flex_shrink_0()
            .h_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .bg(panel_bg)
            .border_r_1()
            .border_color(border)
            .on_drop(cx.listener(|this, paths: &ExternalPaths, window, cx| {
                this.handle_external_drop(paths.paths(), window, cx);
            }))
            // Header
            .child(
                div()
                    .flex_shrink_0()
                    .px(px(12.))
                    .py(px(8.))
                    .flex()
                    .items_center()
                    .justify_between()
                    .border_b_1()
                    .border_color(border)
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(text_sec)
                            .child(format!("字幕队列 ({file_count})")),
                    )
                    .child(
                        div()
                            .id("left-btn-add")
                            .px(px(6.))
                            .py(px(2.))
                            .rounded(px(4.))
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(accent)
                            .cursor_pointer()
                            .hover(move |s| s.bg(hover_bg))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.open_files_dialog(window, cx);
                            }))
                            .child("+ 添加"),
                    ),
            )
            // Quick tool buttons row
            .child(
                div()
                    .flex_shrink_0()
                    .px(px(8.))
                    .py(px(6.))
                    .flex()
                    .gap(px(4.))
                    .bg(elev_bg)
                    .border_b_1()
                    .border_color(border)
                    .child(
                        div()
                            .id("left-tool-folder")
                            .flex_1()
                            .h(px(24.))
                            .rounded(px(5.))
                            .bg(panel_bg)
                            .border_1()
                            .border_color(border)
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_xs()
                            .text_color(text_sec)
                            .cursor_pointer()
                            .hover(move |s| s.border_color(accent).text_color(text_pri))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.open_folder_dialog(window, cx);
                            }))
                            .child("文件夹"),
                    )
                    .child(
                        div()
                            .id("left-tool-mkv")
                            .flex_1()
                            .h(px(24.))
                            .rounded(px(5.))
                            .bg(panel_bg)
                            .border_1()
                            .border_color(border)
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_xs()
                            .text_color(text_sec)
                            .cursor_pointer()
                            .hover(move |s| s.border_color(accent).text_color(text_pri))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.show_toast(
                                    ToastKind::Info,
                                    "MKV 内封字幕抽取弹窗将在 Phase 3 接入",
                                    window,
                                    cx,
                                );
                            }))
                            .child("MKV"),
                    )
                    .child(
                        div()
                            .id("left-tool-merge")
                            .flex_1()
                            .h(px(24.))
                            .rounded(px(5.))
                            .bg(panel_bg)
                            .border_1()
                            .border_color(border)
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_xs()
                            .text_color(text_sec)
                            .cursor_pointer()
                            .hover(move |s| s.border_color(accent).text_color(text_pri))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.show_toast(
                                    ToastKind::Info,
                                    "双文件合轨向导弹窗将在 Phase 3 接入",
                                    window,
                                    cx,
                                );
                            }))
                            .child("合轨"),
                    ),
            )
            // Scanning banner
            .when(scanning, |el| {
                let p = scan_progress.unwrap_or_default();
                el.child(
                    div()
                        .flex_shrink_0()
                        .px(px(10.))
                        .py(px(5.))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(6.))
                        .bg(accent_soft)
                        .border_b_1()
                        .border_color(border)
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .text_xs()
                                .text_color(accent)
                                .child(format!("扫描中：{} 目录 · {} 文件", p.scanned_dirs, p.found_files)),
                        )
                        .child(
                            div()
                                .id("left-btn-cancel-scan")
                                .px(px(6.))
                                .py(px(1.))
                                .rounded(px(4.))
                                .text_xs()
                                .text_color(danger)
                                .cursor_pointer()
                                .hover(move |s| s.bg(danger_soft))
                                .on_click(cx.listener(|this, _, _, _| {
                                    this.app_state.scan_cancel.request_cancel();
                                }))
                                .child("停止"),
                        ),
                )
            })
            // Queue list (scrollable with custom draggable scrollbar)
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .child(
                        div()
                            .id("queue-scroll")
                            .size_full()
                            .overflow_y_scroll()
                            .track_scroll(&self.queue_scroll)
                            .child(
                                div()
                                    .w_full()
                                    .pl(px(8.))
                                    .pr(px(12.))
                                    .py(px(8.))
                                    .flex()
                                    .flex_col()
                                    .gap(px(4.))
                                    .children(self.files.iter().map(|file| {
                        let fid = file.id.clone();
                        let fid_del = file.id.clone();
                        let is_active = file.id == active_id;
                        let is_demo = file.is_demo;
                        let fmt = format!("{:?}", file.source_format).to_uppercase();
                        let meta_pill = if file.loaded {
                            format!("{fmt} · {}×{}", file.play_res.effective_x, file.play_res.effective_y)
                        } else {
                            fmt
                        };
                        let (status_text, status_fg, status_bg) = if file.load_error.is_some() {
                            ("失败".to_string(), danger, danger_soft)
                        } else if !file.loaded {
                            ("待加载".to_string(), text_muted, input_bg)
                        } else if file.needs_confirmation_count > 0 {
                            (
                                format!("{} 需确认", file.needs_confirmation_count),
                                warning,
                                warning_soft,
                            )
                        } else {
                            ("就绪".to_string(), success, success_soft)
                        };

                        div()
                            .id(SharedString::from(format!("qitem-{}", file.id)))
                            .flex_shrink_0()
                            .p(px(8.))
                            .rounded_lg()
                            .border_1()
                            .bg(if is_active { accent_soft } else { panel_bg })
                            .border_color(if is_active { accent_border } else { border })
                            .cursor_pointer()
                            .when(!is_active, move |el| el.hover(move |s| s.bg(elev_bg)))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.select_file(&fid, window, cx);
                            }))
                            .flex()
                            .flex_col()
                            .gap(px(5.))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap(px(4.))
                                    .child(
                                        div()
                                            .min_w_0()
                                            .flex_1()
                                            .truncate()
                                            .text_xs()
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(if is_active { text_pri } else { text_sec })
                                            .child(file.file_name.clone()),
                                    )
                                    .when(!is_demo, |el| {
                                        el.child(
                                            div()
                                                .id(SharedString::from(format!("qdel-{}", file.id)))
                                                .px(px(4.))
                                                .rounded(px(3.))
                                                .text_xs()
                                                .text_color(text_muted)
                                                .cursor_pointer()
                                                .hover(move |s| s.bg(danger_soft).text_color(danger))
                                                .on_click(cx.listener(move |this, _, window, cx| {
                                                    cx.stop_propagation();
                                                    this.remove_file(&fid_del, window, cx);
                                                }))
                                                .child("×"),
                                        )
                                    }),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .items_center()
                                    .gap(px(4.))
                                    .when(is_demo, |el| {
                                        el.child(
                                            div()
                                                .px(px(5.))
                                                .py(px(1.))
                                                .rounded(px(4.))
                                                .bg(info_soft)
                                                .text_xs()
                                                .text_color(info)
                                                .child("演示"),
                                        )
                                    })
                                    .when(!is_demo && file.origin_label.is_some(), |el| {
                                        el.child(
                                            div()
                                                .px(px(5.))
                                                .py(px(1.))
                                                .rounded(px(4.))
                                                .bg(violet_soft)
                                                .text_xs()
                                                .text_color(violet)
                                                .child(file.origin_label.clone().unwrap_or_default()),
                                        )
                                    })
                                    .child(
                                        div()
                                            .px(px(5.))
                                            .py(px(1.))
                                            .rounded(px(4.))
                                            .bg(input_bg)
                                            .text_xs()
                                            .text_color(text_muted)
                                            .child(meta_pill),
                                    )
                                    .child(
                                        div()
                                            .px(px(5.))
                                            .py(px(1.))
                                            .rounded(px(4.))
                                            .bg(status_bg)
                                            .text_xs()
                                            .text_color(status_fg)
                                            .child(status_text),
                                    ),
                            )
                    }))
                    // Dashed dropzone at bottom of queue
                    .child(
                        div()
                            .id("left-dropzone-cta")
                            .flex_shrink_0()
                            .mt(px(4.))
                            .py(px(14.))
                            .px(px(8.))
                            .rounded_lg()
                            .border_1()
                            .border_dashed()
                            .border_color(border_strong)
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_xs()
                            .text_color(text_muted)
                            .cursor_pointer()
                            .hover(move |s| s.border_color(accent).text_color(text_sec))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.open_files_dialog(window, cx);
                            }))
                            .child("拖入字幕 / 文件夹 / MKV"),
                                    ),
                            ),
                    )
                    .child(render_v_scrollbar(
                        ScrollbarTarget::Queue,
                        &self.queue_scroll,
                        dragging_queue_sb,
                        pal,
                        cx,
                    )),
            )
            // Smart Style Scope panel
            .when_some(active_file_snapshot.filter(|f| f.loaded), |el, file| {
                let protected_cnt = file.protected_count;
                let selected_styles = file.selected_styles.clone();
                let is_force = file.mode == TransformMode::Force;
                let style_recs = file.style_recommendations.clone();

                el.child(
                    div()
                        .flex_shrink_0()
                        .p(px(10.))
                        .bg(elev_bg)
                        .border_t_1()
                        .border_color(border)
                        .flex()
                        .flex_col()
                        .gap(px(8.))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(text_sec)
                                        .child("智能对白范围"),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(success)
                                        .child(format!("保护 {protected_cnt} 条")),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(4.))
                                .child(
                                    div()
                                        .id("scope-btn-rec")
                                        .px(px(7.))
                                        .py(px(2.))
                                        .rounded(px(4.))
                                        .bg(panel_bg)
                                        .border_1()
                                        .border_color(border)
                                        .text_xs()
                                        .text_color(text_pri)
                                        .cursor_pointer()
                                        .hover(move |s| s.border_color(accent))
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.apply_recommended_styles(window, cx);
                                        }))
                                        .child("推荐"),
                                )
                                .child(
                                    div()
                                        .id("scope-btn-all")
                                        .px(px(7.))
                                        .py(px(2.))
                                        .rounded(px(4.))
                                        .bg(panel_bg)
                                        .border_1()
                                        .border_color(border)
                                        .text_xs()
                                        .text_color(text_sec)
                                        .cursor_pointer()
                                        .hover(move |s| s.border_color(accent).text_color(text_pri))
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.select_all_styles(window, cx);
                                        }))
                                        .child("全选"),
                                )
                                .child(
                                    div()
                                        .id("scope-btn-clear")
                                        .px(px(7.))
                                        .py(px(2.))
                                        .rounded(px(4.))
                                        .bg(panel_bg)
                                        .border_1()
                                        .border_color(border)
                                        .text_xs()
                                        .text_color(text_sec)
                                        .cursor_pointer()
                                        .hover(move |s| s.border_color(accent).text_color(text_pri))
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.clear_selected_styles(window, cx);
                                        }))
                                        .child("清空"),
                                ),
                        )
                        .child({
                            let scope_h =
                                ((style_recs.len() as f32) * 26.0 + 4.0).clamp(32.0, 136.0);
                            div()
                                .relative()
                                .w_full()
                                .h(px(scope_h))
                                .child(
                                    div()
                                        .id("style-scope-scroll")
                                        .size_full()
                                        .overflow_y_scroll()
                                        .track_scroll(&self.style_scroll)
                                        .occlude()
                                        .child(
                                            div()
                                                .w_full()
                                                .pr(px(10.))
                                                .flex()
                                                .flex_col()
                                                .gap(px(2.))
                                                .children(style_recs.into_iter().enumerate().map(|(i, sr)| {
                                    let checked = selected_styles.iter().any(|s| s == &sr.style_name);
                                    let name_click = sr.style_name.clone();
                                    let excluded_badge = sr.exclude_reason.is_some();

                                    div()
                                        .id(SharedString::from(format!("style-rec-{i}")))
                                        .flex_shrink_0()
                                        .h(px(24.))
                                        .px(px(6.))
                                        .rounded(px(5.))
                                        .flex()
                                        .items_center()
                                        .gap(px(6.))
                                        .cursor_pointer()
                                        .hover(move |s| s.bg(hover_bg))
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            this.toggle_style_scope(&name_click, window, cx);
                                        }))
                                        .child(
                                            div()
                                                .w(px(14.))
                                                .h(px(14.))
                                                .flex_shrink_0()
                                                .rounded(px(3.))
                                                .border_1()
                                                .bg(if checked { accent } else { input_bg })
                                                .border_color(if checked { accent } else { border_strong })
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .text_xs()
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(pal.accent_fg)
                                                .child(if checked { "✓" } else { "" }),
                                        )
                                        .child(
                                            div()
                                                .min_w_0()
                                                .flex_1()
                                                .truncate()
                                                .text_xs()
                                                .text_color(text_pri)
                                                .child(sr.style_name),
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(text_muted)
                                                .child(format!("{}", sr.dialogue_count)),
                                        )
                                        .when(excluded_badge, |el| {
                                            el.child(
                                                div()
                                                    .px(px(4.))
                                                    .rounded(px(3.))
                                                    .bg(input_bg)
                                                    .text_xs()
                                                    .text_color(text_muted)
                                                    .child("跳过"),
                                            )
                                        })
                                                })),
                                        ),
                                )
                                .child(render_v_scrollbar(
                                    ScrollbarTarget::StyleScope,
                                    &self.style_scroll,
                                    dragging_style_sb,
                                    pal,
                                    cx,
                                ))
                        })
                        // Collapsible Advanced Conversion Mode
                        .child(
                            div()
                                .pt(px(6.))
                                .border_t_1()
                                .border_color(border)
                                .flex()
                                .flex_col()
                                .gap(px(6.))
                                .child(
                                    div()
                                        .id("left-adv-toggle")
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .cursor_pointer()
                                        .text_xs()
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(text_sec)
                                        .hover(move |s| s.text_color(text_pri))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.advanced_mode_open = !this.advanced_mode_open;
                                            cx.notify();
                                        }))
                                        .child("高级转换策略")
                                        .child(if adv_open { "▾" } else { "▸" }),
                                )
                                .when(adv_open, |el| {
                                    el.child(
                                        div()
                                            .id("left-force-mode-row")
                                            .p(px(8.))
                                            .rounded_md()
                                            .bg(input_bg)
                                            .flex()
                                            .items_start()
                                            .gap(px(7.))
                                            .cursor_pointer()
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.toggle_force_mode(window, cx);
                                            }))
                                            .child(
                                                div()
                                                    .mt(px(2.))
                                                    .w(px(14.))
                                                    .h(px(14.))
                                                    .flex_shrink_0()
                                                    .rounded(px(3.))
                                                    .border_1()
                                                    .bg(if is_force { accent } else { panel_bg })
                                                    .border_color(if is_force { accent } else { border_strong })
                                                    .flex()
                                                    .items_center()
                                                    .justify_center()
                                                    .text_xs()
                                                    .font_weight(FontWeight::BOLD)
                                                    .text_color(pal.accent_fg)
                                                    .child(if is_force { "✓" } else { "" }),
                                            )
                                            .child(
                                                div()
                                                    .flex()
                                                    .flex_col()
                                                    .gap(px(2.))
                                                    .child(
                                                        div()
                                                            .text_xs()
                                                            .font_weight(FontWeight::MEDIUM)
                                                            .text_color(text_pri)
                                                            .child("强制统一模式"),
                                                    )
                                                    .child(
                                                        div()
                                                            .text_xs()
                                                            .line_height(px(15.))
                                                            .text_color(text_muted)
                                                            .child("默认关闭：保留行内斜体/加粗强调。开启后全部统一为预设。"),
                                                    ),
                                            ),
                                    )
                                }),
                        ),
                )
            })
    }
}
