#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod text_input;

use std::cell::RefCell;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use gpui::{
    App, Bounds, Context, Entity, FontWeight, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, ObjectFit, Pixels, RenderImage, SharedString, TitlebarOptions, Window,
    WindowBounds, WindowOptions, canvas, div, img, linear_color_stop, linear_gradient,
    prelude::*, px, relative, rgb, rgba, size,
};
use gpui_platform::application;
use image::{Frame, RgbaImage};
use smallvec::SmallVec;

use twinsub_core::model::ast::EventKind;
use twinsub_core::{
    ConvertOptions, PresetV2, SubtitleDocument, TransformMode, atomic_write_non_overwriting,
    build_micro_ass_for_event, builtin_presets, convert_document, parse_subtitle_bytes,
    parse_subtitle_file,
};
use twinsub_render_client::{
    RenderFrameRequest, RenderWorkerSupervisor, SystemFontIndex, WorkerConfig,
};

use text_input::{TextInput, bind_text_input_keys};

const DEMO_SUBTITLE_ASS: &str = r#"[Script Info]
Title: TwinSub v2 Demo Bilingual Subtitle
ScriptType: v4.00+
WrapStyle: 0
ScaledBorderAndShadow: yes
PlayResX: 1920
PlayResY: 1080

[V4+ Styles]
Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding
Style: Subtitle,Microsoft YaHei,46,&H00E8E8E8,&H000000FF,&H00101010,&H80000000,0,0,0,0,100,100,0,0,1,2,1,2,60,60,40,1
Style: Sign_Top,Arial,36,&H0000E5FF,&H000000FF,&H00000000,&H80000000,-1,0,0,0,100,100,0,0,1,2,0,8,20,20,24,1

[Events]
Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text
Dialogue: 0,0:00:01.00,0:00:05.00,Subtitle,,0,0,0,,有些光要穿越一万年，才能抵达你眼前。\NSome light travels ten thousand years just to reach your eyes.
Dialogue: 0,0:00:05.50,0:00:09.50,Subtitle,,0,0,0,,这是{\i1}真正重要{\i0}的一句话——\NThis is the {\i1}one line{\i0} that truly matters.
Dialogue: 0,0:00:10.00,0:00:13.50,Subtitle,,0,0,0,,{\pos(960,120)}第一幕 · 寂静之海\NACT I · Sea of Tranquility
Dialogue: 0,0:00:14.00,0:00:17.50,Subtitle,,0,0,0,,我们准备好了。\NReady when you are.\N那就出发吧。
Dialogue: 0,0:00:18.00,0:00:21.50,Sign_Top,,0,0,0,,东京 · 新宿\NShinjuku, Tokyo
"#;

const PREVIEW_MAX_W: u32 = 1280;
const PREVIEW_MAX_H: u32 = 720;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SliderKind {
    ZhSize = 0,
    OutlineWidth = 1,
    MarginBottom = 2,
}

impl SliderKind {
    fn range(self) -> (f32, f32) {
        match self {
            SliderKind::ZhSize => (24.0, 96.0),
            SliderKind::OutlineWidth => (0.0, 6.0),
            SliderKind::MarginBottom => (0.0, 200.0),
        }
    }

    fn index(self) -> usize {
        self as usize
    }
}

/// Fit the subtitle `PlayRes` aspect ratio into `(max_w, max_h)` using even dimensions (min 64).
/// `PlayRes` only defines aspect ratio — we do NOT cap rasterization down to `384x288`.
fn fit_aspect_into_box(play_res_x: u32, play_res_y: u32, max_w: u32, max_h: u32) -> (u32, u32) {
    let aspect = (play_res_x.max(1) as f64) / (play_res_y.max(1) as f64);
    let box_aspect = (max_w.max(64) as f64) / (max_h.max(64) as f64);
    let (w, h) = if aspect >= box_aspect {
        let w = max_w as f64;
        (w, w / aspect)
    } else {
        let h = max_h as f64;
        (h * aspect, h)
    };
    let even_max_w = (max_w & !1).max(64);
    let even_max_h = (max_h & !1).max(64);
    let wi = ((w.round() as u32) & !1).clamp(64, even_max_w);
    let hi = ((h.round() as u32) & !1).clamp(64, even_max_h);
    (wi, hi)
}

fn collect_dialogue_ids(doc: &SubtitleDocument) -> Vec<usize> {
    doc.ass
        .events
        .iter()
        .filter(|e| e.kind == EventKind::Dialogue)
        .map(|e| e.id)
        .collect()
}

