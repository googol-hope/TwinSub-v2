use std::rc::Rc;

use gpui::{
    AnyElement, Context, FontWeight, MouseButton, MouseDownEvent, ObjectFit, SharedString, canvas,
    div, img, linear_color_stop, linear_gradient, point, prelude::*, px, relative, rgb, rgba,
};
use twinsub_core::{OutputMode, PresetV2};

use crate::TwinSubApp;
use crate::model::{
    ColorTarget, DragInteraction, InspectorTab, ScrollbarTarget, SliderId, ToastKind,
};
use crate::theme::{
    CINEMA_COLOR_SWATCHES, ThemePalette, hex_to_rgb, hex_with_opacity, is_dark_hex,
    is_likely_cjk_font, parse_hex_rgb, rgb_to_hsv,
};
use crate::ui_scrollbar::render_v_scrollbar;

impl TwinSubApp {
    pub(crate) fn render_right_panel(
        &self,
        pal: &ThemePalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let panel_bg = pal.bg_panel;
        let elev_bg = pal.bg_panel_elevated;
        let input_bg = pal.bg_input;
        let hover_bg = pal.bg_hover;
        let border = pal.border_subtle;
        let text_pri = pal.text_primary;
        let text_sec = pal.text_secondary;
        let text_muted = pal.text_muted;
        let accent = pal.accent;
        let accent_fg = pal.accent_fg;

        let active_preset = self.preset.clone();
        let tab = self.inspector_tab;
        let adv_layout = self.advanced_layout_open;
        let builtin_presets = self.builtin_presets.clone();
        let user_presets = self.user_presets.clone();
        let user_preset_count = user_presets.len();

        let mut builtin_cards = Vec::with_capacity(builtin_presets.len());
        for (i, p) in builtin_presets.iter().enumerate() {
            let selected = p.id == active_preset.id;
            builtin_cards.push(render_preset_card(
                format!("bp-{i}"),
                p,
                selected,
                None,
                pal,
                p.clone(),
                cx,
            ));
        }

        let mut user_cards = Vec::with_capacity(user_presets.len());
        for (i, entry) in user_presets.into_iter().enumerate() {
            let selected = entry.preset.id == active_preset.id
                && entry.preset.name == active_preset.name;
            let p_click = entry.preset.clone();
            user_cards.push(render_preset_card(
                format!("up-{i}"),
                &entry.preset,
                selected,
                Some(entry.storage_id),
                pal,
                p_click,
                cx,
            ));
        }

        let dragging_right_sb = matches!(
            self.dragging,
            Some(DragInteraction::Scrollbar {
                target: ScrollbarTarget::RightPanel,
                ..
            })
        );

        let mut builtin_rows: Vec<AnyElement> = Vec::new();
        let mut iter_b = builtin_cards.into_iter();
        while let Some(first) = iter_b.next() {
            let mut row = div().w_full().flex().gap(px(6.)).child(first);
            if let Some(second) = iter_b.next() {
                row = row.child(second);
            } else {
                row = row.child(div().flex_1().min_w_0());
            }
            builtin_rows.push(row.into_any_element());
        }

        let mut user_rows: Vec<AnyElement> = Vec::new();
        let mut iter_u = user_cards.into_iter();
        while let Some(first) = iter_u.next() {
            let mut row = div().w_full().flex().gap(px(6.)).child(first);
            if let Some(second) = iter_u.next() {
                row = row.child(second);
            } else {
                row = row.child(div().flex_1().min_w_0());
            }
            user_rows.push(row.into_any_element());
        }

        div()
            .w(px(300.))
            .flex_shrink_0()
            .h_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .bg(panel_bg)
            .border_l_1()
            .border_color(border)
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .child(
                        div()
                            .id("right-panel-scroll")
                            .size_full()
                            .overflow_y_scroll()
                            .track_scroll(&self.right_scroll)
                            .child(
                                div()
                                    .w_full()
                                    .pl(px(12.))
                                    .pr(px(14.))
                                    .py(px(12.))
                                    .flex()
                                    .flex_col()
                                    .gap(px(12.))
                    // Preset gallery header + action buttons
                    .child(
                        div()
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
                                            .child("影院级预设"),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(4.))
                                            .child(
                                                div()
                                                    .id("preset-act-ref")
                                                    .px(px(5.))
                                                    .py(px(2.))
                                                    .rounded(px(4.))
                                                    .text_xs()
                                                    .text_color(accent)
                                                    .cursor_pointer()
                                                    .hover(move |s| s.bg(hover_bg))
                                                    .on_click(cx.listener(|this, _, window, cx| {
                                                        this.show_toast(
                                                            ToastKind::Info,
                                                            "参考 ASS 样式吸取弹窗将在 Phase 3 接入",
                                                            window,
                                                            cx,
                                                        );
                                                    }))
                                                    .child("吸取"),
                                            )
                                            .child(
                                                div()
                                                    .id("preset-act-save")
                                                    .px(px(5.))
                                                    .py(px(2.))
                                                    .rounded(px(4.))
                                                    .text_xs()
                                                    .text_color(text_sec)
                                                    .cursor_pointer()
                                                    .hover(move |s| s.bg(hover_bg).text_color(text_pri))
                                                    .on_click(cx.listener(|this, _, window, cx| {
                                                        this.save_preset_open = !this.save_preset_open;
                                                        this.import_preset_open = false;
                                                        if this.save_preset_open {
                                                            let name = this.preset.name.clone();
                                                            this.save_preset_input.update(cx, |inp, cx| {
                                                                inp.set_content(name, cx);
                                                                inp.focus(window, cx);
                                                            });
                                                        }
                                                        cx.notify();
                                                    }))
                                                    .child("保存"),
                                            )
                                            .child(
                                                div()
                                                    .id("preset-act-import")
                                                    .px(px(5.))
                                                    .py(px(2.))
                                                    .rounded(px(4.))
                                                    .text_xs()
                                                    .text_color(text_sec)
                                                    .cursor_pointer()
                                                    .hover(move |s| s.bg(hover_bg).text_color(text_pri))
                                                    .on_click(cx.listener(|this, _, window, cx| {
                                                        this.import_preset_open = !this.import_preset_open;
                                                        this.save_preset_open = false;
                                                        if this.import_preset_open {
                                                            this.import_preset_input.update(cx, |inp, cx| {
                                                                inp.focus(window, cx);
                                                            });
                                                        }
                                                        cx.notify();
                                                    }))
                                                    .child("导入"),
                                            )
                                            .child(
                                                div()
                                                    .id("preset-act-share")
                                                    .px(px(5.))
                                                    .py(px(2.))
                                                    .rounded(px(4.))
                                                    .text_xs()
                                                    .text_color(text_sec)
                                                    .cursor_pointer()
                                                    .hover(move |s| s.bg(hover_bg).text_color(text_pri))
                                                    .on_click(cx.listener(|this, _, window, cx| {
                                                        this.copy_share_code(window, cx);
                                                    }))
                                                    .child("分享"),
                                            ),
                                    ),
                            )
                            // Save user preset inline bar
                            .when(self.save_preset_open, |el| {
                                el.child(
                                    div()
                                        .p(px(6.))
                                        .rounded_md()
                                        .bg(elev_bg)
                                        .border_1()
                                        .border_color(border)
                                        .flex()
                                        .items_center()
                                        .gap(px(6.))
                                        .child(div().flex_1().min_w_0().child(self.save_preset_input.clone()))
                                        .child(
                                            div()
                                                .id("save-preset-confirm")
                                                .px(px(8.))
                                                .py(px(4.))
                                                .rounded(px(4.))
                                                .bg(accent)
                                                .text_xs()
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(accent_fg)
                                                .cursor_pointer()
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    let name = this.save_preset_input.read(cx).content().to_string();
                                                    this.save_user_preset(name, window, cx);
                                                }))
                                                .child("确定"),
                                        ),
                                )
                            })
                            // Import preset inline box
                            .when(self.import_preset_open, |el| {
                                el.child(
                                    div()
                                        .p(px(8.))
                                        .rounded_md()
                                        .bg(elev_bg)
                                        .border_1()
                                        .border_color(border)
                                        .flex()
                                        .flex_col()
                                        .gap(px(6.))
                                        .child(self.import_preset_input.clone())
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .justify_between()
                                                .child(
                                                    div()
                                                        .id("imp-preset-file")
                                                        .px(px(7.))
                                                        .py(px(3.))
                                                        .rounded(px(4.))
                                                        .border_1()
                                                        .border_color(border)
                                                        .text_xs()
                                                        .text_color(text_sec)
                                                        .cursor_pointer()
                                                        .hover(move |s| s.border_color(accent).text_color(text_pri))
                                                        .on_click(cx.listener(|this, _, window, cx| {
                                                            this.import_preset_file_dialog(window, cx);
                                                        }))
                                                        .child("选 JSON 文件"),
                                                )
                                                .child(
                                                    div()
                                                        .id("imp-preset-submit")
                                                        .px(px(9.))
                                                        .py(px(3.))
                                                        .rounded(px(4.))
                                                        .bg(accent)
                                                        .text_xs()
                                                        .font_weight(FontWeight::SEMIBOLD)
                                                        .text_color(accent_fg)
                                                        .cursor_pointer()
                                                        .on_click(cx.listener(|this, _, window, cx| {
                                                            let text = this.import_preset_input.read(cx).content().to_string();
                                                            this.import_preset_from_text(&text, window, cx);
                                                        }))
                                                        .child("导入并应用"),
                                                ),
                                        ),
                                )
                            })
                            // Builtin 8-card gallery (responsive 2 columns)
                            .child(
                                div()
                                    .w_full()
                                    .flex()
                                    .flex_col()
                                    .gap(px(6.))
                                    .children(builtin_rows),
                            )
                            // User presets gallery
                            .when(user_preset_count > 0, |el| {
                                el.child(
                                    div()
                                        .pt(px(4.))
                                        .flex()
                                        .flex_col()
                                        .gap(px(6.))
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(text_muted)
                                                .child(format!("我的预设 ({user_preset_count})")),
                                        )
                                        .child(
                                            div()
                                                .w_full()
                                                .flex()
                                                .flex_col()
                                                .gap(px(6.))
                                                .children(user_rows),
                                        ),
                                )
                            }),
                    )
                    .child(div().h(px(1.)).bg(border))
                    // Inspector segmented tabs: 中文 | 英文 | 布局
                    .child(
                        div()
                            .flex()
                            .p(px(2.))
                            .rounded_lg()
                            .bg(input_bg)
                            .border_1()
                            .border_color(border)
                            .children([
                                (InspectorTab::Chinese, "中文", "tab-zh"),
                                (InspectorTab::English, "英文", "tab-en"),
                                (InspectorTab::Layout, "布局", "tab-layout"),
                            ].into_iter().map(|(t, label, id)| {
                                let active = tab == t;
                                div()
                                    .id(SharedString::from(id))
                                    .flex_1()
                                    .py(px(4.))
                                    .rounded_md()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_xs()
                                    .font_weight(FontWeight::MEDIUM)
                                    .bg(if active { elev_bg } else { input_bg })
                                    .text_color(if active { accent } else { text_sec })
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.inspector_tab = t;
                                        this.font_picker_open = false;
                                        this.close_color_picker(window);
                                        this.editing_slider = None;
                                        cx.notify();
                                    }))
                                    .child(label)
                            })),
                    )
                    // Inspector body
                    .when(tab == InspectorTab::Chinese || tab == InspectorTab::English, |el| {
                        let is_zh = tab == InspectorTab::Chinese;
                        let lang = if is_zh { &active_preset.chinese } else { &active_preset.english };
                        let (s_size, s_out_w, s_sh_d, s_spacing, c_text, c_out, c_sh) = if is_zh {
                            (
                                SliderId::ZhSize,
                                SliderId::ZhOutlineWidth,
                                SliderId::ZhShadowDepth,
                                SliderId::ZhSpacing,
                                ColorTarget::ZhColor,
                                ColorTarget::ZhOutlineColor,
                                ColorTarget::ZhShadowColor,
                            )
                        } else {
                            (
                                SliderId::EnSize,
                                SliderId::EnOutlineWidth,
                                SliderId::EnShadowDepth,
                                SliderId::EnSpacing,
                                ColorTarget::EnColor,
                                ColorTarget::EnOutlineColor,
                                ColorTarget::EnShadowColor,
                            )
                        };

                        el.child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(10.))
                                .child(self.render_font_picker(&lang.font, is_zh, pal, cx))
                                // Bold / Italic buttons
                                .child(
                                    div()
                                        .flex()
                                        .gap(px(6.))
                                        .child(
                                            div()
                                                .id("style-btn-bold")
                                                .flex_1()
                                                .h(px(30.))
                                                .rounded_md()
                                                .border_1()
                                                .bg(if lang.bold { pal.accent_soft } else { input_bg })
                                                .border_color(if lang.bold { accent } else { border })
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .text_xs()
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(if lang.bold { accent } else { text_sec })
                                                .cursor_pointer()
                                                .on_click(cx.listener(move |this, _, window, cx| {
                                                    this.toggle_lang_bold(is_zh, window, cx);
                                                }))
                                                .child("B 粗体"),
                                        )
                                        .child(
                                            div()
                                                .id("style-btn-italic")
                                                .flex_1()
                                                .h(px(30.))
                                                .rounded_md()
                                                .border_1()
                                                .bg(if lang.italic { pal.accent_soft } else { input_bg })
                                                .border_color(if lang.italic { accent } else { border })
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .text_xs()
                                                .italic()
                                                .text_color(if lang.italic { accent } else { text_sec })
                                                .cursor_pointer()
                                                .on_click(cx.listener(move |this, _, window, cx| {
                                                    this.toggle_lang_italic(is_zh, window, cx);
                                                }))
                                                .child("I 斜体"),
                                        ),
                                )
                                .child(self.render_slider_row(s_size, "字号", pal, cx))
                                .child(self.render_color_opacity_card(c_text, "文字颜色 & 不透明度", pal, cx))
                                .child(self.render_slider_row(s_out_w, "描边宽度", pal, cx))
                                .child(self.render_color_opacity_card(c_out, "描边颜色 & 不透明度", pal, cx))
                                .child(self.render_slider_row(s_sh_d, "阴影深度", pal, cx))
                                .child(self.render_color_opacity_card(c_sh, "阴影颜色 & 不透明度", pal, cx))
                                .child(self.render_slider_row(s_spacing, "字间距", pal, cx)),
                        )
                    })
                    .when(tab == InspectorTab::Layout, |el| {
                        let zh_first = active_preset.layout.chinese_first;
                        let box_enabled = active_preset.layout.background_box.enabled;
                        let out_mode = active_preset.layout.output_mode;
                        let ref_w = active_preset.reference_canvas.width;
                        let ref_h = active_preset.reference_canvas.height;

                        el.child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(10.))
                                // Order switch
                                .child(
                                    div()
                                        .flex()
                                        .gap(px(6.))
                                        .child(
                                            div()
                                                .id("layout-zh-first")
                                                .flex_1()
                                                .h(px(30.))
                                                .rounded_md()
                                                .border_1()
                                                .bg(if zh_first { pal.accent_soft } else { input_bg })
                                                .border_color(if zh_first { accent } else { border })
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .text_xs()
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(if zh_first { accent } else { text_sec })
                                                .cursor_pointer()
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    this.set_chinese_first(true, window, cx);
                                                }))
                                                .child("中上 · 英下"),
                                        )
                                        .child(
                                            div()
                                                .id("layout-en-first")
                                                .flex_1()
                                                .h(px(30.))
                                                .rounded_md()
                                                .border_1()
                                                .bg(if !zh_first { pal.accent_soft } else { input_bg })
                                                .border_color(if !zh_first { accent } else { border })
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .text_xs()
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(if !zh_first { accent } else { text_sec })
                                                .cursor_pointer()
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    this.set_chinese_first(false, window, cx);
                                                }))
                                                .child("英上 · 中下"),
                                        ),
                                )
                                .child(self.render_slider_row(SliderId::MarginBottom, "底边距 (亦可拖动字幕)", pal, cx))
                                .child(self.render_slider_row(SliderId::MarginHorizontal, "水平安全边距", pal, cx))
                                // Background box card (BorderStyle=3)
                                .child(
                                    div()
                                        .p(px(10.))
                                        .rounded_lg()
                                        .bg(elev_bg)
                                        .border_1()
                                        .border_color(border)
                                        .flex()
                                        .flex_col()
                                        .gap(px(8.))
                                        .child(
                                            div()
                                                .id("layout-box-toggle")
                                                .flex()
                                                .items_center()
                                                .justify_between()
                                                .cursor_pointer()
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    this.toggle_background_box(window, cx);
                                                }))
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .font_weight(FontWeight::MEDIUM)
                                                        .text_color(text_pri)
                                                        .child("半透明背景框"),
                                                )
                                                .child(
                                                    div()
                                                        .w(px(32.))
                                                        .h(px(18.))
                                                        .rounded_full()
                                                        .bg(if box_enabled { accent } else { input_bg })
                                                        .border_1()
                                                        .border_color(if box_enabled { accent } else { border })
                                                        .flex()
                                                        .items_center()
                                                        .px(px(2.))
                                                        .when(box_enabled, |el| el.justify_end())
                                                        .child(
                                                            div()
                                                                .w(px(12.))
                                                                .h(px(12.))
                                                                .rounded_full()
                                                                .bg(rgb(0xFFFFFF)),
                                                        ),
                                                ),
                                        )
                                        .when(box_enabled, |el| {
                                            el.child(
                                                div()
                                                    .text_xs()
                                                    .line_height(px(15.))
                                                    .text_color(text_muted)
                                                    .child("标准 ASS BorderStyle=3（全播放器兼容）：背景框复用描边通道，文字保持独立不透明度，描边自动关闭。"),
                                            )
                                            .child(self.render_color_opacity_card(
                                                ColorTarget::BoxColor,
                                                "框颜色 & 不透明度",
                                                pal,
                                                cx,
                                            ))
                                            .child(self.render_slider_row(
                                                SliderId::BoxPadding,
                                                "框内边距",
                                                pal,
                                                cx,
                                            ))
                                        }),
                                )
                                // Collapsible advanced layout
                                .child(
                                    div()
                                        .pt(px(6.))
                                        .border_t_1()
                                        .border_color(border)
                                        .flex()
                                        .flex_col()
                                        .gap(px(8.))
                                        .child(
                                            div()
                                                .id("layout-adv-toggle")
                                                .flex()
                                                .items_center()
                                                .justify_between()
                                                .cursor_pointer()
                                                .text_xs()
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(text_sec)
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.advanced_layout_open = !this.advanced_layout_open;
                                                    cx.notify();
                                                }))
                                                .child("高级布局选项")
                                                .child(if adv_layout { "▾" } else { "▸" }),
                                        )
                                        .when(adv_layout, |el| {
                                            el.child(self.render_slider_row(
                                                SliderId::LineGap,
                                                "双语行距增量",
                                                pal,
                                                cx,
                                            ))
                                            .child(
                                                div()
                                                    .flex()
                                                    .flex_col()
                                                    .gap(px(4.))
                                                    .child(
                                                        div()
                                                            .text_xs()
                                                            .text_color(text_sec)
                                                            .child("ASS 输出模式"),
                                                    )
                                                    .child(
                                                        div()
                                                            .flex()
                                                            .gap(px(6.))
                                                            .child(
                                                                div()
                                                                    .id("outmode-inline")
                                                                    .flex_1()
                                                                    .h(px(28.))
                                                                    .rounded_md()
                                                                    .border_1()
                                                                    .bg(if out_mode == OutputMode::InlineSingleEvent {
                                                                        pal.accent_soft
                                                                    } else {
                                                                        input_bg
                                                                    })
                                                                    .border_color(if out_mode == OutputMode::InlineSingleEvent {
                                                                        accent
                                                                    } else {
                                                                        border
                                                                    })
                                                                    .flex()
                                                                    .items_center()
                                                                    .justify_center()
                                                                    .text_xs()
                                                                    .text_color(if out_mode == OutputMode::InlineSingleEvent {
                                                                        accent
                                                                    } else {
                                                                        text_sec
                                                                    })
                                                                    .cursor_pointer()
                                                                    .on_click(cx.listener(|this, _, window, cx| {
                                                                        this.set_output_mode(OutputMode::InlineSingleEvent, window, cx);
                                                                    }))
                                                                    .child("单事件增量"),
                                                            )
                                                            .child(
                                                                div()
                                                                    .id("outmode-dual")
                                                                    .flex_1()
                                                                    .h(px(28.))
                                                                    .rounded_md()
                                                                    .border_1()
                                                                    .bg(if out_mode == OutputMode::DualStyleEvents {
                                                                        pal.accent_soft
                                                                    } else {
                                                                        input_bg
                                                                    })
                                                                    .border_color(if out_mode == OutputMode::DualStyleEvents {
                                                                        accent
                                                                    } else {
                                                                        border
                                                                    })
                                                                    .flex()
                                                                    .items_center()
                                                                    .justify_center()
                                                                    .text_xs()
                                                                    .text_color(if out_mode == OutputMode::DualStyleEvents {
                                                                        accent
                                                                    } else {
                                                                        text_sec
                                                                    })
                                                                    .cursor_pointer()
                                                                    .on_click(cx.listener(|this, _, window, cx| {
                                                                        this.set_output_mode(OutputMode::DualStyleEvents, window, cx);
                                                                    }))
                                                                    .child("双 Style 分离"),
                                                            ),
                                                    ),
                                            )
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .text_color(text_muted)
                                                    .child(format!(
                                                        "参考画布：{ref_w}×{ref_h}（自动等比缩放）"
                                                    )),
                                            )
                                        }),
                                ),
                        )
                    }),
                            ),
                    )
                    .child(render_v_scrollbar(
                        ScrollbarTarget::RightPanel,
                        &self.right_scroll,
                        dragging_right_sb,
                        pal,
                        cx,
                    )),
            )
    }

    fn render_font_picker(
        &self,
        current_font: &str,
        is_zh: bool,
        pal: &ThemePalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let open = self.font_picker_open;
        let query = self.font_query.trim().to_ascii_lowercase();
        let (cjk_fonts, latin_fonts): (Vec<String>, Vec<String>) = if open {
            let mut cjk = Vec::new();
            let mut latin = Vec::new();
            for f in &self.system_fonts {
                if !query.is_empty() && !f.to_ascii_lowercase().contains(&query) {
                    continue;
                }
                if is_likely_cjk_font(f) {
                    if cjk.len() < 80 {
                        cjk.push(f.clone());
                    }
                } else if latin.len() < 120 {
                    latin.push(f.clone());
                }
            }
            (cjk, latin)
        } else {
            (Vec::new(), Vec::new())
        };

        let hover_bg = pal.bg_hover;
        let accent = pal.accent;
        let text_pri = pal.text_primary;
        let text_sec = pal.text_secondary;
        let text_muted = pal.text_muted;
        let border = pal.border_subtle;
        let input_bg = pal.bg_input;
        let elev_bg = pal.bg_panel_elevated;
        let current_owned = current_font.to_string();

        div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(
                div()
                    .text_xs()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(text_sec)
                    .child("字体"),
            )
            .child(
                div()
                    .id("font-picker-trigger")
                    .h(px(30.))
                    .px(px(9.))
                    .rounded_md()
                    .bg(input_bg)
                    .border_1()
                    .border_color(if open { accent } else { border })
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(6.))
                    .cursor_pointer()
                    .hover(move |s| s.border_color(accent))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.font_picker_open = !this.font_picker_open;
                        if this.font_picker_open {
                            this.close_color_picker(window);
                            this.font_scroll.set_offset(point(px(0.), px(0.)));
                            this.font_search_input.update(cx, |inp, cx| {
                                inp.focus(window, cx);
                            });
                            this.schedule_next_frame_notify(window, cx);
                        } else {
                            window.focus(&this.focus_handle, cx);
                        }
                        cx.notify();
                    }))
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .truncate()
                            .text_xs()
                            .text_color(text_pri)
                            .child(current_owned.clone()),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(text_muted)
                            .child(if open { "▴" } else { "▾" }),
                    ),
            )
            .when(open, |el| {
                let cjk_cnt = cjk_fonts.len();
                let latin_cnt = latin_fonts.len();
                let visible_top = (-self.font_scroll.offset().y.as_f32()).max(0.0);
                let visible_bottom = visible_top + 210.0;
                let cjk_rows_start = if cjk_cnt > 0 { 22.0 } else { 0.0 };
                let latin_rows_start = if cjk_cnt > 0 {
                    22.0 + (cjk_cnt as f32) * 28.0 + 22.0
                } else {
                    22.0
                };
                let dragging_font_sb = matches!(
                    self.dragging,
                    Some(DragInteraction::Scrollbar {
                        target: ScrollbarTarget::FontList,
                        ..
                    })
                );
                el.child(
                    div()
                        .id("font-picker-panel")
                        .rounded_lg()
                        .occlude()
                        .bg(elev_bg)
                        .border_1()
                        .border_color(pal.border_strong)
                        .p(px(6.))
                        .flex()
                        .flex_col()
                        .gap(px(6.))
                        .child(self.font_search_input.clone())
                        .child(
                            div()
                                .relative()
                                .w_full()
                                .h(px(210.))
                                .child(
                                    div()
                                        .id("font-list-scroll")
                                        .size_full()
                                        .overflow_y_scroll()
                                        .track_scroll(&self.font_scroll)
                                        .occlude()
                                        .child(
                                            div()
                                                .w_full()
                                                .pr(px(10.))
                                                .flex()
                                                .flex_col()
                                                .gap(px(2.))
                                                .when(cjk_cnt > 0, |el| {
                                                    let cur = current_owned.clone();
                                                    el.child(
                                                        div()
                                                            .flex_shrink_0()
                                                            .px(px(6.))
                                                            .py(px(2.))
                                                            .text_xs()
                                                            .font_weight(FontWeight::SEMIBOLD)
                                                            .text_color(text_muted)
                                                            .child(format!("中文字体 ({cjk_cnt})")),
                                                    )
                                                    .children(cjk_fonts.into_iter().enumerate().map(|(i, f)| {
                                                        let active = f == cur;
                                                        let f_pick = f.clone();
                                                        let f_sample = f.clone();
                                                        let row_y = cjk_rows_start + (i as f32) * 28.0;
                                                        let in_view = row_y + 28.0 >= visible_top - 120.0
                                                            && row_y <= visible_bottom + 120.0;
                                                        div()
                                                            .id(SharedString::from(format!("f-cjk-{i}")))
                                                            .flex_shrink_0()
                                                            .h(px(26.))
                                                            .px(px(6.))
                                                            .rounded(px(4.))
                                                            .flex()
                                                            .items_center()
                                                            .justify_between()
                                                            .gap(px(6.))
                                                            .cursor_pointer()
                                                            .hover(move |s| s.bg(hover_bg))
                                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                                this.set_lang_font(is_zh, f_pick.clone(), window, cx);
                                                            }))
                                                            .child(
                                                                div()
                                                                    .min_w_0()
                                                                    .flex_1()
                                                                    .truncate()
                                                                    .text_xs()
                                                                    .text_color(if active { accent } else { text_pri })
                                                                    .child(f),
                                                            )
                                                            .child(
                                                                div()
                                                                    .flex_shrink_0()
                                                                    .when(in_view, move |el| el.font_family(f_sample))
                                                                    .text_xs()
                                                                    .text_color(text_muted)
                                                                    .child("你好"),
                                                            )
                                                    }))
                                                })
                                                .when(latin_cnt > 0, |el| {
                                                    let cur = current_owned.clone();
                                                    el.child(
                                                        div()
                                                            .flex_shrink_0()
                                                            .px(px(6.))
                                                            .py(px(2.))
                                                            .text_xs()
                                                            .font_weight(FontWeight::SEMIBOLD)
                                                            .text_color(text_muted)
                                                            .child(format!("西文字体 ({latin_cnt})")),
                                                    )
                                                    .children(latin_fonts.into_iter().enumerate().map(|(i, f)| {
                                                        let active = f == cur;
                                                        let f_pick = f.clone();
                                                        let f_sample = f.clone();
                                                        let row_y = latin_rows_start + (i as f32) * 28.0;
                                                        let in_view = row_y + 28.0 >= visible_top - 120.0
                                                            && row_y <= visible_bottom + 120.0;
                                                        div()
                                                            .id(SharedString::from(format!("f-lat-{i}")))
                                                            .flex_shrink_0()
                                                            .h(px(26.))
                                                            .px(px(6.))
                                                            .rounded(px(4.))
                                                            .flex()
                                                            .items_center()
                                                            .justify_between()
                                                            .gap(px(6.))
                                                            .cursor_pointer()
                                                            .hover(move |s| s.bg(hover_bg))
                                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                                this.set_lang_font(is_zh, f_pick.clone(), window, cx);
                                                            }))
                                                            .child(
                                                                div()
                                                                    .min_w_0()
                                                                    .flex_1()
                                                                    .truncate()
                                                                    .text_xs()
                                                                    .text_color(if active { accent } else { text_pri })
                                                                    .child(f),
                                                            )
                                                            .child(
                                                                div()
                                                                    .flex_shrink_0()
                                                                    .when(in_view, move |el| el.font_family(f_sample))
                                                                    .text_xs()
                                                                    .text_color(text_muted)
                                                                    .child("Abc"),
                                                            )
                                                    }))
                                                })
                                                .when(cjk_cnt == 0 && latin_cnt == 0, |el| {
                                                    el.child(
                                                        div()
                                                            .flex_shrink_0()
                                                            .py(px(14.))
                                                            .flex()
                                                            .items_center()
                                                            .justify_center()
                                                            .text_xs()
                                                            .text_color(text_muted)
                                                            .child("未找到匹配字体"),
                                                    )
                                                }),
                                        ),
                                )
                                .child(render_v_scrollbar(
                                    ScrollbarTarget::FontList,
                                    &self.font_scroll,
                                    dragging_font_sb,
                                    pal,
                                    cx,
                                )),
                        ),
                )
            })
    }

    fn render_slider_row(
        &self,
        id: SliderId,
        label: &'static str,
        pal: &ThemePalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let (min_v, max_v) = id.range();
        let val = id.get(&self.preset);
        let ratio = ((val - min_v) / (max_v - min_v).max(1e-5)).clamp(0.0, 1.0);
        let value_text = id.format_value(&self.preset);
        let editing = self.editing_slider == Some(id);
        let dragging = matches!(self.dragging, Some(DragInteraction::Slider { id: d, .. }) if d == id);
        let bounds_map = Rc::clone(&self.slider_bounds);
        let key = format!("sl-{id:?}");

        let accent = pal.accent;
        let track_bg = pal.bg_input;
        let text_sec = pal.text_secondary;
        let text_pri = pal.text_primary;
        let border = pal.border_subtle;

        div()
            .flex()
            .flex_col()
            .gap(px(3.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(div().text_xs().text_color(text_sec).child(label))
                    .when(editing, |el| {
                        el.child(
                            div()
                                .id(SharedString::from(format!("{key}-edit-wrap")))
                                .w(px(68.))
                                .on_mouse_down_out(cx.listener(|this, _, window, cx| {
                                    this.commit_numeric_edit(window, cx);
                                }))
                                .child(self.numeric_edit_input.clone()),
                        )
                    })
                    .when(!editing, |el| {
                        el.child(
                            div()
                                .id(SharedString::from(format!("{key}-val")))
                                .px(px(6.))
                                .py(px(1.))
                                .rounded(px(4.))
                                .bg(track_bg)
                                .border_1()
                                .border_color(border)
                                .text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(text_pri)
                                .cursor_pointer()
                                .hover(move |s| s.border_color(accent))
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.begin_numeric_edit(id, window, cx);
                                }))
                                .child(value_text),
                        )
                    }),
            )
            .child(
                div()
                    .id(SharedString::from(format!("{key}-track")))
                    .relative()
                    .w_full()
                    .h(px(20.))
                    .flex()
                    .items_center()
                    .cursor_pointer()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, ev: &MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            this.editing_slider = None;
                            this.dragging = Some(DragInteraction::Slider {
                                id,
                                start_preset: this.preset.clone(),
                            });
                            this.update_slider_from_x(id, ev.position.x, window, cx);
                            cx.notify();
                        }),
                    )
                    .child(
                        canvas(
                            move |bounds, _window, _cx| {
                                bounds_map.borrow_mut().insert(id, bounds);
                            },
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .inset_0(),
                    )
                    .child(
                        div()
                            .relative()
                            .w_full()
                            .h(px(5.))
                            .rounded_full()
                            .bg(track_bg)
                            .border_1()
                            .border_color(border)
                            .child(
                                div()
                                    .h_full()
                                    .w(relative(ratio))
                                    .rounded_full()
                                    .bg(accent),
                            )
                            .child(
                                div()
                                    .absolute()
                                    .top(px(-4.5))
                                    .left(relative(ratio))
                                    .ml(px(-6.))
                                    .w(px(12.))
                                    .h(px(12.))
                                    .rounded_full()
                                    .bg(if dragging { pal.accent_hover } else { rgb(0xFFFFFF) })
                                    .border_1()
                                    .border_color(accent),
                            ),
                    ),
            )
    }

    fn render_color_opacity_card(
        &self,
        target: ColorTarget,
        label: &'static str,
        pal: &ThemePalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let hex = target.get_hex(&self.preset).to_string();
        let swatch_rgb = hex_to_rgb(&hex);
        let picker_open = self.active_color_picker == Some(target);
        let key = target.key();
        let (r, g, b) = parse_hex_rgb(&hex).unwrap_or((255, 255, 255));
        let (_h, sv_s, sv_v) = rgb_to_hsv(r, g, b);
        let hue_ratio = (self.color_picker_hue / 360.0).clamp(0.0, 1.0);
        let sv_bounds_ref = Rc::clone(&self.color_sv_bounds);
        let hue_bounds_ref = Rc::clone(&self.color_hue_bounds);

        let elev_bg = pal.bg_panel_elevated;
        let input_bg = pal.bg_input;
        let border = pal.border_subtle;
        let accent = pal.accent;
        let text_pri = pal.text_primary;
        let text_sec = pal.text_secondary;

        div()
            .p(px(8.))
            .rounded_lg()
            .bg(elev_bg)
            .border_1()
            .border_color(border)
            .flex()
            .flex_col()
            .gap(px(7.))
            // Header row: label + swatch + hex button
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(text_sec)
                            .child(label),
                    )
                    .child(
                        div()
                            .id(SharedString::from(format!("cp-toggle-{key}")))
                            .px(px(6.))
                            .py(px(2.))
                            .rounded(px(5.))
                            .bg(input_bg)
                            .border_1()
                            .border_color(if picker_open { accent } else { border })
                            .flex()
                            .items_center()
                            .gap(px(5.))
                            .cursor_pointer()
                            .hover(move |s| s.border_color(accent))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.toggle_color_picker(target, window, cx);
                            }))
                            .child(
                                div()
                                    .w(px(14.))
                                    .h(px(12.))
                                    .rounded(px(3.))
                                    .bg(swatch_rgb)
                                    .border_1()
                                    .border_color(rgba(0xFFFFFF44)),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(text_pri)
                                    .child(hex.clone()),
                            ),
                    ),
            )
            // Expanded inline HSV picker (SV square + Hue spectrum + Hex input)
            .when(picker_open, |el| {
                el.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(6.))
                        .child(
                            div()
                                .id(SharedString::from(format!("cp-sv-{key}")))
                                .relative()
                                .w_full()
                                .h(px(96.))
                                .rounded_md()
                                .overflow_hidden()
                                .border_1()
                                .border_color(border)
                                .cursor_pointer()
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, ev: &MouseDownEvent, window, cx| {
                                        cx.stop_propagation();
                                        this.dragging = Some(DragInteraction::ColorSv {
                                            target,
                                            start_preset: this.preset.clone(),
                                        });
                                        this.update_color_sv_from_pos(target, ev.position, window, cx);
                                    }),
                                )
                                .child(
                                    canvas(
                                        move |bounds, _, _| {
                                            *sv_bounds_ref.borrow_mut() = Some(bounds);
                                        },
                                        |_, _, _, _| {},
                                    )
                                    .absolute()
                                    .inset_0(),
                                )
                                .when_some(self.color_sv_image.clone(), |el, image| {
                                    el.child(
                                        img(image)
                                            .absolute()
                                            .inset_0()
                                            .size_full()
                                            .object_fit(ObjectFit::Fill),
                                    )
                                })
                                .child(
                                    div()
                                        .absolute()
                                        .left(relative(sv_s))
                                        .top(relative(1.0 - sv_v))
                                        .ml(px(-5.))
                                        .mt(px(-5.))
                                        .w(px(10.))
                                        .h(px(10.))
                                        .rounded_full()
                                        .border_1()
                                        .border_color(rgb(0xFFFFFF))
                                        .bg(swatch_rgb),
                                ),
                        )
                        // Hue rainbow bar
                        .child(
                            div()
                                .id(SharedString::from(format!("cp-hue-{key}")))
                                .relative()
                                .w_full()
                                .h(px(12.))
                                .rounded_full()
                                .overflow_hidden()
                                .border_1()
                                .border_color(border)
                                .cursor_pointer()
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, ev: &MouseDownEvent, window, cx| {
                                        cx.stop_propagation();
                                        this.dragging = Some(DragInteraction::ColorHue {
                                            target,
                                            start_preset: this.preset.clone(),
                                        });
                                        this.update_color_hue_from_x(target, ev.position.x, window, cx);
                                    }),
                                )
                                .child(
                                    canvas(
                                        move |bounds, _, _| {
                                            *hue_bounds_ref.borrow_mut() = Some(bounds);
                                        },
                                        |_, _, _, _| {},
                                    )
                                    .absolute()
                                    .inset_0(),
                                )
                                .when_some(self.color_hue_image.clone(), |el, image| {
                                    el.child(
                                        img(image)
                                            .absolute()
                                            .inset_0()
                                            .size_full()
                                            .object_fit(ObjectFit::Fill),
                                    )
                                })
                                .child(
                                    div()
                                        .absolute()
                                        .top(px(-1.))
                                        .left(relative(hue_ratio))
                                        .ml(px(-4.))
                                        .w(px(8.))
                                        .h(px(12.))
                                        .rounded_full()
                                        .border_1()
                                        .border_color(rgb(0xFFFFFF)),
                                ),
                        )
                        .child(self.hex_color_input.clone()),
                )
            })
            // 10 Cinema swatches
            .child(
                div().flex().items_center().gap(px(4.)).children(
                    CINEMA_COLOR_SWATCHES.into_iter().enumerate().map(|(i, sw)| {
                        let is_selected = hex.eq_ignore_ascii_case(sw);
                        let check_color = if is_dark_hex(sw) {
                            rgb(0xFFFFFF)
                        } else {
                            rgb(0x0B0E14)
                        };
                        div()
                            .id(SharedString::from(format!("sw-{key}-{i}")))
                            .w(px(16.))
                            .h(px(16.))
                            .rounded_full()
                            .bg(hex_to_rgb(sw))
                            .border_1()
                            .border_color(if is_selected { accent } else { rgba(0xFFFFFF33) })
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_xs()
                            .font_weight(FontWeight::BOLD)
                            .text_color(check_color)
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.set_color_hex(target, sw.to_string(), window, cx);
                            }))
                            .child(if is_selected { "·" } else { "" })
                    }),
                ),
            )
            // Opacity slider
            .child(self.render_slider_row(target.opacity_slider(), "不透明度", pal, cx))
    }
}

