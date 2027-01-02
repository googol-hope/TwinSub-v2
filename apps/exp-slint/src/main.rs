#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::cell::RefCell;
use std::collections::HashSet;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, mpsc};
use std::thread;

use rfd::FileDialog;
use slint::{Color, Image, ModelRc, Rgba8Pixel, SharedPixelBuffer, SharedString, VecModel};
use twinsub_core::model::ast::{EventKind, SourceFormat};
use twinsub_core::{
    ConvertOptions, PresetV2, SubtitleDocument, TransformMode, atomic_write_non_overwriting,
    build_micro_ass_for_event, builtin_presets, convert_document, parse_subtitle_bytes,
    parse_subtitle_file,
};
use twinsub_render_client::{
    Rect, RenderFrameRequest, RenderWorkerSupervisor, RenderedDirtyFrame, SystemFontIndex,
    WorkerConfig,
};

slint::include_modules!();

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

const PREVIEW_MAX_WIDTH: u32 = 1280;
const PREVIEW_MAX_HEIGHT: u32 = 720;
const PREVIEW_MIN_DIM: u32 = 64;

/// Fit PlayRes aspect ratio inside the 1280×720 bounding box (even dimensions, min 64).
/// Never caps rasterization down to low legacy PlayRes like 384×288.
fn fit_preview_canvas(play_res_x: u32, play_res_y: u32) -> (u32, u32) {
    let rx = play_res_x.max(1) as f64;
    let ry = play_res_y.max(1) as f64;
    let aspect = (rx / ry).clamp(0.25, 4.0);
    let max_w = PREVIEW_MAX_WIDTH as f64;
    let max_h = PREVIEW_MAX_HEIGHT as f64;

    let (w, h) = if aspect >= max_w / max_h {
        (max_w, max_w / aspect)
    } else {
        (max_h * aspect, max_h)
    };

    let even_clamp = |v: f64, max_v: u32| -> u32 {
        let rounded = (v / 2.0).round() as u32 * 2;
        rounded.clamp(PREVIEW_MIN_DIM, max_v)
    };

    (
        even_clamp(w, PREVIEW_MAX_WIDTH),
        even_clamp(h, PREVIEW_MAX_HEIGHT),
    )
}

fn parse_hex_color(hex: &str) -> Color {
    let clean = hex.trim().trim_start_matches('#');
    if clean.len() >= 6
        && let (Ok(r), Ok(g), Ok(b)) = (
            u8::from_str_radix(&clean[0..2], 16),
            u8::from_str_radix(&clean[2..4], 16),
            u8::from_str_radix(&clean[4..6], 16),
        )
    {
        return Color::from_rgb_u8(r, g, b);
    }
    Color::from_rgb_u8(255, 255, 255)
}

fn format_source_format(fmt: SourceFormat) -> &'static str {
    match fmt {
        SourceFormat::Ass => "ASS",
        SourceFormat::Ssa => "SSA",
        SourceFormat::Srt => "SRT",
        SourceFormat::WebVtt => "VTT",
    }
}

fn format_libass_version(ver: u32) -> String {
    let major = (ver >> 28) & 0xf;
    let minor = (ver >> 20) & 0xff;
    let patch = (ver >> 12) & 0xff;
    if major > 0 || minor > 0 {
        format!("{major}.{minor}.{patch}")
    } else {
        format!("0x{ver:08x}")
    }
}

fn format_micro_ass_bytes(bytes: usize) -> String {
    if bytes >= 1024 {
        format!("{bytes} B ({:.2} KB)", bytes as f64 / 1024.0)
    } else {
        format!("{bytes} B")
    }
}

struct DialogueEntry {
    id: usize,
    midpoint_ms: i64,
    time_range: String,
    style_name: String,
    visible_text: String,
}

fn collect_dialogue_entries(doc: &SubtitleDocument) -> Vec<DialogueEntry> {
    doc.ass
        .events
        .iter()
        .filter(|ev| ev.kind == EventKind::Dialogue)
        .map(|ev| {
            let midpoint_ms = (ev.time.start.to_ms() + ev.time.duration_cs() as u64 * 5) as i64;
            DialogueEntry {
                id: ev.id,
                midpoint_ms,
                time_range: format!("{} → {}", ev.time.start_str(), ev.time.end_str()),
                style_name: ev.style_name.clone(),
                visible_text: ev.visible_text(),
            }
        })
        .collect()
}