struct RenderOutput {
    generation: u64,
    width: u32,
    height: u32,
    render_time_us: u64,
    micro_ass_bytes: usize,
    bgra: Vec<u8>,
    missing_fonts: Vec<String>,
    worker_pid: Option<u32>,
    libass_version: Option<u32>,
    recovered_from_crash: bool,
}

struct TwinSubPocView {
    doc: SubtitleDocument,
    file_name: String,
    file_path: Option<PathBuf>,
    selected_styles: Vec<String>,
    dialogue_event_ids: Vec<usize>,
    current_event_idx: usize,

    presets: Vec<PresetV2>,
    active_preset_idx: usize,
    active_preset: PresetV2,

    worker: Arc<Mutex<Option<RenderWorkerSupervisor>>>,
    latest_gen: Arc<AtomicU64>,
    displayed_gen: u64,
    worker_pid: Option<u32>,
    libass_version: Option<u32>,

    preview_image: Option<Arc<RenderImage>>,
    render_time_us: u64,
    render_w: u32,
    render_h: u32,
    micro_ass_bytes: usize,
    missing_fonts: Vec<String>,
    last_error: Option<String>,
    status_note: String,

    slider_bounds: Rc<RefCell<[Option<Bounds<Pixels>>; 3]>>,
    dragging_slider: Option<SliderKind>,

    text_input: Entity<TextInput>,
}

impl TwinSubPocView {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let doc = parse_subtitle_bytes(DEMO_SUBTITLE_ASS.as_bytes(), None, None)
            .expect("Built-in DEMO_SUBTITLE_ASS must parse cleanly");
        let selected_styles = doc.recommended_style_names();
        let dialogue_event_ids = collect_dialogue_ids(&doc);
        let presets = builtin_presets();
        let active_preset = presets[0].clone();
        let (render_w, render_h) = fit_aspect_into_box(
            doc.ass.play_res.effective_x,
            doc.ass.play_res.effective_y,
            PREVIEW_MAX_W,
            PREVIEW_MAX_H,
        );

        let text_input = cx.new(|cx| TextInput::new(cx, "在此输入中英文测试微软拼音 IME..."));

        let worker = Arc::new(Mutex::new(None));
        let latest_gen = Arc::new(AtomicU64::new(0));

        let mut view = Self {
            doc,
            file_name: "演示字幕 · 寂静之海 (双语)".to_string(),
            file_path: None,
            selected_styles,
            dialogue_event_ids,
            current_event_idx: 0,
            presets,
            active_preset_idx: 0,
            active_preset,
            worker,
            latest_gen,
            displayed_gen: 0,
            worker_pid: None,
            libass_version: None,
            preview_image: None,
            render_time_us: 0,
            render_w,
            render_h,
            micro_ass_bytes: 0,
            missing_fonts: Vec::new(),
            last_error: None,
            status_note: "正在初始化 libass Worker...".to_string(),
            slider_bounds: Rc::new(RefCell::new([None, None, None])),
            dragging_slider: None,
            text_input,
        };