#[allow(clippy::too_many_arguments)]
fn render_preset_card(
    id: String,
    preset: &PresetV2,
    selected: bool,
    delete_storage_id: Option<String>,
    pal: &ThemePalette,
    preset_to_apply: PresetV2,
    cx: &mut Context<TwinSubApp>,
) -> impl IntoElement + use<> {
    let box_bg = if preset.layout.background_box.enabled {
        hex_with_opacity(
            &preset.layout.background_box.color,
            preset.layout.background_box.opacity.min(0.82),
        )
    } else {
        rgba(0x00000000)
    };
    let zh_color = hex_to_rgb(&preset.chinese.color);
    let en_color = hex_with_opacity(&preset.english.color, preset.english.opacity);
    let accent = pal.accent;
    let preset_name = preset.name.clone();
    let zh_bold = preset.chinese.bold;
    let zh_italic = preset.chinese.italic;
    let en_bold = preset.english.bold;
    let en_italic = preset.english.italic;

    div()
        .id(SharedString::from(id.clone()))
        .relative()
        .flex_1()
        .min_w_0()
        .p(px(7.))
        .rounded_lg()
        .border_1()
        .border_color(if selected {
            accent
        } else {
            rgba(0xFFFFFF1C)
        })
        .bg(linear_gradient(
            155.,
            linear_color_stop(rgb(0x0F172A), 0.),
            linear_color_stop(rgb(0x1E293B), 1.),
        ))
        .cursor_pointer()
        .hover(move |s| s.border_color(accent))
        .on_click(cx.listener(move |this, _, window, cx| {
            this.apply_preset(preset_to_apply.clone(), true, window, cx);
        }))
        .flex()
        .flex_col()
        .gap(px(4.))
        .when_some(delete_storage_id, |el, sid| {
            el.child(
                div()
                    .id(SharedString::from(format!("del-{id}")))
                    .absolute()
                    .top(px(3.))
                    .right(px(4.))
                    .px(px(4.))
                    .rounded(px(3.))
                    .bg(rgba(0x00000099))
                    .text_xs()
                    .text_color(rgb(0xCBD5E1))
                    .hover(|s| s.text_color(rgb(0xF87171)))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.delete_user_preset(&sid, window, cx);
                    }))
                    .child("×"),
            )
        })
        .child(
            div()
                .h(px(38.))
                .rounded(px(5.))
                .bg(box_bg)
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .text_xs()
                        .font_weight(if zh_bold {
                            FontWeight::BOLD
                        } else {
                            FontWeight::MEDIUM
                        })
                        .when(zh_italic, |el| el.italic())
                        .text_color(zh_color)
                        .child("电影之夜"),
                )
                .child(
                    div()
                        .text_xs()
                        .font_weight(if en_bold {
                            FontWeight::BOLD
                        } else {
                            FontWeight::NORMAL
                        })
                        .when(en_italic, |el| el.italic())
                        .text_color(en_color)
                        .child("Cinema"),
                ),
        )
        .child(
            div()
                .truncate()
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .text_color(rgb(0xE2E8F0))
                .child(preset_name),
        )
}