struct FrameCanvas {
    buf: SharedPixelBuffer<Rgba8Pixel>,
    width: u32,
    height: u32,
    prev_dirty: Option<Rect>,
}

impl FrameCanvas {
    fn new(width: u32, height: u32) -> Self {
        Self {
            buf: SharedPixelBuffer::new(width, height),
            width,
            height,
            prev_dirty: None,
        }
    }

    fn composite_dirty(
        &mut self,
        width: u32,
        height: u32,
        dirty: Option<Rect>,
        straight_rgba: &[u8],
    ) -> Image {
        if self.width != width || self.height != height {
            self.buf = SharedPixelBuffer::new(width, height);
            self.width = width;
            self.height = height;
            self.prev_dirty = None;
        }

        let pixels = self.buf.make_mut_slice();
        let fw = self.width as usize;
        let fh = self.height as usize;

        // Clear only the previous dirty rectangle to avoid zeroing the entire canvas unnecessarily.
        if let Some(prev) = self.prev_dirty.take().filter(|r| !r.is_empty()) {
            let x0 = (prev.x as usize).min(fw);
            let x1 = (prev.x.saturating_add(prev.width) as usize).min(fw);
            let y0 = (prev.y as usize).min(fh);
            let y1 = (prev.y.saturating_add(prev.height) as usize).min(fh);
            let transparent = Rgba8Pixel::new(0, 0, 0, 0);
            for y in y0..y1 {
                let row = y * fw;
                pixels[row + x0..row + x1].fill(transparent);
            }
        }

        if let Some(rect) = dirty.filter(|r| !r.is_empty()) {
            let rw = rect.width as usize;
            let rh = rect.height as usize;
            let x0 = rect.x as usize;
            let y0 = rect.y as usize;
            let src_stride = rw * 4;
            for dy in 0..rh {
                let y = y0.saturating_add(dy);
                if y >= fh || x0 >= fw {
                    break;
                }
                let copy_w = rw.min(fw - x0);
                let src_start = dy * src_stride;
                let src_end = src_start + copy_w * 4;
                if src_end > straight_rgba.len() {
                    break;
                }
                let dst_start = y * fw + x0;
                for (dst, chunk) in pixels[dst_start..dst_start + copy_w]
                    .iter_mut()
                    .zip(straight_rgba[src_start..src_end].chunks_exact(4))
                {
                    *dst = Rgba8Pixel::new(chunk[0], chunk[1], chunk[2], chunk[3]);
                }
            }
            self.prev_dirty = Some(rect);
        }

        Image::from_rgba8(self.buf.clone())
    }
}

struct RenderJob {
    generation: u64,
    width: u32,
    height: u32,
    timestamp_ms: i64,
    ass_utf8: Vec<u8>,
    micro_ass_bytes: usize,
}

enum RenderOutcome {
    Frame {
        frame: RenderedDirtyFrame,
        micro_ass_bytes: usize,
        worker_status: String,
    },
    Error {
        generation: u64,
        message: String,
    },
}

struct RenderHandle {
    tx: mpsc::Sender<RenderJob>,
    latest_gen: Arc<AtomicU64>,
}

