#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod model;
mod render_pipeline;
mod text_input;
mod theme;
mod ui_left_panel;
mod ui_preview_stage;
mod ui_right_panel;
mod ui_scrollbar;
mod ui_topbar;

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui::{
    App, Bounds, ClipboardItem, Context, DispatchPhase, Entity, FocusHandle, KeyBinding,
    MouseButton, MouseMoveEvent, MouseUpEvent, Pixels, Point, RenderImage, ScrollHandle,
    Subscription, TitlebarOptions, Window, WindowBounds, WindowOptions, actions, canvas, div,
    point, prelude::*, px, size,
};
use gpui_platform::application;
use twinsub_app::presets_store::{AppPreferences, StoredPresetEntry, encode_share_code};
use twinsub_app::services::{
    PreviewRenderRequest, classify_dropped_paths, export_single_ass, import_preset_file,
    init_workspace, open_subtitle_files, refresh_system_fonts, render_preview_frame_dirty,
    select_and_load_file,
};
use twinsub_app::state::{AppState, FileSummaryDto};
use twinsub_core::{
    OutputMode, PresetV2, ScanOptions, ScanProgress, TransformMode,
    scan_subtitle_files_with_options,
};

use model::{
    BackdropKind, ColorTarget, CompareMode, DragInteraction, InspectorTab, ReviewFilter,
    ScrollbarTarget, SliderId, ToastKind, ToastMessage, UndoStack, effective_preview_preset,
};
use render_pipeline::{
    NORMAL_MAX_H, NORMAL_MAX_W, build_color_hue_bar_image, build_color_sv_image,
    compute_preview_render_size, dirty_straight_rgba_to_render_image, fit_stage_box,
};
use text_input::{TextInput, TextInputEvent, bind_text_input_keys};
use theme::{ThemeMode, ThemePalette, hsv_to_rgb, parse_hex_rgb, rgb_to_hex, rgb_to_hsv};

actions!(twinsub_workbench, [UndoAction, RedoAction]);

struct RenderFrameOutput {
    generation: u64,
    width: u32,
    height: u32,
    render_time_us: u64,
    micro_ass_bytes: usize,
    active_count: usize,
    missing_fonts: Vec<String>,
    recovered_from_crash: bool,
    image: Option<Arc<RenderImage>>,
}

struct RenderJobResult {
    mode: CompareMode,
    latest_gen: u64,
    after: Option<RenderFrameOutput>,
    before: Option<RenderFrameOutput>,
}

pub(crate) struct TwinSubApp {
    pub(crate) app_state: Arc<AppState>,

    pub(crate) files: Vec<FileSummaryDto>,
    pub(crate) active_file_id: String,
    pub(crate) active_event_id: usize,
    pub(crate) builtin_presets: Vec<PresetV2>,
    pub(crate) user_presets: Vec<StoredPresetEntry>,
    pub(crate) system_fonts: Vec<String>,
    pub(crate) preset: PresetV2,
    pub(crate) undo_stack: UndoStack,

    pub(crate) theme: ThemeMode,
    pub(crate) backdrop: BackdropKind,
    pub(crate) custom_backdrop_path: Option<PathBuf>,
    pub(crate) compare_mode: CompareMode,
    pub(crate) split_pct: f32,
    pub(crate) zoom_focus: bool,

    pub(crate) review_open: bool,
    pub(crate) review_filter: ReviewFilter,
    pub(crate) review_query: String,
    pub(crate) advanced_mode_open: bool,
    pub(crate) inspector_tab: InspectorTab,
    pub(crate) advanced_layout_open: bool,
    pub(crate) font_picker_open: bool,
    pub(crate) font_query: String,
    pub(crate) active_color_picker: Option<ColorTarget>,
    pub(crate) color_picker_hue: f32,
    pub(crate) color_sv_image: Option<Arc<RenderImage>>,
    pub(crate) color_hue_image: Option<Arc<RenderImage>>,
    pub(crate) save_preset_open: bool,
    pub(crate) import_preset_open: bool,
    pub(crate) editing_slider: Option<SliderId>,

    pub(crate) font_overrides: HashMap<String, String>,
    pub(crate) missing_fonts: Vec<String>,
    pub(crate) dismissed_missing_key: String,
    pub(crate) crash_notice: Option<String>,

    pub(crate) scanning: bool,
    pub(crate) scan_progress: Option<ScanProgress>,
    pub(crate) merge_suggestion: Option<(String, String)>,
    pub(crate) toast: Option<ToastMessage>,
    pub(crate) toast_seq: u64,
    pub(crate) exporting: bool,

    pub(crate) latest_gen: Arc<AtomicU64>,
    pub(crate) displayed_gen: u64,
    pub(crate) after_image: Option<Arc<RenderImage>>,
    pub(crate) before_image: Option<Arc<RenderImage>>,
    pub(crate) render_time_us: u64,
    pub(crate) render_w: u32,
    pub(crate) render_h: u32,
    pub(crate) micro_ass_bytes: usize,
    pub(crate) active_overlap_count: usize,
    pub(crate) last_render_size: (u32, u32),

    pub(crate) focus_handle: FocusHandle,
    pub(crate) dragging: Option<DragInteraction>,
    pub(crate) slider_bounds: Rc<RefCell<HashMap<SliderId, Bounds<Pixels>>>>,
    pub(crate) stage_box_bounds: Rc<RefCell<Option<Bounds<Pixels>>>>,
    pub(crate) color_sv_bounds: Rc<RefCell<Option<Bounds<Pixels>>>>,
    pub(crate) color_hue_bounds: Rc<RefCell<Option<Bounds<Pixels>>>>,
    pub(crate) queue_scroll: ScrollHandle,
    pub(crate) style_scroll: ScrollHandle,
    pub(crate) right_scroll: ScrollHandle,
    pub(crate) font_scroll: ScrollHandle,
    pub(crate) review_scroll: ScrollHandle,

    pub(crate) review_search_input: Entity<TextInput>,
    pub(crate) font_search_input: Entity<TextInput>,
    pub(crate) save_preset_input: Entity<TextInput>,
    pub(crate) import_preset_input: Entity<TextInput>,
    pub(crate) hex_color_input: Entity<TextInput>,
    pub(crate) numeric_edit_input: Entity<TextInput>,
    _subscriptions: Vec<Subscription>,
}

impl TwinSubApp {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let app_state = Arc::new(AppState::new());
        let init = init_workspace(&app_state).expect("AppState workspace initialization must succeed");

        let theme = ThemeMode::from_pref_str(&init.preferences.theme);
        let backdrop = match BackdropKind::from_pref_str(&init.preferences.backdrop_id) {
            BackdropKind::Custom => BackdropKind::Midnight,
            other => other,
        };
        let preset = init
            .builtin_presets
            .iter()
            .find(|p| p.id == init.preferences.last_preset_id)
            .cloned()
            .or_else(|| {
                init.user_presets
                    .iter()
                    .find(|e| e.preset.id == init.preferences.last_preset_id)
                    .map(|e| e.preset.clone())
            })
            .unwrap_or_else(|| init.builtin_presets[0].clone());

        let active_file_id = init
            .files
            .first()
            .map(|f| f.id.clone())
            .unwrap_or_default();
        let active_event_id = init
            .files
            .first()
            .and_then(|f| f.events.first())
            .map(|e| e.id)
            .unwrap_or(1);

        let light = theme.is_light();
        let review_search_input = cx.new(|cx| {
            let mut inp = TextInput::new(cx, "搜索台词或样式...");
            inp.set_appearance(true, light, cx);
            inp
        });
        let font_search_input = cx.new(|cx| {
            let mut inp = TextInput::new(cx, "搜索本机字体...");
            inp.set_appearance(true, light, cx);
            inp
        });
        let save_preset_input = cx.new(|cx| {
            let mut inp = TextInput::new(cx, "输入预设名称");
            inp.set_appearance(true, light, cx);
            inp
        });
        let import_preset_input = cx.new(|cx| {
            let mut inp = TextInput::new(cx, "粘贴 JSON 或 TWINSUB2:...");
            inp.set_appearance(false, light, cx);
            inp
        });
        let hex_color_input = cx.new(|cx| {
            let mut inp = TextInput::new(cx, "#FFFFFF");
            inp.set_appearance(true, light, cx);
            inp
        });
        let numeric_edit_input = cx.new(|cx| {
            let mut inp = TextInput::new(cx, "数值");
            inp.set_appearance(true, light, cx);
            inp
        });

