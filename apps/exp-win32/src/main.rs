#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::collections::HashSet;
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::ptr::{self, null, null_mut};

use twinsub_core::model::ast::EventKind;
use twinsub_core::{
    ConvertOptions, PresetV2, SubtitleDocument, TransformMode, atomic_write_non_overwriting,
    build_micro_ass_for_event, builtin_presets, convert_document, parse_subtitle_bytes,
    parse_subtitle_file,
};
use twinsub_render_client::{
    RenderFrameRequest, RenderWorkerSupervisor, SystemFontIndex, WorkerConfig,
};

use windows_sys::Win32::Foundation::{
    COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM,
};
use windows_sys::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BeginPaint, BitBlt, CLEARTYPE_QUALITY,
    CLIP_DEFAULT_PRECIS, CreateCompatibleBitmap, CreateCompatibleDC, CreateFontW, CreatePen,
    CreateSolidBrush, DEFAULT_CHARSET, DIB_RGB_COLORS, DT_CENTER, DT_LEFT, DT_SINGLELINE,
    DT_VCENTER, DeleteDC, DeleteObject, DrawTextW, EndPaint, FillRect, FrameRect, GetDC, HALFTONE,
    HBRUSH, HDC, HFONT, HPEN, InvalidateRect, OUT_DEFAULT_PRECIS, PAINTSTRUCT, PS_SOLID,
    ReleaseDC, RoundRect, SRCCOPY, SelectObject, SetBkColor, SetBkMode, SetBrushOrgEx,
    SetStretchBltMode, SetTextColor, StretchDIBits, TRANSPARENT,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Controls::{
    DRAWITEMSTRUCT, ICC_BAR_CLASSES, INITCOMMONCONTROLSEX, InitCommonControlsEx,
    ODS_SELECTED, ODT_BUTTON, TBM_SETPOS, TBM_SETRANGE, TBS_AUTOTICKS, TBS_HORZ, TRACKBAR_CLASSW,
};
use windows_sys::Win32::UI::Controls::Dialogs::{
    GetOpenFileNameW, GetSaveFileNameW, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR, OFN_PATHMUSTEXIST,
    OPENFILENAMEW,
};
use windows_sys::Win32::UI::HiDpi::{
    AdjustWindowRectExForDpi, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow,
    SetProcessDpiAwarenessContext,
};
use windows_sys::Win32::UI::Shell::{DragAcceptFiles, DragFinish, DragQueryFileW, HDROP};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    BS_OWNERDRAW, CREATESTRUCTW, CW_USEDEFAULT, CreateWindowExW, DefWindowProcW,
    DispatchMessageW, ES_AUTOHSCROLL, GWLP_USERDATA, GetClientRect, GetMessageW,
    GetSystemMetrics, GetWindowLongPtrW, IDC_ARROW, LoadCursorW, MB_ICONERROR, MB_ICONINFORMATION,
    MB_OK, MINMAXINFO, MSG, MessageBoxW, PostQuitMessage, RegisterClassExW, SM_CXSCREEN,
    SM_CYSCREEN, SW_SHOW, SWP_NOZORDER, SetWindowLongPtrW, SetWindowPos, SetWindowTextW,
    ShowWindow, TranslateMessage, WM_COMMAND, WM_CREATE, WM_CTLCOLORBTN, WM_CTLCOLOREDIT,
    WM_CTLCOLORSTATIC, WM_DESTROY, WM_DPICHANGED, WM_DRAWITEM, WM_DROPFILES, WM_ERASEBKGND,
    WM_GETMINMAXINFO, WM_HSCROLL, WM_NCCREATE, WM_NCDESTROY, WM_PAINT, WM_SIZE, WM_USER,
    WNDCLASSEXW, WS_CHILD, WS_CLIPCHILDREN, WS_EX_CLIENTEDGE, WS_OVERLAPPEDWINDOW, WS_TABSTOP,
    WS_VISIBLE,
};

// Standard Win32 constants omitted from windows-sys metadata
const TBM_GETPOS: u32 = WM_USER;
const SS_LEFT: u32 = 0x0000_0000;
const SS_LEFTNOWORDWRAP: u32 = 0x0000_000C;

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

// Dark cinema palette (0x00BBGGRR)
const fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    (r as u32) | ((g as u32) << 8) | ((b as u32) << 16)
}

const COL_BG_STAGE: COLORREF = rgb(0x0B, 0x0D, 0x12);
const COL_BG_PANEL: COLORREF = rgb(0x14, 0x18, 0x22);
const COL_BG_EDIT: COLORREF = rgb(0x1C, 0x21, 0x2E);
const COL_BG_BTN: COLORREF = rgb(0x23, 0x29, 0x38);
const COL_BG_BTN_PRESSED: COLORREF = rgb(0x32, 0x3B, 0x50);
const COL_BG_BTN_ACTIVE: COLORREF = rgb(0x1E, 0x3A, 0x6E);
const COL_BG_BTN_PRIMARY: COLORREF = rgb(0x25, 0x63, 0xEB);
const COL_BG_BTN_PRIMARY_PRESSED: COLORREF = rgb(0x1D, 0x4E, 0xD8);
const COL_BORDER: COLORREF = rgb(0x30, 0x38, 0x4C);
const COL_BORDER_ACTIVE: COLORREF = rgb(0x60, 0xA5, 0xFA);
const COL_DIVIDER: COLORREF = rgb(0x22, 0x28, 0x36);
const COL_TEXT_PRIMARY: COLORREF = rgb(0xEE, 0xF2, 0xF7);
const COL_TEXT_SECONDARY: COLORREF = rgb(0x9A, 0xA5, 0xB8);
const COL_TEXT_ACCENT: COLORREF = rgb(0x7D, 0xB3, 0xFF);
const COL_STATUS_BG: COLORREF = rgb(0x10, 0x13, 0x1B);

// Control IDs
const ID_BTN_OPEN: usize = 1001;
const ID_BTN_PREV: usize = 1002;
const ID_BTN_NEXT: usize = 1003;
const ID_BTN_EXPORT: usize = 1004;
const ID_PRESET_BASE: usize = 1100;
const ID_SLIDER_ZH_SIZE: usize = 1201;
const ID_SLIDER_OUTLINE: usize = 1202;
const ID_SLIDER_MARGIN_V: usize = 1203;
const ID_EDIT_IME: usize = 1301;

// Logical layout dimensions (at 96 DPI)
const INITIAL_CLIENT_W: i32 = 1140;
const INITIAL_CLIENT_H: i32 = 660;
const MIN_CLIENT_W: i32 = 860;
const MIN_CLIENT_H: i32 = 520;
const LEFT_PANEL_W: i32 = 230;
const RIGHT_PANEL_W: i32 = 300;
const STATUS_BAR_H: i32 = 30;
const MAX_RENDER_W: u32 = 1280;
const MAX_RENDER_H: u32 = 720;

fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn from_wide_null(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

fn scale_dpi(logical: i32, dpi: u32) -> i32 {
    ((logical as i64 * dpi as i64 + 48) / 96) as i32
}

fn compute_render_size(play_res_x: u32, play_res_y: u32) -> (u32, u32) {
    let rx = play_res_x.max(1) as f64;
    let ry = play_res_y.max(1) as f64;
    let aspect = (rx / ry).clamp(0.25, 4.0);
    let max_w = MAX_RENDER_W as f64;
    let max_h = MAX_RENDER_H as f64;
    let (w, h) = if aspect >= max_w / max_h {
        (max_w, max_w / aspect)
    } else {
        (max_h * aspect, max_h)
    };
    let even_w = ((w.round() as u32) & !1).clamp(64, MAX_RENDER_W);
    let even_h = ((h.round() as u32) & !1).clamp(64, MAX_RENDER_H);
    (even_w, even_h)
}

fn build_backdrop_bgra(w: u32, h: u32) -> Vec<u8> {
    let mut buf = vec![0u8; (w as usize) * (h as usize) * 4];
    let wf = w.max(1) as f32;
    let hf = h.max(1) as f32;
    for y in 0..h {
        let ny = y as f32 / hf;
        let row_off = (y as usize) * (w as usize) * 4;
        // Cinema vertical gradient with subtle warm-cool vignette
        let base_r = 16.0 + 18.0 * (1.0 - ny) + 8.0 * (ny * ny);
        let base_g = 21.0 + 22.0 * (1.0 - ny) + 4.0 * (ny * ny);
        let base_b = 34.0 + 36.0 * (1.0 - ny);
        let dy = ny - 0.56;
        for x in 0..w {
            let nx = x as f32 / wf;
            let dx = nx - 0.5;
            let dist2 = dx * dx * 1.15 + dy * dy * 1.5;
            let glow = (1.0 - dist2 * 1.65).max(0.0);
            let vig = (1.0 - dist2 * 0.65).clamp(0.42, 1.0);
            let r = ((base_r + glow * 16.0) * vig).clamp(0.0, 255.0) as u8;
            let g = ((base_g + glow * 20.0) * vig).clamp(0.0, 255.0) as u8;
            let b = ((base_b + glow * 32.0) * vig).clamp(0.0, 255.0) as u8;
            let idx = row_off + (x as usize) * 4;
            buf[idx] = b;
            buf[idx + 1] = g;
            buf[idx + 2] = r;
            buf[idx + 3] = 255;
        }
    }
    // Draw subtle cinema safe-area hairline near bottom for visual depth
    if h >= 120 && w >= 200 {
        let y_line = (h as f32 * 0.90) as usize;
        let x0 = (w as f32 * 0.08) as usize;
        let x1 = (w as f32 * 0.92) as usize;
        let row_off = y_line * (w as usize) * 4;
        for x in x0..x1 {
            let idx = row_off + x * 4;
            buf[idx] = buf[idx].saturating_add(10);
            buf[idx + 1] = buf[idx + 1].saturating_add(8);
            buf[idx + 2] = buf[idx + 2].saturating_add(8);
        }
    }
    buf
}

fn dialogue_event_ids(doc: &SubtitleDocument) -> Vec<usize> {
    let mut ids: Vec<usize> = doc
        .ass
        .events
        .iter()
        .filter(|e| e.kind == EventKind::Dialogue)
        .map(|e| e.id)
        .collect();
    if ids.is_empty() {
        ids = doc.ass.events.iter().map(|e| e.id).collect();
    }
    ids
}

#[derive(Default)]
struct Controls {
    // Left panel
    lbl_left_title: HWND,
    lbl_file_info: HWND,
    btn_open: HWND,
    btn_prev: HWND,
    btn_next: HWND,
    lbl_event_counter: HWND,
    lbl_event_preview: HWND,
    lbl_drop_hint: HWND,
    // Right panel
    lbl_presets_title: HWND,
    preset_btns: Vec<HWND>,
    lbl_zh_size: HWND,
    sld_zh_size: HWND,
    lbl_outline: HWND,
    sld_outline: HWND,
    lbl_margin_v: HWND,
    sld_margin_v: HWND,
    lbl_ime_title: HWND,
    edit_ime: HWND,
    btn_export: HWND,
}

struct GdiResources {
    dpi: u32,
    font_ui: HFONT,
    font_bold: HFONT,
    font_small: HFONT,
    brush_panel: HBRUSH,
    brush_stage: HBRUSH,
    brush_edit: HBRUSH,
    brush_status: HBRUSH,
    brush_btn: HBRUSH,
    brush_btn_pressed: HBRUSH,
    brush_btn_active: HBRUSH,
    brush_btn_primary: HBRUSH,
    brush_btn_primary_pressed: HBRUSH,
    brush_border: HBRUSH,
    brush_border_active: HBRUSH,
    brush_divider: HBRUSH,
    pen_border: HPEN,
    pen_border_active: HPEN,
}

impl GdiResources {
    unsafe fn create(dpi: u32) -> Self {
        unsafe {
            let font_ui = make_yahei_font(scale_dpi(-14, dpi), 400);
            let font_bold = make_yahei_font(scale_dpi(-14, dpi), 600);
            let font_small = make_yahei_font(scale_dpi(-12, dpi), 400);
            Self {
                dpi,
                font_ui,
                font_bold,
                font_small,
                brush_panel: CreateSolidBrush(COL_BG_PANEL),
                brush_stage: CreateSolidBrush(COL_BG_STAGE),
                brush_edit: CreateSolidBrush(COL_BG_EDIT),
                brush_status: CreateSolidBrush(COL_STATUS_BG),
                brush_btn: CreateSolidBrush(COL_BG_BTN),
                brush_btn_pressed: CreateSolidBrush(COL_BG_BTN_PRESSED),
                brush_btn_active: CreateSolidBrush(COL_BG_BTN_ACTIVE),
                brush_btn_primary: CreateSolidBrush(COL_BG_BTN_PRIMARY),
                brush_btn_primary_pressed: CreateSolidBrush(COL_BG_BTN_PRIMARY_PRESSED),
                brush_border: CreateSolidBrush(COL_BORDER),
                brush_border_active: CreateSolidBrush(COL_BORDER_ACTIVE),
                brush_divider: CreateSolidBrush(COL_DIVIDER),
                pen_border: CreatePen(PS_SOLID, 1, COL_BORDER),
                pen_border_active: CreatePen(PS_SOLID, 1, COL_BORDER_ACTIVE),
            }
        }
    }

    unsafe fn recreate_fonts(&mut self, dpi: u32) {
        unsafe {
            if self.dpi == dpi {
                return;
            }
            self.dpi = dpi;
            DeleteObject(self.font_ui);
            DeleteObject(self.font_bold);
            DeleteObject(self.font_small);
            self.font_ui = make_yahei_font(scale_dpi(-14, dpi), 400);
            self.font_bold = make_yahei_font(scale_dpi(-14, dpi), 600);
            self.font_small = make_yahei_font(scale_dpi(-12, dpi), 400);
        }
    }
}

impl Drop for GdiResources {
    fn drop(&mut self) {
        unsafe {
            for obj in [
                self.font_ui,
                self.font_bold,
                self.font_small,
                self.brush_panel,
                self.brush_stage,
                self.brush_edit,
                self.brush_status,
                self.brush_btn,
                self.brush_btn_pressed,
                self.brush_btn_active,
                self.brush_btn_primary,
                self.brush_btn_primary_pressed,
                self.brush_border,
                self.brush_border_active,
                self.brush_divider,
                self.pen_border,
                self.pen_border_active,
            ] {
                if !obj.is_null() {
                    DeleteObject(obj);
                }
            }
        }
    }
}

unsafe fn make_yahei_font(height: i32, weight: i32) -> HFONT {
    let face = to_wide_null("Microsoft YaHei UI");
    unsafe {
        CreateFontW(
            height,
            0,
            0,
            0,
            weight,
            0,
            0,
            0,
            DEFAULT_CHARSET as u32,
            OUT_DEFAULT_PRECIS as u32,
            CLIP_DEFAULT_PRECIS as u32,
            CLEARTYPE_QUALITY as u32,
            0,
            face.as_ptr(),
        )
    }
}

struct AppState {
    hwnd: HWND,
    dpi: u32,
    gdi: GdiResources,
    controls: Controls,
    presets: Vec<PresetV2>,
    active_preset_idx: usize,
    preset: PresetV2,
    doc: SubtitleDocument,
    doc_path: Option<PathBuf>,
    doc_name: String,
    event_ids: Vec<usize>,
    event_idx: usize,
    worker: Option<RenderWorkerSupervisor>,
    render_w: u32,
    render_h: u32,
    backdrop_bgra: Vec<u8>,
    frame_bgra: Vec<u8>,
    status_text: String,
    has_frame: bool,
}

impl AppState {
    fn new(hwnd: HWND, dpi: u32) -> Self {
        let presets = builtin_presets();
        let active_preset_idx = 0usize;
        let preset = presets[active_preset_idx].clone();
        let doc = parse_subtitle_bytes(
            DEMO_SUBTITLE_ASS.as_bytes(),
            Some(Path::new("demo.ass")),
            Some("utf-8"),
        )
        .expect("embedded DEMO_SUBTITLE_ASS must parse");
        let event_ids = dialogue_event_ids(&doc);
        let (render_w, render_h) =
            compute_render_size(doc.ass.play_res.effective_x, doc.ass.play_res.effective_y);
        let gdi = unsafe { GdiResources::create(dpi) };

        Self {
            hwnd,
            dpi,
            gdi,
            controls: Controls::default(),
            presets,
            active_preset_idx,
            preset,
            doc,
            doc_path: None,
            doc_name: "Demo 双语字幕 (内置)".to_string(),
            event_ids,
            event_idx: 0,
            worker: None,
            render_w,
            render_h,
            backdrop_bgra: Vec::new(),
            frame_bgra: Vec::new(),
            status_text: "正在初始化 libass 渲染子进程...".to_string(),
            has_frame: false,
        }
    }

    fn init_worker_and_render(&mut self) {
        let cfg = WorkerConfig {
            initial_slot_pixels: (MAX_RENDER_W as usize) * (MAX_RENDER_H as usize),
            initial_font_index: Some(SystemFontIndex::load_system()),
            ..WorkerConfig::default()
        };
        match RenderWorkerSupervisor::new(cfg) {
            Ok(sup) => {
                self.worker = Some(sup);
                self.render_current();
            }
            Err(e) => {
                self.worker = None;
                self.has_frame = false;
                self.status_text = format!("渲染子进程启动失败: {e}");
                self.invalidate_stage();
            }
        }
    }

    fn ensure_backdrop(&mut self, w: u32, h: u32) {
        let expected = (w as usize) * (h as usize) * 4;
        if self.render_w != w || self.render_h != h || self.backdrop_bgra.len() != expected {
            self.render_w = w;
            self.render_h = h;
            self.backdrop_bgra = build_backdrop_bgra(w, h);
            self.frame_bgra.resize(expected, 0);
        }
    }

    fn stage_rect(&self) -> RECT {
        let mut rc = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        unsafe { GetClientRect(self.hwnd, &mut rc) };
        let lw = scale_dpi(LEFT_PANEL_W, self.dpi);
        let rw = scale_dpi(RIGHT_PANEL_W, self.dpi);
        let sh = scale_dpi(STATUS_BAR_H, self.dpi);
        RECT {
            left: lw,
            top: 0,
            right: (rc.right - rw).max(lw),
            bottom: (rc.bottom - sh).max(0),
        }
    }

    fn status_rect(&self) -> RECT {
        let mut rc = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        unsafe { GetClientRect(self.hwnd, &mut rc) };
        let lw = scale_dpi(LEFT_PANEL_W, self.dpi);
        let rw = scale_dpi(RIGHT_PANEL_W, self.dpi);
        let sh = scale_dpi(STATUS_BAR_H, self.dpi);
        RECT {
            left: lw,
            top: (rc.bottom - sh).max(0),
            right: (rc.right - rw).max(lw),
            bottom: rc.bottom,
        }
    }

    fn invalidate_stage(&self) {
        let sr = self.stage_rect();
        let st = self.status_rect();
        let combined = RECT {
            left: sr.left,
            top: sr.top,
            right: sr.right,
            bottom: st.bottom,
        };
        unsafe {
            InvalidateRect(self.hwnd, &combined, 0);
        }
    }

    fn render_current(&mut self) {
        let (w, h) = compute_render_size(
            self.doc.ass.play_res.effective_x,
            self.doc.ass.play_res.effective_y,
        );
        self.ensure_backdrop(w, h);

        let Some(&event_id) = self.event_ids.get(self.event_idx) else {
            self.frame_bgra.copy_from_slice(&self.backdrop_bgra);
            self.has_frame = true;
            self.status_text = format!("无对白事件  |  {}x{}  |  Micro-ASS 0 B", w, h);
            self.invalidate_stage();
            return;
        };

        let Some(ev) = self.doc.ass.find_event(event_id) else {
            return;
        };
        let timestamp_ms = (ev.time.start.to_ms() + ev.time.duration_cs() as u64 * 5) as i64;
        let opts = ConvertOptions {
            mode: TransformMode::Normal,
            selected_styles: Some(self.doc.recommended_style_names()),
            ..ConvertOptions::default()
        };
        let Some(micro) = build_micro_ass_for_event(&self.doc, event_id, &self.preset, &opts)
        else {
            self.status_text = "生成 Micro-ASS 失败".to_string();
            self.invalidate_stage();
            return;
        };
        let micro_bytes = micro.byte_len;

        let Some(sup) = self.worker.as_mut() else {
            self.frame_bgra.copy_from_slice(&self.backdrop_bgra);
            self.has_frame = true;
            self.invalidate_stage();
            return;
        };

        let req = RenderFrameRequest {
            width: w,
            height: h,
            timestamp_ms,
            ass_utf8: micro.ass_text.into_bytes(),
            refresh_fonts: false,
            crop_rect: None,
        };

        match sup.render_frame(&req) {
            Ok(frame) => {
                self.frame_bgra.copy_from_slice(&self.backdrop_bgra);
                let rgba = &frame.rgba_premultiplied;
                let fw = frame.width as usize;
                let fh = frame.height as usize;
                if fw == w as usize && fh == h as usize && rgba.len() == fw * fh * 4 {
                    for (dst, src) in self.frame_bgra.chunks_exact_mut(4).zip(rgba.chunks_exact(4)) {
                        let a = src[3];
                        if a == 0 {
                            continue;
                        }
                        if a == 255 {
                            dst[0] = src[2];
                            dst[1] = src[1];
                            dst[2] = src[0];
                            dst[3] = 255;
                        } else {
                            let inv_a = 255 - a as u32;
                            // Premultiplied source-over onto opaque BGRA backdrop
                            dst[0] = (src[2] as u32 + (dst[0] as u32 * inv_a + 127) / 255).min(255) as u8;
                            dst[1] = (src[1] as u32 + (dst[1] as u32 * inv_a + 127) / 255).min(255) as u8;
                            dst[2] = (src[0] as u32 + (dst[2] as u32 * inv_a + 127) / 255).min(255) as u8;
                            dst[3] = 255;
                        }
                    }
                }
                let ms = frame.render_time_us as f64 / 1000.0;
                let worker_tag = sup
                    .worker_pid()
                    .map(|p| format!("worker PID {p}"))
                    .unwrap_or_else(|| "worker".to_string());
                let missing_note = if frame.missing_fonts.is_empty() {
                    String::new()
                } else {
                    format!("  |  缺字体: {}", frame.missing_fonts.join(", "))
                };
                self.status_text = format!(
                    "渲染 {ms:.2} ms  |  {w}x{h}  |  Micro-ASS {micro_bytes} B  |  {worker_tag}{missing_note}"
                );
                self.has_frame = true;
            }
            Err(e) => {
                self.frame_bgra.copy_from_slice(&self.backdrop_bgra);
                self.status_text = format!("渲染失败: {e}");
                self.has_frame = true;
            }
        }
        self.invalidate_stage();
    }

    fn update_labels_and_sliders(&self) {
        let total = self.event_ids.len();
        let cur = if total == 0 { 0 } else { self.event_idx + 1 };
        let res = &self.doc.ass.play_res;
        let file_info = format!(
            "{}\nPlayRes: {}x{}  ({} 条对白)",
            self.doc_name, res.effective_x, res.effective_y, total
        );
        set_window_text(self.controls.lbl_file_info, &file_info);
        set_window_text(
            self.controls.lbl_event_counter,
            &format!("第 {cur} / {total} 句"),
        );

        let snippet = self
            .event_ids
            .get(self.event_idx)
            .and_then(|&id| self.doc.ass.find_event(id))
            .map(|ev| {
                let text = ev.visible_text().replace("\\N", "\n").replace("\\n", "\n");
                format!(
                    "{} → {}\n[{}]\n{}",
                    ev.time.start_str(),
                    ev.time.end_str(),
                    ev.style_name,
                    text
                )
            })
            .unwrap_or_default();
        set_window_text(self.controls.lbl_event_preview, &snippet);

        let zh_size = self.preset.chinese.size.round().clamp(24.0, 96.0) as i32;
        let outline_tenths = (self.preset.chinese.outline_width * 10.0)
            .round()
            .clamp(0.0, 60.0) as i32;
        let margin_v = self.preset.layout.margin_bottom.round().clamp(0.0, 200.0) as i32;

        unsafe {
            windows_sys::Win32::UI::WindowsAndMessaging::SendMessageW(
                self.controls.sld_zh_size,
                TBM_SETPOS,
                1,
                zh_size as isize,
            );
            windows_sys::Win32::UI::WindowsAndMessaging::SendMessageW(
                self.controls.sld_outline,
                TBM_SETPOS,
                1,
                outline_tenths as isize,
            );
            windows_sys::Win32::UI::WindowsAndMessaging::SendMessageW(
                self.controls.sld_margin_v,
                TBM_SETPOS,
                1,
                margin_v as isize,
            );
        }

        self.update_slider_labels();
        for &btn in &self.controls.preset_btns {
            unsafe { InvalidateRect(btn, null(), 0) };
        }
    }

    fn update_slider_labels(&self) {
        set_window_text(
            self.controls.lbl_zh_size,
            &format!("中文字号: {:.0} px", self.preset.chinese.size),
        );
        set_window_text(
            self.controls.lbl_outline,
            &format!("描边宽度: {:.1} px", self.preset.chinese.outline_width),
        );
        set_window_text(
            self.controls.lbl_margin_v,
            &format!("底边距: {:.0} px", self.preset.layout.margin_bottom),
        );
    }

    fn load_file(&mut self, path: &Path) {
        match parse_subtitle_file(path, None) {
            Ok(doc) => {
                self.doc_name = path
                    .file_name()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_else(|| path.display().to_string());
                self.doc_path = Some(path.to_path_buf());
                self.event_ids = dialogue_event_ids(&doc);
                self.event_idx = 0;
                self.doc = doc;
                self.update_labels_and_sliders();
                self.render_current();
            }
            Err(e) => {
                show_message(self.hwnd, "打开字幕失败", &format!("{e}"), true);
            }
        }
    }

    fn open_file_dialog(&mut self) {
        let mut buf = vec![0u16; 4096];
        let filter: Vec<u16> =
            "字幕文件 (*.ass;*.ssa;*.srt;*.vtt)\0*.ass;*.ssa;*.srt;*.vtt\0所有文件 (*.*)\0*.*\0\0"
                .encode_utf16()
                .collect();
        let title = to_wide_null("打开字幕文件");
        let mut ofn: OPENFILENAMEW = unsafe { std::mem::zeroed() };
        ofn.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
        ofn.hwndOwner = self.hwnd;
        ofn.lpstrFilter = filter.as_ptr();
        ofn.lpstrFile = buf.as_mut_ptr();
        ofn.nMaxFile = buf.len() as u32;
        ofn.lpstrTitle = title.as_ptr();
        ofn.Flags = OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR;
        if unsafe { GetOpenFileNameW(&mut ofn) } != 0 {
            let path = PathBuf::from(from_wide_null(&buf));
            self.load_file(&path);
        }
    }

    fn export_ass_dialog(&self) {
        let default_name = match &self.doc_path {
            Some(p) => {
                let stem = p
                    .file_stem()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_else(|| "subtitle".to_string());
                format!("{stem}.twinsub.ass")
            }
            None => "demo.twinsub.ass".to_string(),
        };
        let mut buf = vec![0u16; 4096];
        let init = to_wide_null(&default_name);
        let copy_len = init.len().min(buf.len());
        buf[..copy_len].copy_from_slice(&init[..copy_len]);

        let filter: Vec<u16> = "ASS 字幕 (*.ass)\0*.ass\0所有文件 (*.*)\0*.*\0\0"
            .encode_utf16()
            .collect();
        let title = to_wide_null("导出美化后 ASS（非覆盖安全落盘）");
        let def_ext = to_wide_null("ass");
        let mut ofn: OPENFILENAMEW = unsafe { std::mem::zeroed() };
        ofn.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
        ofn.hwndOwner = self.hwnd;
        ofn.lpstrFilter = filter.as_ptr();
        ofn.lpstrFile = buf.as_mut_ptr();
        ofn.nMaxFile = buf.len() as u32;
        ofn.lpstrTitle = title.as_ptr();
        ofn.lpstrDefExt = def_ext.as_ptr();
        ofn.Flags = OFN_NOCHANGEDIR | OFN_PATHMUSTEXIST;

        if unsafe { GetSaveFileNameW(&mut ofn) } == 0 {
            return;
        }

        let target = PathBuf::from(from_wide_null(&buf));
        let opts = ConvertOptions {
            mode: TransformMode::Normal,
            selected_styles: Some(self.doc.recommended_style_names()),
            ..ConvertOptions::default()
        };
        let result = convert_document(&self.doc, &self.preset, &opts);
        let mut protected = HashSet::new();
        if let Some(src) = &self.doc_path {
            protected.insert(src.clone());
        }
        match atomic_write_non_overwriting(&target, result.ass_text.as_bytes(), &protected) {
            Ok(written_path) => {
                show_message(
                    self.hwnd,
                    "导出成功",
                    &format!(
                        "已安全导出至：\n{}\n\n处理 {} 条 / 美化 {} 条 / 透传 {} 条",
                        written_path.display(),
                        result.stats.total_events,
                        result.stats.transformed_events,
                        result.stats.passthrough_events
                    ),
                    false,
                );
            }
            Err(e) => {
                show_message(self.hwnd, "导出失败", &format!("{e}"), true);
            }
        }
    }

    fn apply_fonts(&self) {
        let c = &self.controls;
        for h in [
            c.lbl_file_info,
            c.btn_open,
            c.btn_prev,
            c.btn_next,
            c.lbl_event_counter,
            c.btn_export,
            c.edit_ime,
            c.lbl_zh_size,
            c.lbl_outline,
            c.lbl_margin_v,
        ] {
            set_font(h, self.gdi.font_ui);
        }
        for h in [c.lbl_left_title, c.lbl_presets_title, c.lbl_ime_title] {
            set_font(h, self.gdi.font_bold);
        }
        for h in [c.lbl_event_preview, c.lbl_drop_hint] {
            set_font(h, self.gdi.font_small);
        }
        for &h in &c.preset_btns {
            set_font(h, self.gdi.font_small);
        }
    }

    fn layout_controls(&self) {
        let mut rc = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        unsafe { GetClientRect(self.hwnd, &mut rc) };
        let w = rc.right;
        let h = rc.bottom;
        let d = self.dpi;
        let s = |v: i32| scale_dpi(v, d);

        let lw = s(LEFT_PANEL_W);
        let rw = s(RIGHT_PANEL_W);
        let pad = s(16);
        let c = &self.controls;

        // Left panel layout
        let lx = pad;
        let linw = lw - pad * 2;
        let mut y = pad;
        move_ctrl(c.lbl_left_title, lx, y, linw, s(24));
        y += s(28);
        move_ctrl(c.lbl_file_info, lx, y, linw, s(48));
        y += s(54);
        move_ctrl(c.btn_open, lx, y, linw, s(36));
        y += s(48);

        let half = (linw - s(8)) / 2;
        move_ctrl(c.btn_prev, lx, y, half, s(32));
        move_ctrl(c.btn_next, lx + half + s(8), y, linw - half - s(8), s(32));
        y += s(40);
        move_ctrl(c.lbl_event_counter, lx, y, linw, s(24));
        y += s(28);
        let preview_h = (h - y - s(64)).max(s(60));
        move_ctrl(c.lbl_event_preview, lx, y, linw, preview_h);
        move_ctrl(c.lbl_drop_hint, lx, (h - s(48)).max(y + s(20)), linw, s(36));

        // Right panel layout
        let rx = (w - rw) + pad;
        let rinw = rw - pad * 2;
        let mut ry = pad;
        move_ctrl(c.lbl_presets_title, rx, ry, rinw, s(24));
        ry += s(28);

        let btn_gap = s(8);
        let btn_w = (rinw - btn_gap) / 2;
        let btn_h = s(32);
        for (i, &btn) in c.preset_btns.iter().enumerate() {
            let col = (i % 2) as i32;
            let row = (i / 2) as i32;
            let bx = rx + col * (btn_w + btn_gap);
            let by = ry + row * (btn_h + s(6));
            move_ctrl(btn, bx, by, btn_w, btn_h);
        }
        let rows = ((c.preset_btns.len() + 1) / 2) as i32;
        ry += rows * (btn_h + s(6)) + s(16);

        // 3 sliders
        move_ctrl(c.lbl_zh_size, rx, ry, rinw, s(22));
        ry += s(22);
        move_ctrl(c.sld_zh_size, rx - s(4), ry, rinw + s(8), s(28));
        ry += s(36);

        move_ctrl(c.lbl_outline, rx, ry, rinw, s(22));
        ry += s(22);
        move_ctrl(c.sld_outline, rx - s(4), ry, rinw + s(8), s(28));
        ry += s(36);

        move_ctrl(c.lbl_margin_v, rx, ry, rinw, s(22));
        ry += s(22);
        move_ctrl(c.sld_margin_v, rx - s(4), ry, rinw + s(8), s(28));
        ry += s(42);

        // IME test Edit box
        move_ctrl(c.lbl_ime_title, rx, ry, rinw, s(22));
        ry += s(24);
        move_ctrl(c.edit_ime, rx, ry, rinw, s(30));

        // Export button anchored at bottom
        move_ctrl(c.btn_export, rx, (h - s(54)).max(ry + s(40)), rinw, s(38));

        self.invalidate_stage();
    }

    fn create_controls(&mut self, hinst: *mut c_void) {
        let hwnd = self.hwnd;
        let c = &mut self.controls;

        c.lbl_left_title = make_static(hwnd, hinst, "字幕与导航", SS_LEFTNOWORDWRAP);
        c.lbl_file_info = make_static(hwnd, hinst, "", SS_LEFT);
        c.btn_open = make_button(hwnd, hinst, "打开字幕", ID_BTN_OPEN);
        c.btn_prev = make_button(hwnd, hinst, "上一句", ID_BTN_PREV);
        c.btn_next = make_button(hwnd, hinst, "下一句", ID_BTN_NEXT);
        c.lbl_event_counter = make_static(hwnd, hinst, "", SS_LEFTNOWORDWRAP);
        c.lbl_event_preview = make_static(hwnd, hinst, "", SS_LEFT);
        c.lbl_drop_hint = make_static(
            hwnd,
            hinst,
            "提示：支持直接拖入\n.ass / .ssa / .srt / .vtt",
            SS_LEFT,
        );

        c.lbl_presets_title = make_static(hwnd, hinst, "预设风格 (8)", SS_LEFTNOWORDWRAP);
        c.preset_btns = self
            .presets
            .iter()
            .enumerate()
            .map(|(i, p)| make_button(hwnd, hinst, &p.name, ID_PRESET_BASE + i))
            .collect();

        c.lbl_zh_size = make_static(hwnd, hinst, "中文字号", SS_LEFTNOWORDWRAP);
        c.sld_zh_size = make_trackbar(hwnd, hinst, ID_SLIDER_ZH_SIZE, 24, 96);

        c.lbl_outline = make_static(hwnd, hinst, "描边宽度", SS_LEFTNOWORDWRAP);
        c.sld_outline = make_trackbar(hwnd, hinst, ID_SLIDER_OUTLINE, 0, 60);

        c.lbl_margin_v = make_static(hwnd, hinst, "底边距", SS_LEFTNOWORDWRAP);
        c.sld_margin_v = make_trackbar(hwnd, hinst, ID_SLIDER_MARGIN_V, 0, 200);

        c.lbl_ime_title = make_static(hwnd, hinst, "中文输入测试 (IME)", SS_LEFTNOWORDWRAP);
        let edit_cls = to_wide_null("EDIT");
        let edit_txt = to_wide_null("微软拼音 IME 测试");
        c.edit_ime = unsafe {
            CreateWindowExW(
                WS_EX_CLIENTEDGE,
                edit_cls.as_ptr(),
                edit_txt.as_ptr(),
                WS_CHILD | WS_VISIBLE | WS_TABSTOP | ES_AUTOHSCROLL as u32,
                0,
                0,
                100,
                26,
                hwnd,
                ID_EDIT_IME as *mut c_void,
                hinst,
                null(),
            )
        };

        c.btn_export = make_button(hwnd, hinst, "导出 ASS", ID_BTN_EXPORT);

        self.apply_fonts();
        self.update_labels_and_sliders();
        self.layout_controls();
    }

    fn paint_stage_and_status(&self) {
        let mut ps: PAINTSTRUCT = unsafe { std::mem::zeroed() };
        let hdc = unsafe { BeginPaint(self.hwnd, &mut ps) };
        if hdc.is_null() {
            return;
        }
        unsafe {
            let mut client = RECT {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            };
            GetClientRect(self.hwnd, &mut client);
            let lw = scale_dpi(LEFT_PANEL_W, self.dpi);
            let rw = scale_dpi(RIGHT_PANEL_W, self.dpi);
            let sh = scale_dpi(STATUS_BAR_H, self.dpi);

            // Panel backgrounds and crisp 1px dividers
            let left_rc = RECT {
                left: 0,
                top: 0,
                right: lw,
                bottom: client.bottom,
            };
            FillRect(hdc, &left_rc, self.gdi.brush_panel);
            let right_rc = RECT {
                left: (client.right - rw).max(lw),
                top: 0,
                right: client.right,
                bottom: client.bottom,
            };
            FillRect(hdc, &right_rc, self.gdi.brush_panel);
            let div_l = RECT {
                left: lw - 1,
                top: 0,
                right: lw,
                bottom: client.bottom,
            };
            FillRect(hdc, &div_l, self.gdi.brush_divider);
            let div_r = RECT {
                left: right_rc.left,
                top: 0,
                right: right_rc.left + 1,
                bottom: client.bottom,
            };
            FillRect(hdc, &div_r, self.gdi.brush_divider);

            // Double-buffered center stage
            let stage = self.stage_rect();
            let sw = stage.right - stage.left;
            let s_h = stage.bottom - stage.top;
            if sw > 0 && s_h > 0 {
                let mem_dc = CreateCompatibleDC(hdc);
                let bmp = CreateCompatibleBitmap(hdc, sw, s_h);
                if !mem_dc.is_null() && !bmp.is_null() {
                    let old_bmp = SelectObject(mem_dc, bmp);
                    let local_rc = RECT {
                        left: 0,
                        top: 0,
                        right: sw,
                        bottom: s_h,
                    };
                    FillRect(mem_dc, &local_rc, self.gdi.brush_stage);

                    if self.has_frame
                        && self.render_w > 0
                        && self.render_h > 0
                        && self.frame_bgra.len()
                            == (self.render_w as usize) * (self.render_h as usize) * 4
                    {
                        let margin = scale_dpi(18, self.dpi);
                        let avail_w = (sw - margin * 2).max(1) as f64;
                        let avail_h = (s_h - margin * 2).max(1) as f64;
                        let aspect = self.render_w as f64 / self.render_h as f64;
                        let (dw, dh) = if avail_w / avail_h >= aspect {
                            ((avail_h * aspect).round() as i32, avail_h.round() as i32)
                        } else {
                            (avail_w.round() as i32, (avail_w / aspect).round() as i32)
                        };
                        let dx = (sw - dw) / 2;
                        let dy = (s_h - dh) / 2;

                        let bmi = BITMAPINFO {
                            bmiHeader: BITMAPINFOHEADER {
                                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                                biWidth: self.render_w as i32,
                                biHeight: -(self.render_h as i32), // top-down DIB
                                biPlanes: 1,
                                biBitCount: 32,
                                biCompression: BI_RGB,
                                biSizeImage: 0,
                                biXPelsPerMeter: 0,
                                biYPelsPerMeter: 0,
                                biClrUsed: 0,
                                biClrImportant: 0,
                            },
                            bmiColors: [std::mem::zeroed(); 1],
                        };

                        SetStretchBltMode(mem_dc, HALFTONE as i32);
                        SetBrushOrgEx(mem_dc, 0, 0, null_mut());
                        StretchDIBits(
                            mem_dc,
                            dx,
                            dy,
                            dw,
                            dh,
                            0,
                            0,
                            self.render_w as i32,
                            self.render_h as i32,
                            self.frame_bgra.as_ptr() as *const c_void,
                            &bmi,
                            DIB_RGB_COLORS,
                            SRCCOPY,
                        );

                        let border_rc = RECT {
                            left: dx - 1,
                            top: dy - 1,
                            right: dx + dw + 1,
                            bottom: dy + dh + 1,
                        };
                        FrameRect(mem_dc, &border_rc, self.gdi.brush_border);
                    }

                    BitBlt(hdc, stage.left, stage.top, sw, s_h, mem_dc, 0, 0, SRCCOPY);
                    SelectObject(mem_dc, old_bmp);
                }
                if !bmp.is_null() {
                    DeleteObject(bmp);
                }
                if !mem_dc.is_null() {
                    DeleteDC(mem_dc);
                }
            }

            // Bottom status bar
            let status_rc = RECT {
                left: lw,
                top: (client.bottom - sh).max(0),
                right: right_rc.left,
                bottom: client.bottom,
            };
            FillRect(hdc, &status_rc, self.gdi.brush_status);
            let div_s = RECT {
                left: status_rc.left,
                top: status_rc.top,
                right: status_rc.right,
                bottom: status_rc.top + 1,
            };
            FillRect(hdc, &div_s, self.gdi.brush_divider);

            let old_font = SelectObject(hdc, self.gdi.font_small);
            SetBkMode(hdc, TRANSPARENT as i32);
            SetTextColor(hdc, COL_TEXT_SECONDARY);
            let mut text_rc = RECT {
                left: status_rc.left + scale_dpi(12, self.dpi),
                top: status_rc.top,
                right: status_rc.right - scale_dpi(12, self.dpi),
                bottom: status_rc.bottom,
            };
            let wide_status = to_wide_null(&self.status_text);
            DrawTextW(
                hdc,
                wide_status.as_ptr(),
                (wide_status.len() - 1) as i32,
                &mut text_rc,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE,
            );
            SelectObject(hdc, old_font);

            EndPaint(self.hwnd, &ps);
        }
    }

    fn draw_owner_button(&self, dis: &DRAWITEMSTRUCT) {
        let id = dis.CtlID as usize;
        let pressed = (dis.itemState & ODS_SELECTED) != 0;
        let is_primary = id == ID_BTN_EXPORT;
        let is_active_preset = id >= ID_PRESET_BASE
            && id < ID_PRESET_BASE + self.presets.len()
            && (id - ID_PRESET_BASE) == self.active_preset_idx;

        let (bg_brush, pen) = if is_primary {
            (
                if pressed {
                    self.gdi.brush_btn_primary_pressed
                } else {
                    self.gdi.brush_btn_primary
                },
                self.gdi.pen_border_active,
            )
        } else if is_active_preset {
            (
                if pressed {
                    self.gdi.brush_btn_pressed
                } else {
                    self.gdi.brush_btn_active
                },
                self.gdi.pen_border_active,
            )
        } else {
            (
                if pressed {
                    self.gdi.brush_btn_pressed
                } else {
                    self.gdi.brush_btn
                },
                self.gdi.pen_border,
            )
        };

        let text = match id {
            ID_BTN_OPEN => "打开字幕",
            ID_BTN_PREV => "上一句",
            ID_BTN_NEXT => "下一句",
            ID_BTN_EXPORT => "导出 ASS",
            x if x >= ID_PRESET_BASE && x < ID_PRESET_BASE + self.presets.len() => {
                self.presets[x - ID_PRESET_BASE].name.as_str()
            }
            _ => "",
        };

        let hdc = dis.hDC;
        let mut rc = dis.rcItem;
        unsafe {
            FillRect(hdc, &rc, self.gdi.brush_panel);
            let old_brush = SelectObject(hdc, bg_brush);
            let old_pen = SelectObject(hdc, pen);
            let radius = scale_dpi(6, self.dpi);
            RoundRect(hdc, rc.left, rc.top, rc.right, rc.bottom, radius, radius);
            SelectObject(hdc, old_brush);
            SelectObject(hdc, old_pen);

            let font = if id >= ID_PRESET_BASE && id < ID_PRESET_BASE + self.presets.len() {
                self.gdi.font_small
            } else {
                self.gdi.font_ui
            };
            let old_font = SelectObject(hdc, font);
            SetBkMode(hdc, TRANSPARENT as i32);
            SetTextColor(
                hdc,
                if is_active_preset && !is_primary {
                    COL_TEXT_ACCENT
                } else {
                    COL_TEXT_PRIMARY
                },
            );
            let wide = to_wide_null(text);
            DrawTextW(
                hdc,
                wide.as_ptr(),
                (wide.len() - 1) as i32,
                &mut rc,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE,
            );
            SelectObject(hdc, old_font);
        }
    }
}

fn make_static(parent: HWND, hinst: *mut c_void, text: &str, extra_style: u32) -> HWND {
    let cls = to_wide_null("STATIC");
    let txt = to_wide_null(text);
    unsafe {
        CreateWindowExW(
            0,
            cls.as_ptr(),
            txt.as_ptr(),
            WS_CHILD | WS_VISIBLE | extra_style,
            0,
            0,
            100,
            24,
            parent,
            null_mut(),
            hinst,
            null(),
        )
    }
}

fn make_button(parent: HWND, hinst: *mut c_void, text: &str, id: usize) -> HWND {
    let cls = to_wide_null("BUTTON");
    let txt = to_wide_null(text);
    unsafe {
        CreateWindowExW(
            0,
            cls.as_ptr(),
            txt.as_ptr(),
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_OWNERDRAW as u32,
            0,
            0,
            100,
            32,
            parent,
            id as *mut c_void,
            hinst,
            null(),
        )
    }
}

fn make_trackbar(parent: HWND, hinst: *mut c_void, id: usize, min: i32, max: i32) -> HWND {
    let h = unsafe {
        CreateWindowExW(
            0,
            TRACKBAR_CLASSW,
            null(),
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | TBS_HORZ | TBS_AUTOTICKS,
            0,
            0,
            100,
            28,
            parent,
            id as *mut c_void,
            hinst,
            null(),
        )
    };
    let lparam = ((min as u16 as usize) | ((max as u16 as usize) << 16)) as isize;
    unsafe {
        windows_sys::Win32::UI::WindowsAndMessaging::SendMessageW(h, TBM_SETRANGE, 1, lparam);
    }
    h
}

fn set_font(hwnd: HWND, font: HFONT) {
    unsafe {
        windows_sys::Win32::UI::WindowsAndMessaging::SendMessageW(
            hwnd,
            windows_sys::Win32::UI::WindowsAndMessaging::WM_SETFONT,
            font as usize,
            1,
        );
    }
}

fn set_window_text(hwnd: HWND, text: &str) {
    let wide = to_wide_null(text);
    unsafe { SetWindowTextW(hwnd, wide.as_ptr()) };
}

fn move_ctrl(hwnd: HWND, x: i32, y: i32, w: i32, h: i32) {
    unsafe {
        SetWindowPos(hwnd, null_mut(), x, y, w.max(1), h.max(1), SWP_NOZORDER);
    }
}

fn show_message(hwnd: HWND, title: &str, body: &str, is_error: bool) {
    let t = to_wide_null(title);
    let b = to_wide_null(body);
    let flags = MB_OK | if is_error { MB_ICONERROR } else { MB_ICONINFORMATION };
    unsafe {
        MessageBoxW(hwnd, b.as_ptr(), t.as_ptr(), flags);
    }
}

fn is_supported_subtitle(path: &Path) -> bool {
    matches!(
        path.extension()
            .and_then(|e| e.to_str())
            .map(|s| s.to_ascii_lowercase())
            .as_deref(),
        Some("ass" | "ssa" | "srt" | "vtt")
    )
}

unsafe fn state_mut(hwnd: HWND) -> Option<&'static mut AppState> {
    unsafe {
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut AppState;
        if ptr.is_null() {
            None
        } else {
            Some(&mut *ptr)
        }
    }
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    unsafe {
        match msg {
            WM_NCCREATE => {
                let cs = &*(lparam as *const CREATESTRUCTW);
                let dpi = GetDpiForWindow(hwnd).max(96);
                let state = Box::new(AppState::new(hwnd, dpi));
                let raw = Box::into_raw(state);
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, raw as isize);
                let _ = cs;
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_CREATE => {
                let hinst = GetModuleHandleW(null());
                if let Some(st) = state_mut(hwnd) {
                    st.create_controls(hinst);
                }
                DragAcceptFiles(hwnd, 1);
                0
            }
            WM_GETMINMAXINFO => {
                let mmi = &mut *(lparam as *mut MINMAXINFO);
                let dpi = GetDpiForWindow(hwnd).max(96);
                let mut rc = RECT {
                    left: 0,
                    top: 0,
                    right: scale_dpi(MIN_CLIENT_W, dpi),
                    bottom: scale_dpi(MIN_CLIENT_H, dpi),
                };
                AdjustWindowRectExForDpi(&mut rc, WS_OVERLAPPEDWINDOW, 0, 0, dpi);
                mmi.ptMinTrackSize.x = rc.right - rc.left;
                mmi.ptMinTrackSize.y = rc.bottom - rc.top;
                0
            }
            WM_DPICHANGED => {
                let new_dpi = (wparam & 0xFFFF) as u32;
                let suggested = &*(lparam as *const RECT);
                if let Some(st) = state_mut(hwnd) {
                    st.dpi = new_dpi.max(96);
                    st.gdi.recreate_fonts(st.dpi);
                    st.apply_fonts();
                    SetWindowPos(
                        hwnd,
                        null_mut(),
                        suggested.left,
                        suggested.top,
                        suggested.right - suggested.left,
                        suggested.bottom - suggested.top,
                        SWP_NOZORDER,
                    );
                    st.layout_controls();
                }
                0
            }
            WM_SIZE => {
                if let Some(st) = state_mut(hwnd) {
                    st.layout_controls();
                }
                0
            }
            WM_ERASEBKGND => 1,
            WM_PAINT => {
                if let Some(st) = state_mut(hwnd) {
                    st.paint_stage_and_status();
                    0
                } else {
                    DefWindowProcW(hwnd, msg, wparam, lparam)
                }
            }
            WM_CTLCOLORSTATIC => {
                let hdc = wparam as HDC;
                if let Some(st) = state_mut(hwnd) {
                    SetBkColor(hdc, COL_BG_PANEL);
                    SetBkMode(hdc, TRANSPARENT as i32);
                    let target = lparam as HWND;
                    let color = if target == st.controls.lbl_left_title
                        || target == st.controls.lbl_presets_title
                        || target == st.controls.lbl_ime_title
                    {
                        COL_TEXT_PRIMARY
                    } else if target == st.controls.lbl_event_counter {
                        COL_TEXT_ACCENT
                    } else {
                        COL_TEXT_SECONDARY
                    };
                    SetTextColor(hdc, color);
                    st.gdi.brush_panel as isize
                } else {
                    DefWindowProcW(hwnd, msg, wparam, lparam)
                }
            }
            WM_CTLCOLORBTN => {
                if let Some(st) = state_mut(hwnd) {
                    st.gdi.brush_panel as isize
                } else {
                    DefWindowProcW(hwnd, msg, wparam, lparam)
                }
            }
            WM_CTLCOLOREDIT => {
                let hdc = wparam as HDC;
                if let Some(st) = state_mut(hwnd) {
                    SetBkColor(hdc, COL_BG_EDIT);
                    SetTextColor(hdc, COL_TEXT_PRIMARY);
                    st.gdi.brush_edit as isize
                } else {
                    DefWindowProcW(hwnd, msg, wparam, lparam)
                }
            }
            WM_DRAWITEM => {
                let dis = &*(lparam as *const DRAWITEMSTRUCT);
                if dis.CtlType == ODT_BUTTON {
                    if let Some(st) = state_mut(hwnd) {
                        st.draw_owner_button(dis);
                        return 1;
                    }
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_COMMAND => {
                let id = wparam & 0xFFFF;
                if let Some(st) = state_mut(hwnd) {
                    match id {
                        ID_BTN_OPEN => st.open_file_dialog(),
                        ID_BTN_PREV => {
                            if st.event_idx > 0 {
                                st.event_idx -= 1;
                                st.update_labels_and_sliders();
                                st.render_current();
                            }
                        }
                        ID_BTN_NEXT => {
                            if st.event_idx + 1 < st.event_ids.len() {
                                st.event_idx += 1;
                                st.update_labels_and_sliders();
                                st.render_current();
                            }
                        }
                        ID_BTN_EXPORT => st.export_ass_dialog(),
                        x if x >= ID_PRESET_BASE && x < ID_PRESET_BASE + st.presets.len() => {
                            let idx = x - ID_PRESET_BASE;
                            st.active_preset_idx = idx;
                            st.preset = st.presets[idx].clone();
                            st.update_labels_and_sliders();
                            st.render_current();
                        }
                        _ => {}
                    }
                }
                0
            }
            WM_HSCROLL => {
                let src = lparam as HWND;
                if let Some(st) = state_mut(hwnd) {
                    let pos = windows_sys::Win32::UI::WindowsAndMessaging::SendMessageW(
                        src, TBM_GETPOS, 0, 0,
                    ) as f32;
                    let mut changed = false;
                    if src == st.controls.sld_zh_size {
                        st.preset.chinese.size = pos.clamp(24.0, 96.0);
                        changed = true;
                    } else if src == st.controls.sld_outline {
                        st.preset.chinese.outline_width = (pos / 10.0).clamp(0.0, 6.0);
                        changed = true;
                    } else if src == st.controls.sld_margin_v {
                        st.preset.layout.margin_bottom = pos.clamp(0.0, 200.0);
                        changed = true;
                    }
                    if changed {
                        st.update_slider_labels();
                        st.render_current();
                    }
                }
                0
            }
            WM_DROPFILES => {
                let hdrop = wparam as HDROP;
                let len = DragQueryFileW(hdrop, 0, null_mut(), 0);
                if len > 0 {
                    let mut buf = vec![0u16; len as usize + 1];
                    DragQueryFileW(hdrop, 0, buf.as_mut_ptr(), len + 1);
                    DragFinish(hdrop);
                    let path = PathBuf::from(from_wide_null(&buf));
                    if is_supported_subtitle(&path) {
                        if let Some(st) = state_mut(hwnd) {
                            st.load_file(&path);
                        }
                    } else {
                        show_message(
                            hwnd,
                            "不支持的文件格式",
                            "仅支持 .ass / .ssa / .srt / .vtt 字幕文件。",
                            true,
                        );
                    }
                } else {
                    DragFinish(hdrop);
                }
                0
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                0
            }
            WM_NCDESTROY => {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut AppState;
                if !ptr.is_null() {
                    SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                    drop(Box::from_raw(ptr));
                }
                0
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}

fn main() {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);

        let icc = INITCOMMONCONTROLSEX {
            dwSize: std::mem::size_of::<INITCOMMONCONTROLSEX>() as u32,
            dwICC: ICC_BAR_CLASSES,
        };
        InitCommonControlsEx(&icc);

        let hinst = GetModuleHandleW(null());
        let cls_name = to_wide_null("TwinSubExpWin32Window");
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: 0,
            lpfnWndProc: Some(wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinst,
            hIcon: null_mut(),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            hbrBackground: null_mut(),
            lpszMenuName: null(),
            lpszClassName: cls_name.as_ptr(),
            hIconSm: null_mut(),
        };
        if RegisterClassExW(&wc) == 0 {
            return;
        }

        // Compute DPI-scaled initial 1140x660 logical client area centered on primary screen
        let screen_dc = GetDC(null_mut());
        let dpi = if !screen_dc.is_null() {
            let log_pixels_x = windows_sys::Win32::Graphics::Gdi::GetDeviceCaps(
                screen_dc,
                windows_sys::Win32::Graphics::Gdi::LOGPIXELSX as i32,
            );
            ReleaseDC(null_mut(), screen_dc);
            if log_pixels_x > 0 {
                log_pixels_x as u32
            } else {
                96
            }
        } else {
            96
        };

        let mut rc = RECT {
            left: 0,
            top: 0,
            right: scale_dpi(INITIAL_CLIENT_W, dpi),
            bottom: scale_dpi(INITIAL_CLIENT_H, dpi),
        };
        AdjustWindowRectExForDpi(&mut rc, WS_OVERLAPPEDWINDOW, 0, 0, dpi);
        let win_w = rc.right - rc.left;
        let win_h = rc.bottom - rc.top;
        let scr_w = GetSystemMetrics(SM_CXSCREEN);
        let scr_h = GetSystemMetrics(SM_CYSCREEN);
        let x = if scr_w > win_w {
            (scr_w - win_w) / 2
        } else {
            CW_USEDEFAULT
        };
        let y = if scr_h > win_h {
            (scr_h - win_h) / 2
        } else {
            CW_USEDEFAULT
        };

        let title = to_wide_null("TwinSub v2 PoC (Win32 Native)");
        let hwnd = CreateWindowExW(
            0,
            cls_name.as_ptr(),
            title.as_ptr(),
            WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
            x,
            y,
            win_w,
            win_h,
            null_mut(),
            null_mut(),
            hinst,
            null(),
        );
        if hwnd.is_null() {
            return;
        }

        ShowWindow(hwnd, SW_SHOW);

        if let Some(st) = state_mut(hwnd) {
            st.init_worker_and_render();
        }

        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        let _ = ptr::null::<u8>();
    }
}