        view.request_render(window, cx);
        view
    }

    fn current_event_id(&self) -> Option<usize> {
        self.dialogue_event_ids.get(self.current_event_idx).copied()
    }

    fn request_render(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(event_id) = self.current_event_id() else {
            self.last_error = None;
            self.micro_ass_bytes = 0;
            if let Some(old) = self.preview_image.take() {
                let _ = window.drop_image(old);
            }
            cx.notify();
            return;
        };

        let (width, height) = fit_aspect_into_box(
            self.doc.ass.play_res.effective_x,
            self.doc.ass.play_res.effective_y,
            PREVIEW_MAX_W,
            PREVIEW_MAX_H,
        );
        self.render_w = width;
        self.render_h = height;

        let Some(ev) = self.doc.ass.find_event(event_id) else {
            return;
        };
        let timestamp_ms = (ev.time.start.to_ms() + ev.time.duration_cs() as u64 * 5) as i64;
        let opts = ConvertOptions {
            mode: TransformMode::Normal,
            selected_styles: Some(self.selected_styles.clone()),
            ..ConvertOptions::default()
        };
        let Some(micro) = build_micro_ass_for_event(&self.doc, event_id, &self.active_preset, &opts)
        else {
            self.last_error = Some("生成 Micro-ASS 失败".to_string());
            cx.notify();
            return;
        };

        let generation = self.latest_gen.fetch_add(1, Ordering::SeqCst) + 1;
        let ass_utf8 = micro.ass_text.into_bytes();
        let micro_ass_bytes = micro.byte_len;
        let worker_arc = Arc::clone(&self.worker);
        let latest_gen = Arc::clone(&self.latest_gen);

        let bg_task = cx.background_executor().spawn(async move {
            if generation < latest_gen.load(Ordering::SeqCst) {
                return Ok::<Option<RenderOutput>, String>(None);
            }

            let mut guard = worker_arc
                .lock()
                .map_err(|_| "Worker 锁已损坏".to_string())?;

            if guard.is_none() {
                let config = WorkerConfig {
                    initial_slot_pixels: (PREVIEW_MAX_W as usize) * (PREVIEW_MAX_H as usize),
                    initial_font_index: Some(SystemFontIndex::load_system()),
                    ..WorkerConfig::default()
                };
                let sup = RenderWorkerSupervisor::new(config).map_err(|e| e.to_string())?;
                *guard = Some(sup);
            }

            if generation < latest_gen.load(Ordering::SeqCst) {
                return Ok(None);
            }

            let sup = guard.as_mut().unwrap();
            sup.publish_latest_generation(generation);
            let frame = sup
                .render_frame_dirty_straight_rgba(
                    generation,
                    &RenderFrameRequest {
                        width,
                        height,
                        timestamp_ms,
                        ass_utf8,
                        refresh_fonts: false,
                        crop_rect: None,
                    },
                )
                .map_err(|e| e.to_string())?;

            let worker_pid = sup.worker_pid();
            let libass_version = sup.libass_version();
            drop(guard);

            // GPUI RenderImage expects straight BGRA bytes (channel 0 and 2 swapped from RGBA).
            let full_w = frame.width as usize;
            let full_h = frame.height as usize;
            let mut bgra = vec![0u8; full_w * full_h * 4];
            if let Some(rect) = frame.dirty_rect.filter(|r| !r.is_empty()) {
                let rw = rect.width as usize;
                let rh = rect.height as usize;
                let x0 = rect.x as usize;
                let y0 = rect.y as usize;
                let full_stride = full_w * 4;
                let dirty_stride = rw * 4;
                for dy in 0..rh {
                    if y0 + dy >= full_h {
                        break;
                    }
                    let src_start = dy * dirty_stride;
                    let src_end = src_start + dirty_stride;
                    if src_end > frame.dirty_straight_rgba.len() {
                        break;
                    }
                    let dst_row_start = (y0 + dy) * full_stride + x0 * 4;
                    let copy_w = rw.min(full_w.saturating_sub(x0));
                    for dx in 0..copy_w {
                        let s = src_start + dx * 4;
                        let d = dst_row_start + dx * 4;
                        let r = frame.dirty_straight_rgba[s];
                        let g = frame.dirty_straight_rgba[s + 1];
                        let b = frame.dirty_straight_rgba[s + 2];
                        let a = frame.dirty_straight_rgba[s + 3];
                        bgra[d] = b;
                        bgra[d + 1] = g;
                        bgra[d + 2] = r;
                        bgra[d + 3] = a;
                    }
                }
            }

            Ok(Some(RenderOutput {
                generation: frame.generation,
                width: frame.width,
                height: frame.height,
                render_time_us: frame.render_time_us,
                micro_ass_bytes,
                bgra,
                missing_fonts: frame.missing_fonts,
                worker_pid,
                libass_version,
                recovered_from_crash: frame.recovered_from_crash,
            }))
        });

        cx.spawn_in(window, async move |this, cx| {
            let res = bg_task.await;
            let _ = cx.update(|window, app| {
                let Some(entity) = this.upgrade() else {
                    return;
                };
                entity.update(app, |view, cx| {
                    match res {
                        Ok(Some(out)) => {
                            if out.generation < view.displayed_gen {
                                return;
                            }
                            view.displayed_gen = out.generation;
                            view.render_time_us = out.render_time_us;
                            view.render_w = out.width;
                            view.render_h = out.height;
                            view.micro_ass_bytes = out.micro_ass_bytes;
                            view.missing_fonts = out.missing_fonts;
                            view.worker_pid = out.worker_pid;
                            view.libass_version = out.libass_version;
                            view.last_error = None;
                            if out.recovered_from_crash {
                                view.status_note = "Worker 已崩溃自愈并恢复渲染".to_string();
                            } else if let Some(pid) = out.worker_pid {
                                view.status_note = format!("Worker PID {pid} 运行中");
                            }

                            if let Some(rgba_buf) =
                                RgbaImage::from_raw(out.width, out.height, out.bgra)
                            {
                                let frame = Frame::new(rgba_buf);
                                let new_img = Arc::new(RenderImage::new(SmallVec::from_elem(frame, 1)));
                                if let Some(old_img) = view.preview_image.replace(new_img) {
                                    let _ = window.drop_image(old_img);
                                }
                            }
                            cx.notify();
                        }
                        Ok(None) => {
                            // Superseded by a newer request; keep current frame.
                        }
                        Err(err) => {
                            if !err.contains("superseded") {
                                view.last_error = Some(err);
                                cx.notify();
                            }
                        }
                    }
                });
            });
        })
        .detach();
    }

    fn open_subtitle_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let dialog_task = cx.background_executor().spawn(async move {
            rfd::FileDialog::new()
                .set_title("打开字幕文件")
                .add_filter("字幕文件", &["ass", "ssa", "srt", "vtt"])
                .pick_file()
        });
        cx.spawn_in(window, async move |this, cx| {
            let Some(path) = dialog_task.await else {
                return;
            };
            let _ = cx.update(|window, app| {
                let Some(entity) = this.upgrade() else {
                    return;
                };
                entity.update(app, |view, cx| match parse_subtitle_file(&path, None) {
                    Ok(doc) => {
                        view.file_name = path
                            .file_name()
                            .map(|n| n.to_string_lossy().to_string())
                            .unwrap_or_else(|| path.display().to_string());
                        view.selected_styles = doc.recommended_style_names();
                        view.dialogue_event_ids = collect_dialogue_ids(&doc);
                        view.current_event_idx = 0;
                        view.doc = doc;
                        view.file_path = Some(path);
                        view.status_note = format!("已载入 {}", view.file_name);
                        view.last_error = None;
                        view.request_render(window, cx);
                    }
                    Err(err) => {
                        view.last_error = Some(format!("解析失败: {err}"));
                        cx.notify();
                    }
                });
            });
        })
        .detach();
    }

    fn export_ass_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let default_name = match &self.file_path {
            Some(p) => {
                let stem = p
                    .file_stem()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_else(|| "subtitle".to_string());
                format!("{stem}.twinsub.ass")
            }
            None => "demo.twinsub.ass".to_string(),
        };
        let parent_dir = self
            .file_path
            .as_deref()
            .and_then(Path::parent)
            .map(|p| p.to_path_buf());
        let src_path = self.file_path.clone();

        let dialog_task = cx.background_executor().spawn(async move {
            let mut dialog = rfd::FileDialog::new()
                .set_title("导出 ASS 字幕")
                .add_filter("ASS 字幕", &["ass"])
                .set_file_name(default_name);
            if let Some(parent) = parent_dir {
                dialog = dialog.set_directory(parent);
            }
            dialog.save_file()
        });

        cx.spawn_in(window, async move |this, cx| {
            let Some(target) = dialog_task.await else {
                return;
            };
            let _ = cx.update(|_window, app| {
                let Some(entity) = this.upgrade() else {
                    return;
                };
                entity.update(app, |view, cx| {
                    let opts = ConvertOptions {
                        mode: TransformMode::Normal,
                        selected_styles: Some(view.selected_styles.clone()),
                        ..ConvertOptions::default()
                    };
                    let res = convert_document(&view.doc, &view.active_preset, &opts);
                    let mut protected = HashSet::new();
                    if let Some(src) = src_path {
                        protected.insert(src);
                    }
                    match atomic_write_non_overwriting(&target, res.ass_text.as_bytes(), &protected)
                    {
                        Ok(written) => {
                            let name = written
                                .file_name()
                                .map(|n| n.to_string_lossy().to_string())
                                .unwrap_or_else(|| written.display().to_string());
                            view.status_note = format!(
                                "已导出 {name}（转换 {} 句）",
                                res.stats.transformed_events
                            );
                            view.last_error = None;
                        }
                        Err(err) => {
                            view.last_error = Some(format!("导出失败: {err}"));
                        }
                    }
                    cx.notify();
                });
            });
        })
        .detach();
    }

    fn select_preset(&mut self, idx: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(preset) = self.presets.get(idx) {
            self.active_preset_idx = idx;
            self.active_preset = preset.clone();
            self.status_note = format!("预设: {}", preset.name);
            self.request_render(window, cx);
        }
    }

    fn step_event(&mut self, delta: isize, window: &mut Window, cx: &mut Context<Self>) {
        if self.dialogue_event_ids.is_empty() {
            return;
        }
        let len = self.dialogue_event_ids.len() as isize;
        let next = (self.current_event_idx as isize + delta).clamp(0, len - 1) as usize;
        if next != self.current_event_idx {
            self.current_event_idx = next;
            self.request_render(window, cx);
        }
    }

    fn slider_value(&self, kind: SliderKind) -> f32 {
        match kind {
            SliderKind::ZhSize => self.active_preset.chinese.size,
            SliderKind::OutlineWidth => self.active_preset.chinese.outline_width,
            SliderKind::MarginBottom => self.active_preset.layout.margin_bottom,
        }
    }

    fn update_slider_from_x(
        &mut self,
        kind: SliderKind,
        mouse_x: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(bounds) = self.slider_bounds.borrow()[kind.index()] else {
            return;
        };
        let track_w = bounds.size.width.as_f32().max(1.0);
        let ratio = ((mouse_x.as_f32() - bounds.left().as_f32()) / track_w).clamp(0.0, 1.0);
        let (min_v, max_v) = kind.range();
        let raw = min_v + ratio * (max_v - min_v);
        match kind {
            SliderKind::ZhSize => {
                let v = raw.round().clamp(min_v, max_v);
                if (self.active_preset.chinese.size - v).abs() > 0.01 {
                    self.active_preset.chinese.size = v;
                    self.request_render(window, cx);
                }
            }
            SliderKind::OutlineWidth => {
                let v = (raw * 10.0).round() / 10.0;
                if (self.active_preset.chinese.outline_width - v).abs() > 0.01 {
                    self.active_preset.chinese.outline_width = v;
                    self.request_render(window, cx);
                }
            }
            SliderKind::MarginBottom => {
                let v = raw.round().clamp(min_v, max_v);
                if (self.active_preset.layout.margin_bottom - v).abs() > 0.01 {
                    self.active_preset.layout.margin_bottom = v;
                    self.request_render(window, cx);
                }
            }
        }
    }

    fn render_slider(
        &self,
        kind: SliderKind,
        label: &'static str,
        value_text: String,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let (min_v, max_v) = kind.range();
        let ratio = ((self.slider_value(kind) - min_v) / (max_v - min_v)).clamp(0.0, 1.0);
        let bounds_store = Rc::clone(&self.slider_bounds);
        let idx = kind.index();
        let dragging = self.dragging_slider == Some(kind);

        div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(
                div()
                    .flex()
                    .justify_between()
                    .items_center()
                    .text_xs()
                    .child(div().text_color(rgb(0xB7C0D1)).child(label))
                    .child(
                        div()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(0xE8ECF4))
                            .child(value_text),
                    ),
            )
            .child(
                div()
                    .id(SharedString::from(format!("slider-{idx}")))
                    .relative()
                    .w_full()
                    .h(px(22.))
                    .flex()
                    .items_center()
                    .cursor_pointer()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, ev: &MouseDownEvent, window, cx| {
                            this.dragging_slider = Some(kind);
                            this.update_slider_from_x(kind, ev.position.x, window, cx);
                            cx.notify();
                        }),
                    )
                    // Capture exact window-space track bounds during prepaint.
                    .child(
                        canvas(
                            move |bounds, _window, _cx| {
                                bounds_store.borrow_mut()[idx] = Some(bounds);
                            },
                            |_bounds, _, _window, _cx| {},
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
                            .bg(rgb(0x272E3E))
                            .child(
                                div()
                                    .h_full()
                                    .w(relative(ratio))
                                    .rounded_full()
                                    .bg(rgb(0x5B9BFF)),
                            )
                            .child(
                                div()
                                    .absolute()
                                    .top(px(-4.5))
                                    .left(relative(ratio))
                                    .ml(px(-7.))
                                    .w(px(14.))
                                    .h(px(14.))
                                    .rounded_full()
                                    .bg(if dragging {
                                        rgb(0x9BC2FF)
                                    } else {
                                        rgb(0xE8F0FF)
                                    })
                                    .border_1()
                                    .border_color(rgb(0x3D7AE6)),
                            ),
                    ),
            )
    }
}