        let mut subs = Vec::new();
        subs.push(cx.subscribe_in(
            &review_search_input,
            window,
            |this, _, ev: &TextInputEvent, window, cx| {
                if let TextInputEvent::Change(s) = ev {
                    this.review_query = s.clone();
                    this.review_scroll.set_offset(point(px(0.), px(0.)));
                    this.schedule_next_frame_notify(window, cx);
                    cx.notify();
                }
            },
        ));
        subs.push(cx.subscribe_in(
            &font_search_input,
            window,
            |this, _, ev: &TextInputEvent, window, cx| match ev {
                TextInputEvent::Change(s) => {
                    this.font_query = s.clone();
                    this.font_scroll.set_offset(point(px(0.), px(0.)));
                    this.schedule_next_frame_notify(window, cx);
                    cx.notify();
                }
                TextInputEvent::Escape => {
                    this.font_picker_open = false;
                    window.focus(&this.focus_handle, cx);
                    cx.notify();
                }
                _ => {}
            },
        ));
        subs.push(cx.subscribe_in(
            &save_preset_input,
            window,
            |this, _, ev: &TextInputEvent, window, cx| match ev {
                TextInputEvent::Submit(name) => {
                    this.save_user_preset(name.clone(), window, cx);
                }
                TextInputEvent::Escape => {
                    this.save_preset_open = false;
                    window.focus(&this.focus_handle, cx);
                    cx.notify();
                }
                _ => {}
            },
        ));
        subs.push(cx.subscribe_in(
            &import_preset_input,
            window,
            |this, _, ev: &TextInputEvent, window, cx| match ev {
                TextInputEvent::Submit(text) => {
                    this.import_preset_from_text(text, window, cx);
                }
                TextInputEvent::Escape => {
                    this.import_preset_open = false;
                    window.focus(&this.focus_handle, cx);
                    cx.notify();
                }
                _ => {}
            },
        ));
        subs.push(cx.subscribe_in(
            &hex_color_input,
            window,
            |this, _, ev: &TextInputEvent, window, cx| {
                let Some(target) = this.active_color_picker else {
                    return;
                };
                match ev {
                    TextInputEvent::Change(s) => {
                        if let Some((r, g, b)) = parse_hex_rgb(s) {
                            let hex = rgb_to_hex(r, g, b);
                            let (h, _, _) = rgb_to_hsv(r, g, b);
                            this.set_color_hex_keep_input(target, hex, h, window, cx);
                        }
                    }
                    TextInputEvent::Submit(s) => {
                        if let Some((r, g, b)) = parse_hex_rgb(s) {
                            let hex = rgb_to_hex(r, g, b);
                            this.set_color_hex(target, hex, window, cx);
                        }
                    }
                    TextInputEvent::Escape => {
                        this.close_color_picker(window);
                        window.focus(&this.focus_handle, cx);
                        cx.notify();
                    }
                }
            },
        ));
        subs.push(cx.subscribe_in(
            &numeric_edit_input,
            window,
            |this, _, ev: &TextInputEvent, window, cx| match ev {
                TextInputEvent::Submit(_) => {
                    this.commit_numeric_edit(window, cx);
                    window.focus(&this.focus_handle, cx);
                }
                TextInputEvent::Escape => {
                    this.editing_slider = None;
                    window.focus(&this.focus_handle, cx);
                    cx.notify();
                }
                _ => {}
            },
        ));

        let mut app = Self {
            app_state,
            files: init.files,
            active_file_id,
            active_event_id,
            builtin_presets: init.builtin_presets,
            user_presets: init.user_presets,
            system_fonts: init.system_fonts,
            preset,
            undo_stack: UndoStack::new(),
            theme,
            backdrop,
            custom_backdrop_path: None,
            compare_mode: CompareMode::After,
            split_pct: 50.0,
            zoom_focus: false,
            review_open: false,
            review_filter: ReviewFilter::NeedsConfirmation,
            review_query: String::new(),
            advanced_mode_open: false,
            inspector_tab: InspectorTab::Chinese,
            advanced_layout_open: false,
            font_picker_open: false,
            font_query: String::new(),
            active_color_picker: None,
            color_picker_hue: 0.0,
            color_sv_image: None,
            color_hue_image: build_color_hue_bar_image(),
            save_preset_open: false,
            import_preset_open: false,
            editing_slider: None,
            font_overrides: HashMap::new(),
            missing_fonts: Vec::new(),
            dismissed_missing_key: String::new(),
            crash_notice: None,
            scanning: false,
            scan_progress: None,
            merge_suggestion: None,
            toast: None,
            toast_seq: 0,
            exporting: false,
            latest_gen: Arc::new(AtomicU64::new(0)),
            displayed_gen: 0,
            after_image: None,
            before_image: None,
            render_time_us: 0,
            render_w: NORMAL_MAX_W,
            render_h: NORMAL_MAX_H,
            micro_ass_bytes: 0,
            active_overlap_count: 1,
            last_render_size: (0, 0),
            focus_handle: cx.focus_handle(),
            dragging: None,
            slider_bounds: Rc::new(RefCell::new(HashMap::new())),
            stage_box_bounds: Rc::new(RefCell::new(None)),
            color_sv_bounds: Rc::new(RefCell::new(None)),
            color_hue_bounds: Rc::new(RefCell::new(None)),
            queue_scroll: ScrollHandle::new(),
            style_scroll: ScrollHandle::new(),
            right_scroll: ScrollHandle::new(),
            font_scroll: ScrollHandle::new(),
            review_scroll: ScrollHandle::new(),
            review_search_input,
            font_search_input,
            save_preset_input,
            import_preset_input,
            hex_color_input,
            numeric_edit_input,
            _subscriptions: subs,
        };