impl RenderHandle {
    fn spawn(
        mut supervisor: RenderWorkerSupervisor,
        latest_gen: Arc<AtomicU64>,
        ui_weak: slint::Weak<AppWindow>,
    ) -> Self {
        let (tx, rx) = mpsc::channel::<RenderJob>();
        let thread_latest = Arc::clone(&latest_gen);

        thread::Builder::new()
            .name("twinsub-slint-render".into())
            .spawn(move || {
                while let Ok(mut job) = rx.recv() {
                    // Coalesce queued jobs so rapid slider dragging only renders the newest frame.
                    while let Ok(newer) = rx.try_recv() {
                        job = newer;
                    }
                    if job.generation < thread_latest.load(Ordering::SeqCst) {
                        continue;
                    }

                    supervisor.publish_latest_generation(job.generation);
                    let req = RenderFrameRequest {
                        width: job.width,
                        height: job.height,
                        timestamp_ms: job.timestamp_ms,
                        ass_utf8: job.ass_utf8,
                        refresh_fonts: false,
                        crop_rect: None,
                    };
                    let outcome =
                        match supervisor.render_frame_dirty_straight_rgba(job.generation, &req) {
                            Ok(frame) => {
                                let status = format_worker_status(&supervisor);
                                RenderOutcome::Frame {
                                    frame,
                                    micro_ass_bytes: job.micro_ass_bytes,
                                    worker_status: status,
                                }
                            }
                            Err(twinsub_render_client::RenderClientError::Superseded(_)) => {
                                continue;
                            }
                            Err(e) => RenderOutcome::Error {
                                generation: job.generation,
                                message: e.to_string(),
                            },
                        };

                    let latest_ref = Arc::clone(&thread_latest);
                    let weak = ui_weak.clone();
                    let _ = slint::invoke_from_event_loop(move || {
                        let Some(ui) = weak.upgrade() else {
                            return;
                        };
                        match outcome {
                            RenderOutcome::Frame {
                                frame,
                                micro_ass_bytes,
                                worker_status,
                            } => {
                                if frame.generation < latest_ref.load(Ordering::SeqCst) {
                                    return;
                                }
                                apply_frame_to_ui(&ui, &frame, micro_ass_bytes, &worker_status);
                            }
                            RenderOutcome::Error {
                                generation,
                                message,
                            } => {
                                if generation < latest_ref.load(Ordering::SeqCst) {
                                    return;
                                }
                                ui.set_error_text(SharedString::from(format!(
                                    "渲染失败: {message}"
                                )));
                                ui.set_worker_status(SharedString::from("Worker: 异常"));
                            }
                        }
                    });
                }
            })
            .expect("failed to spawn Slint render thread");

        Self { tx, latest_gen }
    }

    fn submit(&self, job: RenderJob) {
        self.latest_gen.fetch_max(job.generation, Ordering::SeqCst);
        let _ = self.tx.send(job);
    }
}

thread_local! {
    static UI_CANVAS: RefCell<FrameCanvas> = RefCell::new(FrameCanvas::new(PREVIEW_MAX_WIDTH, PREVIEW_MAX_HEIGHT));
}

fn apply_frame_to_ui(
    ui: &AppWindow,
    frame: &RenderedDirtyFrame,
    micro_ass_bytes: usize,
    worker_status: &str,
) {
    let img = UI_CANVAS.with(|cell| {
        cell.borrow_mut().composite_dirty(
            frame.width,
            frame.height,
            frame.dirty_rect,
            &frame.dirty_straight_rgba,
        )
    });
    ui.set_subtitle_image(img);
    ui.set_render_time_text(SharedString::from(format!(
        "{:.2} ms",
        frame.render_time_us as f64 / 1000.0
    )));
    ui.set_render_res_text(SharedString::from(format!(
        "{}×{}",
        frame.width, frame.height
    )));
    ui.set_micro_ass_bytes_text(SharedString::from(format_micro_ass_bytes(micro_ass_bytes)));
    ui.set_worker_status(SharedString::from(worker_status));
    ui.set_error_text(SharedString::from(""));

    let mut notes = Vec::new();
    if frame.recovered_from_crash {
        notes.push("已从 Worker 崩溃中自动恢复".to_string());
    }
    if !frame.missing_fonts.is_empty() {
        notes.push(format!("缺字回退: {}", frame.missing_fonts.join(", ")));
    }
    ui.set_stage_note(SharedString::from(notes.join(" · ")));
}

fn format_worker_status(sup: &RenderWorkerSupervisor) -> String {
    let ver = sup
        .libass_version()
        .map(format_libass_version)
        .unwrap_or_else(|| "unknown".to_string());
    let pid = sup
        .worker_pid()
        .map(|p| p.to_string())
        .unwrap_or_else(|| "-".to_string());
    let provider = sup.font_provider().unwrap_or("system");
    format!("Worker PID {pid} · libass {ver} ({provider})")
}

struct AppController {
    doc: SubtitleDocument,
    source_path: Option<PathBuf>,
    file_name: String,
    dialogues: Vec<DialogueEntry>,
    current_idx: usize,
    selected_styles: Vec<String>,
    presets: Vec<PresetV2>,
    selected_preset_idx: usize,
    current_preset: PresetV2,
    latest_gen: Arc<AtomicU64>,
    render_tx: Option<RenderHandle>,
}