impl Render for TwinSubPocView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let total_events = self.dialogue_event_ids.len();
        let current_display_idx = if total_events == 0 {
            0
        } else {
            self.current_event_idx + 1
        };
        let current_ev_info = self
            .current_event_id()
            .and_then(|id| self.doc.ass.find_event(id))
            .map(|ev| {
                (
                    format!("{} → {}", ev.time.start_str(), ev.time.end_str()),
                    ev.style_name.clone(),
                    ev.visible_text(),
                )
            });

        let render_ms = self.render_time_us as f64 / 1000.0;
        let play_res = self.doc.ass.play_res;
        let format_label = format!("{:?}", self.doc.ass.source_format);
        let encoding_label = self.doc.ass.encoding_detected.clone();
        let protected_count = self.doc.protected_event_count();
        let worker_badge = match (self.worker_pid, self.libass_version) {
            (Some(pid), Some(ver)) => {
                let major = (ver >> 28) & 0xF;
                let minor = (ver >> 20) & 0xFF;
                let patch = (ver >> 12) & 0xFF;
                format!("libass {major:x}.{minor:x}.{patch:x} · PID {pid}")
            }
            (Some(pid), None) => format!("Worker PID {pid}"),
            _ => "Worker 启动中...".to_string(),
        };

        let ime_len = self.text_input.read(cx).content().chars().count();
        let ime_composing = self.text_input.read(cx).is_composing();
        let zh_size_val = self.active_preset.chinese.size;
        let outline_val = self.active_preset.chinese.outline_width;
        let margin_val = self.active_preset.layout.margin_bottom;

        div()
            .size_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .bg(rgb(0x0D1017))
            .text_color(rgb(0xE8ECF4))
            .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, window, cx| {
                if let Some(kind) = this.dragging_slider {
                    this.update_slider_from_x(kind, ev.position.x, window, cx);
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _: &MouseUpEvent, _window, cx| {
                    if this.dragging_slider.take().is_some() {
                        cx.notify();
                    }
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _: &MouseUpEvent, _window, cx| {
                    if this.dragging_slider.take().is_some() {
                        cx.notify();
                    }
                }),
            )
            // Top bar
            .child(
                div()
                    .h(px(40.))
                    .flex_shrink_0()
                    .px(px(14.))
                    .flex()
                    .items_center()
                    .justify_between()
                    .bg(rgb(0x131722))
                    .border_b_1()
                    .border_color(rgb(0x232938))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.))
                            .child(
                                div()
                                    .px(px(8.))
                                    .py(px(2.))
                                    .rounded_md()
                                    .bg(rgba(0x5B9BFF26))
                                    .border_1()
                                    .border_color(rgba(0x5B9BFF55))
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(0x8BBAFF))
                                    .child("TwinSub v2 PoC"),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(0xE8ECF4))
                                    .child("GPUI 0.3.0 原生渲染验证"),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.))
                            .text_xs()
                            .text_color(rgb(0x909BB0))
                            .child(worker_badge)
                            .child(
                                div()
                                    .px(px(7.))
                                    .py(px(2.))
                                    .rounded_md()
                                    .bg(rgb(0x1A2030))
                                    .text_color(rgb(0xB7C0D1))
                                    .child(format!("{}×{}", play_res.effective_x, play_res.effective_y)),
                            ),
                    ),
            )
            // Main 3-column workspace
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_row()
                    .overflow_hidden()
                    // Left panel (~230px)
                    .child(
                        div()
                            .w(px(230.))
                            .flex_shrink_0()
                            .h_full()
                            .p(px(12.))
                            .flex()
                            .flex_col()
                            .gap(px(12.))
                            .bg(rgb(0x121620))
                            .border_r_1()
                            .border_color(rgb(0x232938))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(6.))
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(rgb(0x8892A6))
                                            .child("当前字幕"),
                                    )
                                    .child(
                                        div()
                                            .p(px(10.))
                                            .rounded_lg()
                                            .bg(rgb(0x181D2B))
                                            .border_1()
                                            .border_color(rgb(0x272F42))
                                            .flex()
                                            .flex_col()
                                            .gap(px(5.))
                                            .child(
                                                div()
                                                    .text_sm()
                                                    .font_weight(FontWeight::MEDIUM)
                                                    .text_color(rgb(0xEEF2F8))
                                                    .child(self.file_name.clone()),
                                            )
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .text_color(rgb(0x8E99AD))
                                                    .child(format!(
                                                        "{format_label} · {encoding_label}"
                                                    )),
                                            )
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .text_color(rgb(0x8E99AD))
                                                    .child(format!(
                                                        "PlayRes: {}×{} · 保护 {protected_count}",
                                                        play_res.effective_x, play_res.effective_y
                                                    )),
                                            ),
                                    ),
                            )
                            .child(
                                div()
                                    .id("btn-open")
                                    .w_full()
                                    .h(px(34.))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .rounded_md()
                                    .bg(rgb(0x22304C))
                                    .border_1()
                                    .border_color(rgb(0x365180))
                                    .text_sm()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(rgb(0xD8E7FF))
                                    .cursor_pointer()
                                    .hover(|s| s.bg(rgb(0x2B3D60)))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.open_subtitle_dialog(window, cx);
                                    }))
                                    .child("打开字幕"),
                            )
                            // Event navigation
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(8.))
                                    .child(
                                        div()
                                            .flex()
                                            .justify_between()
                                            .items_center()
                                            .text_xs()
                                            .child(
                                                div()
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(rgb(0x8892A6))
                                                    .child("预览台词"),
                                            )
                                            .child(
                                                div()
                                                    .text_color(rgb(0x7DAEFF))
                                                    .font_weight(FontWeight::MEDIUM)
                                                    .child(format!(
                                                        "{current_display_idx} / {total_events}"
                                                    )),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .gap(px(8.))
                                            .child(
                                                div()
                                                    .id("btn-prev")
                                                    .flex_1()
                                                    .h(px(30.))
                                                    .flex()
                                                    .items_center()
                                                    .justify_center()
                                                    .rounded_md()
                                                    .bg(rgb(0x1B2130))
                                                    .border_1()
                                                    .border_color(rgb(0x2C3448))
                                                    .text_xs()
                                                    .cursor_pointer()
                                                    .hover(|s| s.bg(rgb(0x252D40)))
                                                    .on_click(cx.listener(|this, _, window, cx| {
                                                        this.step_event(-1, window, cx);
                                                    }))
                                                    .child("上一句"),
                                            )
                                            .child(
                                                div()
                                                    .id("btn-next")
                                                    .flex_1()
                                                    .h(px(30.))
                                                    .flex()
                                                    .items_center()
                                                    .justify_center()
                                                    .rounded_md()
                                                    .bg(rgb(0x1B2130))
                                                    .border_1()
                                                    .border_color(rgb(0x2C3448))
                                                    .text_xs()
                                                    .cursor_pointer()
                                                    .hover(|s| s.bg(rgb(0x252D40)))
                                                    .on_click(cx.listener(|this, _, window, cx| {
                                                        this.step_event(1, window, cx);
                                                    }))
                                                    .child("下一句"),
                                            ),
                                    )
                                    .when_some(current_ev_info, |el, (time_str, style_name, text)| {
                                        el.child(
                                            div()
                                                .p(px(9.))
                                                .rounded_md()
                                                .bg(rgb(0x171C28))
                                                .border_1()
                                                .border_color(rgb(0x252C3D))
                                                .flex()
                                                .flex_col()
                                                .gap(px(4.))
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .text_color(rgb(0x7B869B))
                                                        .child(format!("{time_str} · {style_name}")),
                                                )
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .line_height(px(17.))
                                                        .text_color(rgb(0xD5DCE8))
                                                        .child(text),
                                                ),
                                        )
                                    }),
                            )
                            .child(div().flex_1())
                            .child(
                                div()
                                    .text_xs()
                                    .line_height(px(16.))
                                    .text_color(if self.last_error.is_some() {
                                        rgb(0xFF7B7B)
                                    } else {
                                        rgb(0x7C879B)
                                    })
                                    .child(
                                        self.last_error
                                            .clone()
                                            .unwrap_or_else(|| self.status_note.clone()),
                                    ),
                            ),
                    )
                    // Center stage (flex_1)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .flex()
                            .flex_col()
                            .bg(rgb(0x0B0E14))
                            .child(
                                div()
                                    .flex_1()
                                    .min_h_0()
                                    .p(px(18.))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(
                                        div()
                                            .relative()
                                            .size_full()
                                            .rounded_lg()
                                            .overflow_hidden()
                                            .border_1()
                                            .border_color(rgb(0x262E40))
                                            .bg(linear_gradient(
                                                155.,
                                                linear_color_stop(rgb(0x0F172A), 0.),
                                                linear_color_stop(rgb(0x1E1B4B), 1.),
                                            ))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .when_some(
                                                self.preview_image.clone(),
                                                |el, image| {
                                                    el.child(
                                                        img(image)
                                                            .size_full()
                                                            .object_fit(ObjectFit::Contain),
                                                    )
                                                },
                                            )
                                            .when(self.preview_image.is_none(), |el| {
                                                el.child(
                                                    div()
                                                        .text_sm()
                                                        .text_color(rgb(0x7B869B))
                                                        .child("正在渲染首帧 libass 字幕..."),
                                                )
                                            }),
                                    ),
                            )
                            // Bottom status strip
                            .child(
                                div()
                                    .h(px(34.))
                                    .flex_shrink_0()
                                    .px(px(14.))
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .bg(rgb(0x121620))
                                    .border_t_1()
                                    .border_color(rgb(0x232938))
                                    .text_xs()
                                    .text_color(rgb(0x98A3B8))
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(14.))
                                            .child(format!("渲染耗时: {render_ms:.2} ms"))
                                            .child(format!(
                                                "分辨率: {}×{}",
                                                self.render_w, self.render_h
                                            ))
                                            .child(format!("Micro-ASS: {} B", self.micro_ass_bytes)),
                                    )
                                    .child(
                                        div()
                                            .text_color(if self.missing_fonts.is_empty() {
                                                rgb(0x6C778C)
                                            } else {
                                                rgb(0xF5B942)
                                            })
                                            .child(if self.missing_fonts.is_empty() {
                                                format!("Gen #{}", self.displayed_gen)
                                            } else {
                                                format!("缺字: {}", self.missing_fonts.join(", "))
                                            }),
                                    ),
                            ),
                    )
                    // Right panel (~300px)
                    .child(
                        div()
                            .w(px(300.))
                            .flex_shrink_0()
                            .h_full()
                            .p(px(12.))
                            .flex()
                            .flex_col()
                            .gap(px(12.))
                            .bg(rgb(0x121620))
                            .border_l_1()
                            .border_color(rgb(0x232938))
                            // 8 Presets
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(6.))
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(rgb(0x8892A6))
                                            .child(format!("内置预设 ({})", self.presets.len())),
                                    )
                                    .child(
                                        div().flex().flex_wrap().gap(px(6.)).children(
                                            self.presets.iter().enumerate().map(|(i, p)| {
                                                let active = i == self.active_preset_idx;
                                                div()
                                                    .id(SharedString::from(format!("preset-{i}")))
                                                    .w(px(134.))
                                                    .h(px(30.))
                                                    .px(px(8.))
                                                    .flex()
                                                    .items_center()
                                                    .rounded_md()
                                                    .border_1()
                                                    .bg(if active {
                                                        rgb(0x203252)
                                                    } else {
                                                        rgb(0x181D2B)
                                                    })
                                                    .border_color(if active {
                                                        rgb(0x5B9BFF)
                                                    } else {
                                                        rgb(0x272F42)
                                                    })
                                                    .text_xs()
                                                    .text_color(if active {
                                                        rgb(0xEAF2FF)
                                                    } else {
                                                        rgb(0xBDC6D6)
                                                    })
                                                    .truncate()
                                                    .cursor_pointer()
                                                    .hover(|s| {
                                                        s.border_color(rgb(0x4E7CD1))
                                                    })
                                                    .on_click(cx.listener(
                                                        move |this, _, window, cx| {
                                                            this.select_preset(i, window, cx);
                                                        },
                                                    ))
                                                    .child(p.name.clone())
                                            }),
                                        ),
                                    ),
                            )
                            // 3 Sliders
                            .child(
                                div()
                                    .p(px(10.))
                                    .rounded_lg()
                                    .bg(rgb(0x171C28))
                                    .border_1()
                                    .border_color(rgb(0x252C3D))
                                    .flex()
                                    .flex_col()
                                    .gap(px(10.))
                                    .child(self.render_slider(
                                        SliderKind::ZhSize,
                                        "中文字号",
                                        format!("{zh_size_val:.0} px"),
                                        cx,
                                    ))
                                    .child(self.render_slider(
                                        SliderKind::OutlineWidth,
                                        "描边宽度",
                                        format!("{outline_val:.1} px"),
                                        cx,
                                    ))
                                    .child(self.render_slider(
                                        SliderKind::MarginBottom,
                                        "底边距",
                                        format!("{margin_val:.0} px"),
                                        cx,
                                    )),
                            )
                            // IME text input
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(6.))
                                    .child(
                                        div()
                                            .flex()
                                            .justify_between()
                                            .items_center()
                                            .text_xs()
                                            .child(
                                                div()
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(rgb(0x8892A6))
                                                    .child("IME 输入测试 (微软拼音)"),
                                            )
                                            .child(
                                                div()
                                                    .text_color(if ime_composing {
                                                        rgb(0x6BA4FF)
                                                    } else {
                                                        rgb(0x707B90)
                                                    })
                                                    .child(if ime_composing {
                                                        format!("组词中 · {ime_len} 字")
                                                    } else {
                                                        format!("{ime_len} 字")
                                                    }),
                                            ),
                                    )
                                    .child(self.text_input.clone()),
                            )
                            .child(div().flex_1())
                            // Export button
                            .child(
                                div()
                                    .id("btn-export")
                                    .w_full()
                                    .h(px(38.))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .rounded_md()
                                    .bg(rgb(0x3B7CEB))
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(0xFFFFFF))
                                    .cursor_pointer()
                                    .hover(|s| s.bg(rgb(0x4E8DF5)))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.export_ass_dialog(window, cx);
                                    }))
                                    .child("导出 ASS"),
                            ),
                    ),
            )
    }
}

fn main() {
    application().run(|cx: &mut App| {
        bind_text_input_keys(cx);
        let bounds = Bounds::centered(None, size(px(1140.), px(660.)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some("TwinSub v2 PoC (GPUI)".into()),
                    ..Default::default()
                }),
                ..Default::default()
            },
            |window, cx| cx.new(|cx| TwinSubPocView::new(window, cx)),
        )
        .detach_and_log_err(cx);
        cx.activate(true);
    });
}