        window.focus(&app.focus_handle, cx);
        app.request_render(window, cx);
        app.schedule_next_frame_notify(window, cx);
        app
    }

    pub(crate) fn scroll_handle_for(&self, target: ScrollbarTarget) -> &ScrollHandle {
        match target {
            ScrollbarTarget::Queue => &self.queue_scroll,
            ScrollbarTarget::StyleScope => &self.style_scroll,
            ScrollbarTarget::RightPanel => &self.right_scroll,
            ScrollbarTarget::FontList => &self.font_scroll,
            ScrollbarTarget::ReviewRows => &self.review_scroll,
        }
    }

    pub(crate) fn schedule_next_frame_notify(&self, window: &Window, cx: &Context<Self>) {
        let weak = cx.entity().downgrade();
        window.on_next_frame(move |_, app| {
            if let Some(entity) = weak.upgrade() {
                entity.update(app, |_, cx| cx.notify());
            }
        });
    }

    fn any_text_input_focused(&self, window: &Window, cx: &App) -> bool {
        self.review_search_input.read(cx).is_focused(window)
            || self.font_search_input.read(cx).is_focused(window)
            || self.save_preset_input.read(cx).is_focused(window)
            || self.import_preset_input.read(cx).is_focused(window)
            || self.hex_color_input.read(cx).is_focused(window)
            || self.numeric_edit_input.read(cx).is_focused(window)
    }

    pub(crate) fn commit_numeric_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.editing_slider.take() else {
            return;
        };
        let raw = self.numeric_edit_input.read(cx).content().to_string();
        if let Ok(val) = raw.trim().parse::<f32>() {
            let prev = self.preset.clone();
            id.set(&mut self.preset, val);
            if self.preset != prev {
                self.undo_stack.push(prev);
                self.request_render(window, cx);
            }
        }
        cx.notify();
    }

    pub(crate) fn active_file(&self) -> Option<&FileSummaryDto> {
        self.files.iter().find(|f| f.id == self.active_file_id)
    }

    fn current_stage_metrics(&self, window: &Window) -> (f32, f32, u32, u32) {
        let vp = window.viewport_size();
        let avail_w = (vp.width.as_f32() - 236.0 - 300.0 - 32.0).max(160.0);
        let avail_h = (vp.height.as_f32() - 46.0 - 40.0 - 42.0 - 10.0).max(160.0);
        let (prx, pry) = self
            .active_file()
            .map(|f| (f.play_res.effective_x, f.play_res.effective_y))
            .unwrap_or((1920, 1080));
        let (box_w, box_h) = fit_stage_box(prx, pry, avail_w, avail_h);
        let (rw, rh) = compute_preview_render_size(
            prx,
            pry,
            box_w,
            box_h,
            window.scale_factor(),
            self.zoom_focus,
        );
        (box_w, box_h, rw, rh)
    }

    fn persist_preferences(&self) {
        let prefs = AppPreferences {
            last_preset_id: self.preset.id.clone(),
            theme: self.theme.as_pref_str().to_string(),
            backdrop_id: match self.backdrop {
                BackdropKind::Custom => "midnight".to_string(),
                b => b.as_pref_str().to_string(),
            },
        };
        let _ = self.app_state.preset_store.save_preferences(&prefs);
    }

    fn sync_file_summary(&mut self, updated: FileSummaryDto) {
        if let Some(slot) = self.files.iter_mut().find(|f| f.id == updated.id) {
            *slot = updated;
        }
    }

    fn persist_active_scope(&self) {
        let Some(file) = self.active_file() else {
            return;
        };
        let excluded: Vec<usize> = file
            .events
            .iter()
            .filter(|e| e.excluded)
            .map(|e| e.id)
            .collect();
        let overrides: HashMap<usize, bool> = file
            .events
            .iter()
            .filter_map(|e| e.order_override.map(|v| (e.id, v)))
            .collect();
        if let Ok(mut ws) = self.app_state.workspace.lock() {
            let _ = ws.update_file_scope(
                &file.id,
                file.selected_styles.clone(),
                excluded,
                overrides,
                file.mode,
            );
        }
    }

    pub(crate) fn show_toast(
        &mut self,
        kind: ToastKind,
        text: impl Into<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.toast_seq = self.toast_seq.wrapping_add(1);
        let id = self.toast_seq;
        self.toast = Some(ToastMessage {
            id,
            kind,
            text: text.into(),
        });
        cx.notify();

        let timer = cx
            .background_executor()
            .timer(Duration::from_millis(3600));
        cx.spawn_in(window, async move |this, cx| {
            timer.await;
            let _ = cx.update(|_, app| {
                if let Some(entity) = this.upgrade() {
                    entity.update(app, |view, cx| {
                        if view.toast.as_ref().is_some_and(|t| t.id == id) {
                            view.toast = None;
                            cx.notify();
                        }
                    });
                }
            });
        })
        .detach();
    }

    pub(crate) fn request_render(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(file) = self.active_file().filter(|f| f.loaded).cloned() else {
            if let Some(old) = self.after_image.take() {
                let _ = window.drop_image(old);
            }
            if let Some(old) = self.before_image.take() {
                let _ = window.drop_image(old);
            }
            cx.notify();
            return;
        };

        let Some(event_id) = file
            .events
            .iter()
            .find(|e| e.id == self.active_event_id)
            .or_else(|| file.events.first())
            .map(|e| e.id)
        else {
            if let Some(old) = self.after_image.take() {
                let _ = window.drop_image(old);
            }
            if let Some(old) = self.before_image.take() {
                let _ = window.drop_image(old);
            }
            cx.notify();
            return;
        };
        self.active_event_id = event_id;

        let (_, _, width, height) = self.current_stage_metrics(window);
        self.last_render_size = (width, height);
        let mode = self.compare_mode;

        // Reserve monotonic consecutive generations so split mode never triggers superseding race.
        let gen_first = self.latest_gen.fetch_add(2, Ordering::SeqCst) + 1;
        let gen_second = gen_first + 1;

        let excluded_events: Vec<usize> = file
            .events
            .iter()
            .filter(|e| e.excluded)
            .map(|e| e.id)
            .collect();
        let order_overrides: HashMap<usize, bool> = file
            .events
            .iter()
            .filter_map(|e| e.order_override.map(|v| (e.id, v)))
            .collect();
        let preview_preset = effective_preview_preset(&self.preset, &self.font_overrides);
        let app_state = Arc::clone(&self.app_state);
        let latest_gen = Arc::clone(&self.latest_gen);

        let bg_task = cx.background_executor().spawn(async move {
            if latest_gen.load(Ordering::SeqCst) > gen_second {
                return Ok::<Option<RenderJobResult>, String>(None);
            }

            let run_variant = |generation: u64, variant: &str| -> Result<RenderFrameOutput, String> {
                let rendered = render_preview_frame_dirty(
                    PreviewRenderRequest {
                        generation,
                        file_id: file.id.clone(),
                        event_id,
                        variant: variant.to_string(),
                        width,
                        height,
                        preset: preview_preset.clone(),
                        selected_styles: file.selected_styles.clone(),
                        excluded_events: excluded_events.clone(),
                        order_overrides: order_overrides.clone(),
                        mode: file.mode,
                        refresh_fonts: false,
                    },
                    &app_state,
                )?;
                let m = rendered.meta;
                let image = dirty_straight_rgba_to_render_image(
                    m.canvas_width,
                    m.canvas_height,
                    m.dirty_x,
                    m.dirty_y,
                    m.dirty_width,
                    m.dirty_height,
                    &rendered.dirty_straight_rgba,
                );
                Ok(RenderFrameOutput {
                    generation: m.generation,
                    width: m.canvas_width,
                    height: m.canvas_height,
                    render_time_us: m.render_time_us,
                    micro_ass_bytes: m.micro_ass_bytes,
                    active_count: m.active_count,
                    missing_fonts: m.missing_fonts,
                    recovered_from_crash: m.recovered_from_crash,
                    image,
                })
            };

            let (after, before) = match mode {
                CompareMode::After => (Some(run_variant(gen_first, "after")?), None),
                CompareMode::Before => (None, Some(run_variant(gen_first, "before")?)),
                CompareMode::Split => {
                    let a = run_variant(gen_first, "after")?;
                    if latest_gen.load(Ordering::SeqCst) > gen_second {
                        return Ok(None);
                    }
                    let b = run_variant(gen_second, "before")?;
                    (Some(a), Some(b))
                }
            };

            Ok(Some(RenderJobResult {
                mode,
                latest_gen: match mode {
                    CompareMode::Split => gen_second,
                    _ => gen_first,
                },
                after,
                before,
            }))
        });

        cx.spawn_in(window, async move |this, cx| {
            let res = bg_task.await;
            let _ = cx.update(|window, app| {
                let Some(entity) = this.upgrade() else {
                    return;
                };
                entity.update(app, |view, cx| match res {
                    Ok(Some(job)) => {
                        if job.latest_gen < view.displayed_gen {
                            if let Some(a) = job.after.and_then(|o| o.image) {
                                let _ = window.drop_image(a);
                            }
                            if let Some(b) = job.before.and_then(|o| o.image) {
                                let _ = window.drop_image(b);
                            }
                            return;
                        }
                        view.displayed_gen = job.latest_gen;
                        if job.mode == CompareMode::After {
                            if let Some(old) = view.before_image.take() {
                                let _ = window.drop_image(old);
                            }
                        } else if job.mode == CompareMode::Before {
                            if let Some(old) = view.after_image.take() {
                                let _ = window.drop_image(old);
                            }
                        }

                        if let Some(a) = job.after {
                            view.render_time_us = a.render_time_us;
                            view.render_w = a.width;
                            view.render_h = a.height;
                            view.micro_ass_bytes = a.micro_ass_bytes;
                            view.active_overlap_count = a.active_count;
                            if a.recovered_from_crash {
                                view.crash_notice = Some(
                                    "渲染子进程已自动隔离重启，主界面与编辑状态 100% 安全。"
                                        .to_string(),
                                );
                            } else {
                                view.crash_notice = None;
                            }
                            let key = a.missing_fonts.join("|");
                            if key != view.dismissed_missing_key {
                                view.missing_fonts = a.missing_fonts;
                            }
                            match a.image {
                                Some(img) => {
                                    if let Some(old) = view.after_image.replace(img) {
                                        let _ = window.drop_image(old);
                                    }
                                }
                                None => {
                                    if let Some(old) = view.after_image.take() {
                                        let _ = window.drop_image(old);
                                    }
                                }
                            }
                        }
                        if let Some(b) = job.before {
                            if job.mode == CompareMode::Before {
                                view.render_time_us = b.render_time_us;
                                view.render_w = b.width;
                                view.render_h = b.height;
                                view.micro_ass_bytes = b.micro_ass_bytes;
                                view.active_overlap_count = b.active_count;
                            }
                            match b.image {
                                Some(img) => {
                                    if let Some(old) = view.before_image.replace(img) {
                                        let _ = window.drop_image(old);
                                    }
                                }
                                None => {
                                    if let Some(old) = view.before_image.take() {
                                        let _ = window.drop_image(old);
                                    }
                                }
                            }
                        }
                        cx.notify();
                    }
                    Ok(None) => {}
                    Err(err) => {
                        if !err.contains("superseded") {
                            view.crash_notice = Some(format!("预览渲染提示：{err}"));
                            cx.notify();
                        }
                    }
                });
            });
        })
        .detach();
    }

    pub(crate) fn set_compare_mode(
        &mut self,
        mode: CompareMode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.compare_mode != mode {
            self.compare_mode = mode;
            self.request_render(window, cx);
        }
    }

    pub(crate) fn toggle_zoom_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.zoom_focus = !self.zoom_focus;
        self.request_render(window, cx);
    }

    pub(crate) fn set_backdrop(&mut self, kind: BackdropKind, cx: &mut Context<Self>) {
        self.backdrop = kind;
        self.persist_preferences();
        cx.notify();
    }

    pub(crate) fn toggle_theme(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.theme = self.theme.toggle();
        let light = self.theme.is_light();
        self.review_search_input
            .update(cx, |i, cx| i.set_appearance(true, light, cx));
        self.font_search_input
            .update(cx, |i, cx| i.set_appearance(true, light, cx));
        self.save_preset_input
            .update(cx, |i, cx| i.set_appearance(true, light, cx));
        self.import_preset_input
            .update(cx, |i, cx| i.set_appearance(false, light, cx));
        self.hex_color_input
            .update(cx, |i, cx| i.set_appearance(true, light, cx));
        self.numeric_edit_input
            .update(cx, |i, cx| i.set_appearance(true, light, cx));
        self.persist_preferences();
        cx.notify();
    }

    pub(crate) fn perform_undo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.undo_stack.undo(&mut self.preset) {
            self.persist_preferences();
            self.request_render(window, cx);
        }
    }

    pub(crate) fn perform_redo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.undo_stack.redo(&mut self.preset) {
            self.persist_preferences();
            self.request_render(window, cx);
        }
    }

    pub(crate) fn apply_preset(
        &mut self,
        next: PresetV2,
        record_undo: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if record_undo {
            self.undo_stack.push(self.preset.clone());
        }
        self.font_overrides.clear();
        self.dismissed_missing_key.clear();
        self.preset = next;
        self.persist_preferences();
        self.request_render(window, cx);
    }

    pub(crate) fn save_user_preset(
        &mut self,
        name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return;
        }
        let mut p = self.preset.clone();
        p.name = trimmed.to_string();
        // Leave id empty so PresetStore assigns a unique UUID-based id (user-<uuid8>).
        p.id = String::new();
        match self.app_state.preset_store.save_user_preset(None, p) {
            Ok(saved) => {
                self.preset = saved.preset.clone();
                self.user_presets = self.app_state.preset_store.list_user_presets();
                self.save_preset_open = false;
                window.focus(&self.focus_handle, cx);
                self.persist_preferences();
                self.show_toast(
                    ToastKind::Success,
                    format!("已保存预设「{}」", saved.preset.name),
                    window,
                    cx,
                );
            }
            Err(err) => {
                self.show_toast(ToastKind::Error, format!("保存失败：{err}"), window, cx);
            }
        }
    }

    pub(crate) fn delete_user_preset(
        &mut self,
        storage_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match self.app_state.preset_store.delete_user_preset(storage_id) {
            Ok(()) => {
                self.user_presets = self.app_state.preset_store.list_user_presets();
                self.show_toast(ToastKind::Info, "已删除个人预设", window, cx);
            }
            Err(err) => {
                self.show_toast(ToastKind::Error, format!("删除失败：{err}"), window, cx);
            }
        }
    }

    pub(crate) fn copy_share_code(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match encode_share_code(&self.preset) {
            Ok(code) => {
                cx.write_to_clipboard(ClipboardItem::new_string(code));
                self.show_toast(
                    ToastKind::Success,
                    "已复制 TWINSUB2: 分享码到剪贴板",
                    window,
                    cx,
                );
            }
            Err(err) => {
                self.show_toast(ToastKind::Error, format!("生成失败：{err}"), window, cx);
            }
        }
    }

    pub(crate) fn import_preset_from_text(
        &mut self,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if text.trim().is_empty() {
            return;
        }
        match self.app_state.preset_store.import_preset_text(text) {
            Ok((p, diags)) => {
                let msg = if diags.is_empty() {
                    format!("已导入预设「{}」", p.name)
                } else {
                    format!("已兼容迁移 v1 预设「{}」", p.name)
                };
                self.import_preset_open = false;
                self.import_preset_input
                    .update(cx, |inp, cx| inp.set_content("", cx));
                window.focus(&self.focus_handle, cx);
                self.apply_preset(p, true, window, cx);
                self.show_toast(ToastKind::Success, msg, window, cx);
            }
            Err(err) => {
                self.show_toast(ToastKind::Error, format!("导入失败：{err}"), window, cx);
            }
        }
    }

    pub(crate) fn import_preset_file_dialog(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let task = cx.background_executor().spawn(async move {
            rfd::FileDialog::new()
                .set_title("选择预设 JSON 文件")
                .add_filter("JSON 预设", &["json"])
                .pick_file()
        });
        cx.spawn_in(window, async move |this, cx| {
            let Some(path) = task.await else { return };
            let _ = cx.update(|window, app| {
                let Some(entity) = this.upgrade() else { return };
                entity.update(app, |view, cx| {
                    match import_preset_file(&path.display().to_string(), &view.app_state) {
                        Ok(res) => {
                            let msg = if res.diagnostics.is_empty() {
                                format!("已导入预设「{}」", res.preset.name)
                            } else {
                                format!("已兼容迁移 v1 预设「{}」", res.preset.name)
                            };
                            view.import_preset_open = false;
                            view.apply_preset(res.preset, true, window, cx);
                            view.show_toast(ToastKind::Success, msg, window, cx);
                        }
                        Err(err) => {
                            view.show_toast(
                                ToastKind::Error,
                                format!("导入失败：{err}"),
                                window,
                                cx,
                            );
                        }
                    }
                });
            });
        })
        .detach();
    }

    pub(crate) fn dismiss_missing_fonts(&mut self, cx: &mut Context<Self>) {
        self.dismissed_missing_key = self.missing_fonts.join("|");
        self.missing_fonts.clear();
        cx.notify();
    }

    pub(crate) fn refresh_fonts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let app_state = Arc::clone(&self.app_state);
        let task = cx
            .background_executor()
            .spawn(async move { refresh_system_fonts(&app_state) });
        cx.spawn_in(window, async move |this, cx| {
            let res = task.await;
            let _ = cx.update(|window, app| {
                let Some(entity) = this.upgrade() else { return };
                entity.update(app, |view, cx| match res {
                    Ok(families) => {
                        let cnt = families.len();
                        view.system_fonts = families;
                        view.dismissed_missing_key.clear();
                        view.show_toast(
                            ToastKind::Success,
                            format!("已热刷新系统字体（{cnt} 个字体族）"),
                            window,
                            cx,
                        );
                        view.request_render(window, cx);
                    }
                    Err(err) => {
                        view.show_toast(ToastKind::Error, format!("刷新失败：{err}"), window, cx);
                    }
                });
            });
        })
        .detach();
    }

    pub(crate) fn step_event(
        &mut self,
        delta: isize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(file) = self.active_file() else {
            return;
        };
        if file.events.is_empty() {
            return;
        }
        let cur = file
            .events
            .iter()
            .position(|e| e.id == self.active_event_id)
            .unwrap_or(0) as isize;
        let next_idx = (cur + delta).clamp(0, file.events.len() as isize - 1) as usize;
        let next_id = file.events[next_idx].id;
        if next_id != self.active_event_id {
            self.active_event_id = next_id;
            self.request_render(window, cx);
        }
    }

    pub(crate) fn select_file(
        &mut self,
        file_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let fid = file_id.to_string();
        match select_and_load_file(&fid, &self.app_state) {
            Ok(summary) => {
                self.active_event_id = summary.events.first().map(|e| e.id).unwrap_or(1);
                self.active_file_id = summary.id.clone();
                self.sync_file_summary(summary);
                self.dismissed_missing_key.clear();
                self.request_render(window, cx);
            }
            Err(err) => {
                if let Some(slot) = self.files.iter_mut().find(|f| f.id == fid) {
                    slot.load_error = Some(err.clone());
                }
                self.show_toast(ToastKind::Error, format!("加载失败：{err}"), window, cx);
            }
        }
    }

    pub(crate) fn remove_file(
        &mut self,
        file_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Ok(mut ws) = self.app_state.workspace.lock() {
            ws.remove_file(file_id);
        }
        self.files.retain(|f| f.id != file_id);
        if self.active_file_id == file_id {
            if let Some(first) = self.files.first() {
                let next_id = first.id.clone();
                self.select_file(&next_id, window, cx);
            } else {
                self.active_file_id.clear();
                self.request_render(window, cx);
            }
        } else {
            cx.notify();
        }
    }

    pub(crate) fn toggle_style_scope(
        &mut self,
        style_name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(f) = self.files.iter_mut().find(|f| f.id == self.active_file_id) {
            if let Some(pos) = f.selected_styles.iter().position(|s| s == style_name) {
                f.selected_styles.remove(pos);
            } else {
                f.selected_styles.push(style_name.to_string());
            }
        }
        self.persist_active_scope();
        self.request_render(window, cx);
    }

    pub(crate) fn apply_recommended_styles(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(f) = self.files.iter_mut().find(|f| f.id == self.active_file_id) {
            f.selected_styles = f
                .style_recommendations
                .iter()
                .filter(|r| r.recommended)
                .map(|r| r.style_name.clone())
                .collect();
        }
        self.persist_active_scope();
        self.request_render(window, cx);
    }

    pub(crate) fn select_all_styles(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(f) = self.files.iter_mut().find(|f| f.id == self.active_file_id) {
            f.selected_styles = f
                .style_recommendations
                .iter()
                .map(|r| r.style_name.clone())
                .collect();
        }
        self.persist_active_scope();
        self.request_render(window, cx);
    }

    pub(crate) fn clear_selected_styles(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(f) = self.files.iter_mut().find(|f| f.id == self.active_file_id) {
            f.selected_styles.clear();
        }
        self.persist_active_scope();
        self.request_render(window, cx);
    }

    pub(crate) fn toggle_force_mode(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(f) = self.files.iter_mut().find(|f| f.id == self.active_file_id) {
            f.mode = if f.mode == TransformMode::Force {
                TransformMode::Normal
            } else {
                TransformMode::Force
            };
        }
        self.persist_active_scope();
        self.request_render(window, cx);
    }

    pub(crate) fn toggle_event_excluded(
        &mut self,
        event_id: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(f) = self.files.iter_mut().find(|f| f.id == self.active_file_id) {
            if let Some(ev) = f.events.iter_mut().find(|e| e.id == event_id) {
                ev.excluded = !ev.excluded;
            }
        }
        self.persist_active_scope();
        self.request_render(window, cx);
    }

    pub(crate) fn cycle_event_order_override(
        &mut self,
        event_id: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(f) = self.files.iter_mut().find(|f| f.id == self.active_file_id) {
            if let Some(ev) = f.events.iter_mut().find(|e| e.id == event_id) {
                ev.order_override = match ev.order_override {
                    None => Some(true),
                    Some(true) => Some(false),
                    Some(false) => None,
                };
            }
        }
        self.persist_active_scope();
        self.request_render(window, cx);
    }

    pub(crate) fn set_lang_font(
        &mut self,
        is_zh: bool,
        font: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.undo_stack.push(self.preset.clone());
        if is_zh {
            self.preset.chinese.font = font;
        } else {
            self.preset.english.font = font;
        }
        self.font_picker_open = false;
        self.font_query.clear();
        self.font_search_input
            .update(cx, |inp, cx| inp.set_content("", cx));
        window.focus(&self.focus_handle, cx);
        self.request_render(window, cx);
    }

    pub(crate) fn toggle_lang_bold(
        &mut self,
        is_zh: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.undo_stack.push(self.preset.clone());
        if is_zh {
            self.preset.chinese.bold = !self.preset.chinese.bold;
        } else {
            self.preset.english.bold = !self.preset.english.bold;
        }
        self.request_render(window, cx);
    }

    pub(crate) fn toggle_lang_italic(
        &mut self,
        is_zh: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.undo_stack.push(self.preset.clone());
        if is_zh {
            self.preset.chinese.italic = !self.preset.chinese.italic;
        } else {
            self.preset.english.italic = !self.preset.english.italic;
        }
        self.request_render(window, cx);
    }

    pub(crate) fn set_chinese_first(
        &mut self,
        zh_first: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.preset.layout.chinese_first != zh_first {
            self.undo_stack.push(self.preset.clone());
            self.preset.layout.chinese_first = zh_first;
            self.request_render(window, cx);
        }
    }

    pub(crate) fn toggle_background_box(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.undo_stack.push(self.preset.clone());
        self.preset.layout.background_box.enabled = !self.preset.layout.background_box.enabled;
        self.request_render(window, cx);
    }

    pub(crate) fn set_output_mode(
        &mut self,
        mode: OutputMode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.preset.layout.output_mode != mode {
            self.undo_stack.push(self.preset.clone());
            self.preset.layout.output_mode = mode;
            self.request_render(window, cx);
        }
    }

    pub(crate) fn begin_numeric_edit(
        &mut self,
        id: SliderId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let val = id.get(&self.preset);
        let text = if id.step() < 1.0 {
            format!("{val:.1}")
        } else {
            format!("{val:.0}")
        };
        self.editing_slider = Some(id);
        self.numeric_edit_input.update(cx, |inp, cx| {
            inp.set_content(text, cx);
            inp.focus(window, cx);
        });
        cx.notify();
    }

    pub(crate) fn close_color_picker(&mut self, window: &mut Window) {
        self.active_color_picker = None;
        if let Some(old) = self.color_sv_image.take() {
            let _ = window.drop_image(old);
        }
    }

    pub(crate) fn toggle_color_picker(
        &mut self,
        target: ColorTarget,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.active_color_picker == Some(target) {
            self.close_color_picker(window);
            cx.notify();
            return;
        }
        self.font_picker_open = false;
        self.editing_slider = None;
        self.active_color_picker = Some(target);
        let hex = target.get_hex(&self.preset).to_string();
        let (r, g, b) = parse_hex_rgb(&hex).unwrap_or((255, 255, 255));
        let (h, _, _) = rgb_to_hsv(r, g, b);
        self.color_picker_hue = h;
        if let Some(sv) = build_color_sv_image(h) {
            if let Some(old) = self.color_sv_image.replace(sv) {
                let _ = window.drop_image(old);
            }
        }
        self.hex_color_input
            .update(cx, |inp, cx| inp.set_content(hex, cx));
        cx.notify();
    }

    pub(crate) fn set_color_hex(
        &mut self,
        target: ColorTarget,
        hex: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let upper = hex.to_ascii_uppercase();
        if target.get_hex(&self.preset) != upper {
            self.undo_stack.push(self.preset.clone());
            target.set_hex(&mut self.preset, upper.clone());
            if let Some((r, g, b)) = parse_hex_rgb(&upper) {
                let (h, _, _) = rgb_to_hsv(r, g, b);
                self.color_picker_hue = h;
                if self.active_color_picker == Some(target) {
                    if let Some(sv) = build_color_sv_image(h) {
                        if let Some(old) = self.color_sv_image.replace(sv) {
                            let _ = window.drop_image(old);
                        }
                    }
                    self.hex_color_input
                        .update(cx, |inp, cx| inp.set_content(upper, cx));
                }
            }
            self.request_render(window, cx);
        }
    }

    fn set_color_hex_keep_input(
        &mut self,
        target: ColorTarget,
        hex: String,
        hue: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if target.get_hex(&self.preset) != hex {
            self.undo_stack.push(self.preset.clone());
            target.set_hex(&mut self.preset, hex);
            self.color_picker_hue = hue;
            if let Some(sv) = build_color_sv_image(hue) {
                if let Some(old) = self.color_sv_image.replace(sv) {
                    let _ = window.drop_image(old);
                }
            }
            self.request_render(window, cx);
        }
    }

    pub(crate) fn update_color_sv_from_pos(
        &mut self,
        target: ColorTarget,
        pos: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(bounds) = *self.color_sv_bounds.borrow() else {
            return;
        };
        let s = ((pos.x.as_f32() - bounds.left().as_f32()) / bounds.size.width.as_f32().max(1.0))
            .clamp(0.0, 1.0);
        let v = (1.0
            - (pos.y.as_f32() - bounds.top().as_f32()) / bounds.size.height.as_f32().max(1.0))
        .clamp(0.0, 1.0);
        let (r, g, b) = hsv_to_rgb(self.color_picker_hue, s, v);
        let hex = rgb_to_hex(r, g, b);
        target.set_hex(&mut self.preset, hex.clone());
        self.hex_color_input
            .update(cx, |inp, cx| inp.set_content(hex, cx));
        cx.notify();
        self.request_render(window, cx);
    }

    pub(crate) fn update_color_hue_from_x(
        &mut self,
        target: ColorTarget,
        x: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(bounds) = *self.color_hue_bounds.borrow() else {
            return;
        };
        let ratio = ((x.as_f32() - bounds.left().as_f32()) / bounds.size.width.as_f32().max(1.0))
            .clamp(0.0, 1.0);
        let h = ratio * 360.0;
        self.color_picker_hue = h;
        let (r, g, b) = parse_hex_rgb(target.get_hex(&self.preset)).unwrap_or((255, 255, 255));
        let (_, s, v) = rgb_to_hsv(r, g, b);
        let (nr, ng, nb) = hsv_to_rgb(h, s, v);
        let hex = rgb_to_hex(nr, ng, nb);
        target.set_hex(&mut self.preset, hex.clone());
        if let Some(sv) = build_color_sv_image(h) {
            if let Some(old) = self.color_sv_image.replace(sv) {
                let _ = window.drop_image(old);
            }
        }
        self.hex_color_input
            .update(cx, |inp, cx| inp.set_content(hex, cx));
        cx.notify();
        self.request_render(window, cx);
    }

    pub(crate) fn update_slider_from_x(
        &mut self,
        id: SliderId,
        x: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(bounds) = self.slider_bounds.borrow().get(&id).copied() else {
            return;
        };
        let ratio = ((x.as_f32() - bounds.left().as_f32()) / bounds.size.width.as_f32().max(1.0))
            .clamp(0.0, 1.0);
        let (min_v, max_v) = id.range();
        let next = id.quantize(min_v + ratio * (max_v - min_v));
        if (id.get(&self.preset) - next).abs() > 0.001 {
            id.set(&mut self.preset, next);
            cx.notify();
            self.request_render(window, cx);
        }
    }

    fn handle_drag_move(
        &mut self,
        ev: &MouseMoveEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(drag) = self.dragging.clone() else {
            return;
        };
        match drag {
            DragInteraction::Slider { id, .. } => {
                self.update_slider_from_x(id, ev.position.x, window, cx);
            }
            DragInteraction::MarginBottom {
                start_y,
                start_margin,
                stage_height,
                ..
            } => {
                let scale_y =
                    self.preset.reference_canvas.height.max(1) as f32 / stage_height.max(1.0);
                let delta = (start_y - ev.position.y.as_f32()) * scale_y;
                let next = (start_margin + delta).round().clamp(0.0, 300.0);
                if (self.preset.layout.margin_bottom - next).abs() > 0.5 {
                    self.preset.layout.margin_bottom = next;
                    cx.notify();
                    self.request_render(window, cx);
                }
            }
            DragInteraction::SplitHandle => {
                if let Some(bounds) = *self.stage_box_bounds.borrow() {
                    let pct = ((ev.position.x.as_f32() - bounds.left().as_f32())
                        / bounds.size.width.as_f32().max(1.0))
                        * 100.0;
                    self.split_pct = pct.clamp(4.0, 96.0);
                    cx.notify();
                }
            }
            DragInteraction::ColorSv { target, .. } => {
                self.update_color_sv_from_pos(target, ev.position, window, cx);
            }
            DragInteraction::ColorHue { target, .. } => {
                self.update_color_hue_from_x(target, ev.position.x, window, cx);
            }
            DragInteraction::Scrollbar {
                target,
                start_y,
                start_offset_y,
                usable_track_h,
                max_scroll,
            } => {
                let dy = ev.position.y.as_f32() - start_y;
                let next_y = (start_offset_y - (dy / usable_track_h.max(1.0)) * max_scroll)
                    .clamp(-max_scroll, 0.0);
                self.scroll_handle_for(target)
                    .set_offset(point(px(0.), px(next_y)));
                cx.notify();
            }
        }
    }

    fn finish_drag(&mut self, cx: &mut Context<Self>) {
        if let Some(drag) = self.dragging.take() {
            let maybe_prev = match drag {
                DragInteraction::Slider { start_preset, .. }
                | DragInteraction::MarginBottom { start_preset, .. }
                | DragInteraction::ColorSv { start_preset, .. }
                | DragInteraction::ColorHue { start_preset, .. } => Some(start_preset),
                DragInteraction::SplitHandle | DragInteraction::Scrollbar { .. } => None,
            };
            if let Some(prev) = maybe_prev
                && prev != self.preset
            {
                self.undo_stack.push(prev);
            }
            cx.notify();
        }
    }

    pub(crate) fn handle_external_drop(
        &mut self,
        paths: &[PathBuf],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if paths.is_empty() {
            return;
        }
        let mut non_images = Vec::new();
        for p in paths {
            let ext = p
                .extension()
                .and_then(|e| e.to_str())
                .map(|s| s.to_ascii_lowercase());
            if matches!(
                ext.as_deref(),
                Some("png" | "jpg" | "jpeg" | "webp" | "bmp")
            ) {
                self.custom_backdrop_path = Some(p.clone());
                self.backdrop = BackdropKind::Custom;
                self.show_toast(ToastKind::Success, "已切换自定义电影底图", window, cx);
            } else {
                non_images.push(p.display().to_string());
            }
        }
        if non_images.is_empty() {
            return;
        }

        let cls = classify_dropped_paths(non_images);
        if !cls.subtitle_files.is_empty() {
            let is_pair = cls.subtitle_files.len() == 2;
            let pair = if is_pair {
                Some((cls.subtitle_files[0].clone(), cls.subtitle_files[1].clone()))
            } else {
                None
            };
            self.add_subtitle_paths(cls.subtitle_files, window, cx);
            if let Some(p) = pair {
                self.merge_suggestion = Some(p);
                cx.notify();
            }
        }
        if let Some(folder) = cls.folders.into_iter().next() {
            self.start_folder_scan(PathBuf::from(folder), window, cx);
        }
        if !cls.mkv_files.is_empty() {
            self.show_toast(
                ToastKind::Info,
                format!(
                    "已检测到 {} 个 MKV 文件（抽取弹窗将在 Phase 3 接入）",
                    cls.mkv_files.len()
                ),
                window,
                cx,
            );
        }
    }

    fn add_subtitle_paths(
        &mut self,
        paths: Vec<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match open_subtitle_files(paths, &self.app_state) {
            Ok(res) => {
                if let Some(first) = res.added.first() {
                    self.active_file_id = first.id.clone();
                    self.active_event_id = first.events.first().map(|e| e.id).unwrap_or(1);
                }
                let added_cnt = res.added.len();
                for f in res.added {
                    self.files.push(f);
                }
                if !res.errors.is_empty() {
                    self.show_toast(
                        ToastKind::Error,
                        format!("部分文件解析失败：{}", res.errors[0]),
                        window,
                        cx,
                    );
                } else if added_cnt > 0 {
                    self.show_toast(
                        ToastKind::Success,
                        format!("已添加 {added_cnt} 份字幕"),
                        window,
                        cx,
                    );
                }
                self.request_render(window, cx);
            }
            Err(err) => {
                self.show_toast(ToastKind::Error, format!("打开失败：{err}"), window, cx);
            }
        }
    }

    fn start_folder_scan(&mut self, root: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let Some(cancel_flag) = self.app_state.scan_cancel.try_begin() else {
            self.show_toast(ToastKind::Info, "已有文件夹扫描正在进行中", window, cx);
            return;
        };
        self.scanning = true;
        self.scan_progress = Some(ScanProgress::default());
        cx.notify();

        let slot = Arc::clone(&self.app_state.scan_cancel);
        let root_for_task = root.clone();
        let progress_shared = Arc::new(Mutex::new(ScanProgress::default()));
        let progress_writer = Arc::clone(&progress_shared);
        let task = cx.background_executor().spawn(async move {
            let scan = scan_subtitle_files_with_options(
                &root_for_task,
                ScanOptions { include_mkv: true },
                Some(&cancel_flag),
                move |p| {
                    if let Ok(mut guard) = progress_writer.lock() {
                        *guard = p;
                    }
                },
            );
            slot.finish();
            (root_for_task, scan)
        });

        let progress_reader = Arc::clone(&progress_shared);
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(120))
                    .await;
                let snap = progress_reader.lock().ok().map(|g| *g);
                let mut keep_going = false;
                let _ = cx.update(|_, app| {
                    if let Some(entity) = this.upgrade() {
                        entity.update(app, |view, cx| {
                            if view.scanning {
                                keep_going = true;
                                if let Some(p) = snap {
                                    view.scan_progress = Some(p);
                                }
                                cx.notify();
                            }
                        });
                    }
                });
                if !keep_going {
                    break;
                }
            }
        })
        .detach();

        cx.spawn_in(window, async move |this, cx| {
            let (base_dir, scan) = task.await;
            let _ = cx.update(|window, app| {
                let Some(entity) = this.upgrade() else { return };
                entity.update(app, |view, cx| {
                    view.scanning = false;
                    view.scan_progress = None;
                    let mut added_cnt = 0usize;
                    if let Ok(mut ws) = view.app_state.workspace.lock() {
                        for p in scan.files {
                            if let Some(summary) =
                                ws.enqueue_lazy_disk_file(p, Some(base_dir.clone()))
                            {
                                view.files.push(summary);
                                added_cnt += 1;
                            }
                        }
                    }
                    let mkv_cnt = scan.mkv_files.len();
                    if scan.cancelled {
                        view.show_toast(
                            ToastKind::Info,
                            format!("扫描已取消，已入队 {added_cnt} 份字幕"),
                            window,
                            cx,
                        );
                    } else if mkv_cnt > 0 {
                        view.show_toast(
                            ToastKind::Success,
                            format!("已入队 {added_cnt} 份字幕（另发现 {mkv_cnt} 个 MKV）"),
                            window,
                            cx,
                        );
                    } else {
                        view.show_toast(
                            ToastKind::Success,
                            format!("扫描完成，已入队 {added_cnt} 份字幕（懒加载）"),
                            window,
                            cx,
                        );
                    }
                    cx.notify();
                });
            });
        })
        .detach();
    }

    pub(crate) fn open_files_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let task = cx.background_executor().spawn(async move {
            rfd::FileDialog::new()
                .set_title("打开字幕文件")
                .add_filter("字幕与 MKV", &["ass", "ssa", "srt", "vtt", "mkv"])
                .pick_files()
        });
        cx.spawn_in(window, async move |this, cx| {
            let Some(paths) = task.await else { return };
            let _ = cx.update(|window, app| {
                let Some(entity) = this.upgrade() else { return };
                entity.update(app, |view, cx| {
                    view.handle_external_drop(&paths, window, cx);
                });
            });
        })
        .detach();
    }

    pub(crate) fn open_folder_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let task = cx.background_executor().spawn(async move {
            rfd::FileDialog::new()
                .set_title("选择字幕文件夹")
                .pick_folder()
        });
        cx.spawn_in(window, async move |this, cx| {
            let Some(dir) = task.await else { return };
            let _ = cx.update(|window, app| {
                let Some(entity) = this.upgrade() else { return };
                entity.update(app, |view, cx| {
                    view.start_folder_scan(dir, window, cx);
                });
            });
        })
        .detach();
    }

    pub(crate) fn open_custom_backdrop_dialog(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let task = cx.background_executor().spawn(async move {
            rfd::FileDialog::new()
                .set_title("选择自定义预览底图")
                .add_filter("图片", &["png", "jpg", "jpeg", "webp", "bmp"])
                .pick_file()
        });
        cx.spawn_in(window, async move |this, cx| {
            let Some(path) = task.await else { return };
            let _ = cx.update(|window, app| {
                let Some(entity) = this.upgrade() else { return };
                entity.update(app, |view, cx| {
                    view.custom_backdrop_path = Some(path);
                    view.backdrop = BackdropKind::Custom;
                    view.show_toast(ToastKind::Success, "已切换自定义电影底图", window, cx);
                });
            });
        })
        .detach();
    }

    pub(crate) fn export_single_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(file) = self.active_file().cloned() else {
            return;
        };
        if file.is_demo {
            self.show_toast(
                ToastKind::Info,
                "演示字幕仅用于预览体验，请先拖入您的真实字幕文件",
                window,
                cx,
            );
            return;
        }
        let stem = PathBuf::from(&file.file_name)
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "subtitle".to_string());
        let default_name = format!("{stem}.twinsub.ass");
        let parent = file
            .path
            .as_deref()
            .and_then(|p| std::path::Path::new(p).parent())
            .map(|p| p.to_path_buf());

        let task = cx.background_executor().spawn(async move {
            let mut dlg = rfd::FileDialog::new()
                .set_title("导出 ASS 字幕")
                .add_filter("ASS 字幕", &["ass"])
                .set_file_name(default_name);
            if let Some(dir) = parent {
                dlg = dlg.set_directory(dir);
            }
            dlg.save_file()
        });

        self.exporting = true;
        cx.notify();
        let file_id = file.id;
        let preset = self.preset.clone();
        let app_state = Arc::clone(&self.app_state);

        cx.spawn_in(window, async move |this, cx| {
            let target = task.await;
            let _ = cx.update(|window, app| {
                let Some(entity) = this.upgrade() else { return };
                entity.update(app, |view, cx| {
                    view.exporting = false;
                    let Some(out_path) = target else {
                        cx.notify();
                        return;
                    };
                    match export_single_ass(
                        &file_id,
                        preset,
                        Some(out_path.display().to_string()),
                        &app_state,
                    ) {
                        Ok(res) => {
                            view.show_toast(
                                ToastKind::Success,
                                format!(
                                    "已导出（{} 条已美化，{} 条受保护）→ {}",
                                    res.transformed_events, res.protected_events, res.output_path
                                ),
                                window,
                                cx,
                            );
                        }
                        Err(err) => {
                            view.show_toast(
                                ToastKind::Error,
                                format!("导出失败：{err}"),
                                window,
                                cx,
                            );
                        }
                    }
                });
            });
        })
        .detach();
    }
}