impl AppController {
    fn convert_options(&self) -> ConvertOptions {
        ConvertOptions {
            mode: TransformMode::Normal,
            selected_styles: Some(self.selected_styles.clone()),
            ..ConvertOptions::default()
        }
    }

    fn build_current_job(&self) -> Option<RenderJob> {
        let entry = self.dialogues.get(self.current_idx)?;
        let options = self.convert_options();
        let micro = build_micro_ass_for_event(&self.doc, entry.id, &self.current_preset, &options)?;
        let (width, height) = fit_preview_canvas(
            self.doc.ass.play_res.effective_x,
            self.doc.ass.play_res.effective_y,
        );
        let generation = self.latest_gen.fetch_add(1, Ordering::SeqCst) + 1;
        Some(RenderJob {
            generation,
            width,
            height,
            timestamp_ms: entry.midpoint_ms,
            ass_utf8: micro.ass_text.into_bytes(),
            micro_ass_bytes: micro.byte_len,
        })
    }

    fn sync_file_ui(&self, ui: &AppWindow) {
        ui.set_file_name(SharedString::from(self.file_name.clone()));
        ui.set_file_meta(SharedString::from(format!(
            "{} · {} · {}×{}",
            format_source_format(self.doc.ass.source_format),
            self.doc.ass.encoding_detected,
            self.doc.ass.play_res.effective_x,
            self.doc.ass.play_res.effective_y,
        )));
        self.sync_event_ui(ui);
    }

    fn sync_event_ui(&self, ui: &AppWindow) {
        let total = self.dialogues.len();
        if let Some(ev) = self.dialogues.get(self.current_idx) {
            ui.set_event_counter(SharedString::from(format!(
                "{} / {}",
                self.current_idx + 1,
                total
            )));
            ui.set_event_time(SharedString::from(ev.time_range.clone()));
            ui.set_event_style(SharedString::from(ev.style_name.clone()));
            ui.set_event_text(SharedString::from(ev.visible_text.clone()));
            ui.set_can_prev(self.current_idx > 0);
            ui.set_can_next(self.current_idx + 1 < total);
        } else {
            ui.set_event_counter(SharedString::from("0 / 0"));
            ui.set_event_time(SharedString::from(""));
            ui.set_event_style(SharedString::from(""));
            ui.set_event_text(SharedString::from("（当前文件无可预览对白）"));
            ui.set_can_prev(false);
            ui.set_can_next(false);
        }
    }

    fn sync_preset_sliders_ui(&self, ui: &AppWindow) {
        let zh_size = self.current_preset.chinese.size.clamp(24.0, 96.0);
        let outline_w = self.current_preset.chinese.outline_width.clamp(0.0, 6.0);
        let margin_b = self.current_preset.layout.margin_bottom.clamp(0.0, 200.0);

        ui.set_selected_preset_index(self.selected_preset_idx as i32);
        ui.set_zh_font_size(zh_size);
        ui.set_outline_width(outline_w);
        ui.set_margin_bottom(margin_b);
        ui.set_zh_font_size_label(SharedString::from(format!("{zh_size:.0} px")));
        ui.set_outline_width_label(SharedString::from(format!("{outline_w:.1}")));
        ui.set_margin_bottom_label(SharedString::from(format!("{margin_b:.0} px")));

        if self.current_preset.layout.background_box.enabled {
            ui.set_box_mode_hint(SharedString::from(
                "当前预设启用 BorderStyle=3 背景框（文字描边自动关闭以保证播放器兼容）",
            ));
        } else {
            ui.set_box_mode_hint(SharedString::from(""));
        }
    }

    fn request_render(&self) {
        if let (Some(handle), Some(job)) = (&self.render_tx, self.build_current_job()) {
            handle.submit(job);
        }
    }
}