impl Render for TwinSubApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = ThemePalette::for_mode(self.theme);
        let (box_w, box_h, target_rw, target_rh) = self.current_stage_metrics(window);
        if self.last_render_size != (0, 0)
            && ((target_rw as i32 - self.last_render_size.0 as i32).abs() > 8
                || (target_rh as i32 - self.last_render_size.1 as i32).abs() > 8)
        {
            self.request_render(window, cx);
        }

        let scroll_checks: [(ScrollHandle, f32, f32); 5] = [
            (
                self.queue_scroll.clone(),
                self.queue_scroll.max_offset().y.as_f32(),
                self.queue_scroll.bounds().size.height.as_f32(),
            ),
            (
                self.style_scroll.clone(),
                self.style_scroll.max_offset().y.as_f32(),
                self.style_scroll.bounds().size.height.as_f32(),
            ),
            (
                self.right_scroll.clone(),
                self.right_scroll.max_offset().y.as_f32(),
                self.right_scroll.bounds().size.height.as_f32(),
            ),
            (
                self.font_scroll.clone(),
                self.font_scroll.max_offset().y.as_f32(),
                self.font_scroll.bounds().size.height.as_f32(),
            ),
            (
                self.review_scroll.clone(),
                self.review_scroll.max_offset().y.as_f32(),
                self.review_scroll.bounds().size.height.as_f32(),
            ),
        ];
        let weak_for_sync = cx.entity().downgrade();
        let weak_for_move = cx.entity().downgrade();
        let weak_for_up = cx.entity().downgrade();

        div()
            .key_context("TwinSubWorkbench")
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(|this, _: &UndoAction, window, cx| {
                if this.any_text_input_focused(window, cx) {
                    return;
                }
                this.perform_undo(window, cx);
            }))
            .on_action(cx.listener(|this, _: &RedoAction, window, cx| {
                if this.any_text_input_focused(window, cx) {
                    return;
                }
                this.perform_redo(window, cx);
            }))
            .child(
                canvas(
                    |_, _, _| {},
                    move |_, _, window, cx| {
                        let needs_sync = scroll_checks.iter().any(|(h, prev_max, prev_vp)| {
                            let cur_max = h.max_offset().y.as_f32();
                            let cur_vp = h.bounds().size.height.as_f32();
                            (cur_max - *prev_max).abs() > 0.5 || (cur_vp - *prev_vp).abs() > 0.5
                        });
                        if needs_sync {
                            let weak = weak_for_sync.clone();
                            window.on_next_frame(move |_, app| {
                                if let Some(entity) = weak.upgrade() {
                                    entity.update(app, |_, cx| cx.notify());
                                }
                            });
                        }

                        // Window-level drag capture listeners run in Capture phase independently
                        // of `.occlude()` and hitbox hover state, fixing scrollbar/overlay drags.
                        let weak_move = weak_for_move.clone();
                        window.on_mouse_event(
                            move |ev: &MouseMoveEvent, phase, window, cx| {
                                if phase != DispatchPhase::Capture {
                                    return;
                                }
                                let Some(entity) = weak_move.upgrade() else {
                                    return;
                                };
                                if entity.read(cx).dragging.is_none() {
                                    return;
                                }
                                if ev.pressed_button != Some(MouseButton::Left) {
                                    entity.update(cx, |this, cx| this.finish_drag(cx));
                                } else {
                                    entity.update(cx, |this, cx| {
                                        this.handle_drag_move(ev, window, cx)
                                    });
                                    cx.stop_propagation();
                                }
                            },
                        );

                        let weak_up = weak_for_up.clone();
                        window.on_mouse_event(move |ev: &MouseUpEvent, phase, _window, cx| {
                            if phase != DispatchPhase::Capture || ev.button != MouseButton::Left {
                                return;
                            }
                            let Some(entity) = weak_up.upgrade() else {
                                return;
                            };
                            if entity.read(cx).dragging.is_none() {
                                return;
                            }
                            entity.update(cx, |this, cx| this.finish_drag(cx));
                            cx.stop_propagation();
                        });
                    },
                )
                .absolute()
                .w(px(0.))
                .h(px(0.)),
            )
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .bg(pal.bg_app)
            .text_color(pal.text_primary)
            .child(self.render_topbar(&pal, cx))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_row()
                    .overflow_hidden()
                    .child(self.render_left_panel(&pal, cx))
                    .child(self.render_preview_stage(&pal, box_w, box_h, cx))
                    .child(self.render_right_panel(&pal, cx)),
            )
            // Quick merge suggestion banner when dropping 2 subtitle files
            .when(self.merge_suggestion.is_some(), |el| {
                el.child(
                    div()
                        .absolute()
                        .bottom(px(52.))
                        .right(px(314.))
                        .px(px(12.))
                        .py(px(8.))
                        .rounded_lg()
                        .bg(pal.bg_panel_elevated)
                        .border_1()
                        .border_color(pal.accent_border)
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .text_xs()
                        .text_color(pal.text_primary)
                        .child("检测到同时拖入 2 份字幕")
                        .child(
                            div()
                                .id("merge-banner-cta")
                                .px(px(7.))
                                .py(px(2.))
                                .rounded(px(4.))
                                .bg(pal.accent)
                                .text_color(pal.accent_fg)
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.merge_suggestion = None;
                                    this.show_toast(
                                        ToastKind::Info,
                                        "双文件合轨向导弹窗将在 Phase 3 接入",
                                        window,
                                        cx,
                                    );
                                }))
                                .child("合轨"),
                        )
                        .child(
                            div()
                                .id("merge-banner-dismiss")
                                .text_color(pal.text_muted)
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.merge_suggestion = None;
                                    cx.notify();
                                }))
                                .child("忽略"),
                        ),
                )
            })
            // Global toast pill
            .when_some(self.toast.clone(), |el, toast| {
                let (bg, fg) = match toast.kind {
                    ToastKind::Error => (gpui::rgba(0x7F1D1DF0), gpui::rgb(0xFEF2F2)),
                    ToastKind::Success => (gpui::rgba(0x064E3BF0), gpui::rgb(0xECFDF5)),
                    ToastKind::Info => (gpui::rgba(0x0F172AF0), gpui::rgb(0xF8FAFC)),
                };
                el.child(
                    div()
                        .absolute()
                        .bottom(px(50.))
                        .left(px(250.))
                        .max_w(px(560.))
                        .px(px(14.))
                        .py(px(6.))
                        .rounded_full()
                        .bg(bg)
                        .border_1()
                        .border_color(gpui::rgba(0xFFFFFF26))
                        .text_xs()
                        .text_color(fg)
                        .child(toast.text),
                )
            })
    }
}

fn bind_workbench_keys(cx: &mut App) {
    let ctx = Some("TwinSubWorkbench");
    cx.bind_keys([
        KeyBinding::new("ctrl-z", UndoAction, ctx),
        KeyBinding::new("ctrl-y", RedoAction, ctx),
        KeyBinding::new("ctrl-shift-z", RedoAction, ctx),
        #[cfg(target_os = "macos")]
        KeyBinding::new("cmd-z", UndoAction, ctx),
        #[cfg(target_os = "macos")]
        KeyBinding::new("cmd-shift-z", RedoAction, ctx),
    ]);
}

fn main() {
    application().run(|cx: &mut App| {
        bind_text_input_keys(cx);
        bind_workbench_keys(cx);
        let bounds = Bounds::centered(None, size(px(1140.), px(660.)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(960.), px(580.))),
                titlebar: Some(TitlebarOptions {
                    title: Some("TwinSub v2".into()),
                    ..Default::default()
                }),
                ..Default::default()
            },
            |window, cx| cx.new(|cx| TwinSubApp::new(window, cx)),
        )
        .detach_and_log_err(cx);
        cx.activate(true);
    });
}