fn main() -> Result<(), slint::PlatformError> {
    let ui = AppWindow::new()?;

    let presets = builtin_presets();
    let preset_items: Vec<PresetItem> = presets
        .iter()
        .map(|p| PresetItem {
            id: SharedString::from(p.id.as_str()),
            name: SharedString::from(p.name.as_str()),
            swatch: parse_hex_color(&p.chinese.color),
            has_box: p.layout.background_box.enabled,
        })
        .collect();
    ui.set_presets(ModelRc::new(VecModel::from(preset_items)));

    let demo_doc = parse_subtitle_bytes(DEMO_SUBTITLE_ASS.as_bytes(), None, None)
        .expect("Built-in demo subtitle must parse cleanly");
    let dialogues = collect_dialogue_entries(&demo_doc);
    let selected_styles = demo_doc.recommended_style_names();
    let initial_preset = presets[0].clone();
    let latest_gen = Arc::new(AtomicU64::new(0));

    let controller = Rc::new(RefCell::new(AppController {
        doc: demo_doc,
        source_path: None,
        file_name: "演示字幕 · 寂静之海 (双语)".to_string(),
        dialogues,
        current_idx: 0,
        selected_styles,
        presets,
        selected_preset_idx: 0,
        current_preset: initial_preset,
        latest_gen: Arc::clone(&latest_gen),
        render_tx: None,
    }));

    {
        let ctrl = controller.borrow();
        ctrl.sync_file_ui(&ui);
        ctrl.sync_preset_sliders_ui(&ui);
    }

    // Initialize the isolated libass render worker and immediately render the first Demo frame.
    let worker_config = WorkerConfig {
        initial_slot_pixels: (PREVIEW_MAX_WIDTH * PREVIEW_MAX_HEIGHT) as usize,
        initial_font_index: Some(SystemFontIndex::load_system()),
        ..WorkerConfig::default()
    };

    match RenderWorkerSupervisor::new(worker_config) {
        Ok(mut supervisor) => {
            if let Some(job) = controller.borrow().build_current_job() {
                supervisor.publish_latest_generation(job.generation);
                let req = RenderFrameRequest {
                    width: job.width,
                    height: job.height,
                    timestamp_ms: job.timestamp_ms,
                    ass_utf8: job.ass_utf8,
                    refresh_fonts: false,
                    crop_rect: None,
                };
                match supervisor.render_frame_dirty_straight_rgba(job.generation, &req) {
                    Ok(frame) => {
                        let status = format_worker_status(&supervisor);
                        apply_frame_to_ui(&ui, &frame, job.micro_ass_bytes, &status);
                    }
                    Err(e) => {
                        ui.set_error_text(SharedString::from(format!("首帧渲染失败: {e}")));
                        ui.set_worker_status(SharedString::from(format_worker_status(&supervisor)));
                    }
                }
            }

            let handle = RenderHandle::spawn(supervisor, Arc::clone(&latest_gen), ui.as_weak());
            controller.borrow_mut().render_tx = Some(handle);
        }
        Err(e) => {
            ui.set_worker_status(SharedString::from("Worker: 启动失败"));
            ui.set_error_text(SharedString::from(format!(
                "无法启动 twinsub-render-worker: {e}"
            )));
        }
    }

    // Open subtitle file
    {
        let ctrl = Rc::clone(&controller);
        let ui_weak = ui.as_weak();
        ui.on_open_file(move || {
            let Some(path) = FileDialog::new()
                .set_title("打开字幕文件")
                .add_filter("字幕文件", &["ass", "ssa", "srt", "vtt"])
                .pick_file()
            else {
                return;
            };
            let Some(ui) = ui_weak.upgrade() else {
                return;
            };
            match parse_subtitle_file(&path, None) {
                Ok(doc) => {
                    let mut c = ctrl.borrow_mut();
                    c.file_name = path
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_else(|| path.display().to_string());
                    c.source_path = Some(path);
                    c.selected_styles = doc.recommended_style_names();
                    c.dialogues = collect_dialogue_entries(&doc);
                    c.current_idx = 0;
                    c.doc = doc;
                    c.sync_file_ui(&ui);
                    ui.set_export_status(SharedString::from(""));
                    c.request_render();
                }
                Err(e) => {
                    ui.set_error_text(SharedString::from(format!("打开失败: {e}")));
                }
            }
        });
    }

    // Previous dialogue event
    {
        let ctrl = Rc::clone(&controller);
        let ui_weak = ui.as_weak();
        ui.on_prev_event(move || {
            let Some(ui) = ui_weak.upgrade() else {
                return;
            };
            let mut c = ctrl.borrow_mut();
            if c.current_idx > 0 {
                c.current_idx -= 1;
                c.sync_event_ui(&ui);
                c.request_render();
            }
        });
    }

    // Next dialogue event
    {
        let ctrl = Rc::clone(&controller);
        let ui_weak = ui.as_weak();
        ui.on_next_event(move || {
            let Some(ui) = ui_weak.upgrade() else {
                return;
            };
            let mut c = ctrl.borrow_mut();
            if c.current_idx + 1 < c.dialogues.len() {
                c.current_idx += 1;
                c.sync_event_ui(&ui);
                c.request_render();
            }
        });
    }

    // Select preset
    {
        let ctrl = Rc::clone(&controller);
        let ui_weak = ui.as_weak();
        ui.on_select_preset(move |idx| {
            let Some(ui) = ui_weak.upgrade() else {
                return;
            };
            let idx = idx as usize;
            let mut c = ctrl.borrow_mut();
            if let Some(preset) = c.presets.get(idx).cloned() {
                c.selected_preset_idx = idx;
                c.current_preset = preset;
                c.sync_preset_sliders_ui(&ui);
                c.request_render();
            }
        });
    }

    // Chinese font size slider
    {
        let ctrl = Rc::clone(&controller);
        let ui_weak = ui.as_weak();
        ui.on_zh_font_size_changed(move |val| {
            let Some(ui) = ui_weak.upgrade() else {
                return;
            };
            let clamped = val.clamp(24.0, 96.0).round();
            let mut c = ctrl.borrow_mut();
            c.current_preset.chinese.size = clamped;
            ui.set_zh_font_size_label(SharedString::from(format!("{clamped:.0} px")));
            c.request_render();
        });
    }

    // Outline width slider
    {
        let ctrl = Rc::clone(&controller);
        let ui_weak = ui.as_weak();
        ui.on_outline_width_changed(move |val| {
            let Some(ui) = ui_weak.upgrade() else {
                return;
            };
            let clamped = (val.clamp(0.0, 6.0) * 10.0).round() / 10.0;
            let mut c = ctrl.borrow_mut();
            c.current_preset.chinese.outline_width = clamped;
            ui.set_outline_width_label(SharedString::from(format!("{clamped:.1}")));
            c.request_render();
        });
    }

    // Bottom margin slider
    {
        let ctrl = Rc::clone(&controller);
        let ui_weak = ui.as_weak();
        ui.on_margin_bottom_changed(move |val| {
            let Some(ui) = ui_weak.upgrade() else {
                return;
            };
            let clamped = val.clamp(0.0, 200.0).round();
            let mut c = ctrl.borrow_mut();
            c.current_preset.layout.margin_bottom = clamped;
            ui.set_margin_bottom_label(SharedString::from(format!("{clamped:.0} px")));
            c.request_render();
        });
    }

    // Export ASS
    {
        let ctrl = Rc::clone(&controller);
        let ui_weak = ui.as_weak();
        ui.on_export_ass(move || {
            let Some(ui) = ui_weak.upgrade() else {
                return;
            };
            let default_name = {
                let c = ctrl.borrow();
                let stem = c
                    .source_path
                    .as_ref()
                    .and_then(|p| p.file_stem())
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_else(|| "twinsub-demo".to_string());
                format!("{stem}.twinsub.ass")
            };

            let Some(target) = FileDialog::new()
                .set_title("导出美化后的 ASS 字幕")
                .add_filter("ASS 字幕", &["ass"])
                .set_file_name(&default_name)
                .save_file()
            else {
                return;
            };

            let c = ctrl.borrow();
            let options = c.convert_options();
            let result = convert_document(&c.doc, &c.current_preset, &options);
            let mut protected = HashSet::new();
            if let Some(src) = &c.source_path {
                protected.insert(src.clone());
            }
            match atomic_write_non_overwriting(&target, result.ass_text.as_bytes(), &protected) {
                Ok(written) => {
                    let display_name = written
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_else(|| written.display().to_string());
                    ui.set_export_status(SharedString::from(format!(
                        "已导出: {display_name}（转换 {} 条 / 透传 {} 条）",
                        result.stats.transformed_events, result.stats.passthrough_events
                    )));
                    ui.set_error_text(SharedString::from(""));
                }
                Err(e) => {
                    ui.set_error_text(SharedString::from(format!("导出失败: {e}")));
                }
            }
        });
    }

    ui.run()
}
