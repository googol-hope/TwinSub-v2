use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use twinsub_core::model::ast::{EventKind, PlayResInfo, SourceFormat};
use twinsub_core::model::ir::{BilingualTopology, StyleRecommendation};
use twinsub_core::{
    ConvertOptions, Diagnostic, SubtitleDocument, TransformMode, parse_subtitle_bytes,
};
use twinsub_render_client::{Rect, RenderWorkerSupervisor, SystemFontIndex, unpremultiply_rgba_pixel};

use crate::presets_store::PresetStore;

pub const DEMO_SUBTITLE_ASS: &str = r#"[Script Info]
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

pub struct LoadedSubtitleEntry {
    pub id: String,
    pub file_name: String,
    pub path: Option<PathBuf>,
    pub is_demo: bool,
    pub doc: SubtitleDocument,
    pub selected_styles: Vec<String>,
    pub excluded_events: HashSet<usize>,
    pub order_overrides: HashMap<usize, bool>,
    pub mode: TransformMode,
    pub encoding_override: Option<String>,
}

impl LoadedSubtitleEntry {
    pub fn from_document(
        file_name: String,
        path: Option<PathBuf>,
        is_demo: bool,
        doc: SubtitleDocument,
        encoding_override: Option<String>,
    ) -> Self {
        let selected_styles = doc.recommended_style_names();
        Self {
            id: Uuid::new_v4().to_string(),
            file_name,
            path,
            is_demo,
            doc,
            selected_styles,
            excluded_events: HashSet::new(),
            order_overrides: HashMap::new(),
            mode: TransformMode::Normal,
            encoding_override,
        }
    }

    pub fn to_convert_options(&self) -> ConvertOptions {
        ConvertOptions {
            mode: self.mode,
            selected_styles: Some(self.selected_styles.clone()),
            excluded_events: self.excluded_events.clone(),
            order_overrides: self.order_overrides.clone(),
            merge_dual_events: false,
            output_mode_override: None,
        }
    }

    pub fn to_summary(&self) -> FileSummaryDto {
        let events: Vec<EventSummaryDto> = self
            .doc
            .ass
            .events
            .iter()
            .enumerate()
            .filter(|(_, ev)| ev.kind == EventKind::Dialogue)
            .map(|(idx, ev)| {
                let topo = &self.doc.event_topologies[idx];
                let status = match topo {
                    BilingualTopology::Protected { .. } => "protected",
                    BilingualTopology::NeedsConfirmation { .. } => "needs_confirmation",
                    BilingualTopology::SingleEventMultiLine { .. }
                    | BilingualTopology::DualEventPair { .. }
                    | BilingualTopology::DualFilePair { .. } => "bilingual",
                    BilingualTopology::SingleLanguage { .. } => "single",
                };
                EventSummaryDto {
                    id: ev.id,
                    style_name: ev.style_name.clone(),
                    start_str: ev.time.start_str(),
                    end_str: ev.time.end_str(),
                    start_ms: ev.time.start.to_ms() as i64,
                    end_ms: ev.time.end.to_ms() as i64,
                    midpoint_ms: (ev.time.start.to_ms() + ev.time.duration_cs() as u64 * 5) as i64,
                    visible_text: ev.visible_text(),
                    status: status.to_string(),
                    excluded: self.excluded_events.contains(&ev.id),
                    order_override: self.order_overrides.get(&ev.id).copied(),
                }
            })
            .collect();

        FileSummaryDto {
            id: self.id.clone(),
            file_name: self.file_name.clone(),
            path: self.path.as_ref().map(|p| p.display().to_string()),
            is_demo: self.is_demo,
            source_format: self.doc.ass.source_format,
            encoding_detected: self.doc.ass.encoding_detected.clone(),
            encoding_override: self.encoding_override.clone(),
            play_res: self.doc.ass.play_res,
            total_events: events.len(),
            protected_count: self.doc.protected_event_count(),
            needs_confirmation_count: self.doc.needs_confirmation_count(),
            style_recommendations: self.doc.style_recommendations.clone(),
            selected_styles: self.selected_styles.clone(),
            mode: self.mode,
            events,
            diagnostics: self.doc.diagnostics.clone(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EventSummaryDto {
    pub id: usize,
    pub style_name: String,
    pub start_str: String,
    pub end_str: String,
    pub start_ms: i64,
    pub end_ms: i64,
    pub midpoint_ms: i64,
    pub visible_text: String,
    pub status: String,
    pub excluded: bool,
    pub order_override: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileSummaryDto {
    pub id: String,
    pub file_name: String,
    pub path: Option<String>,
    pub is_demo: bool,
    pub source_format: SourceFormat,
    pub encoding_detected: String,
    pub encoding_override: Option<String>,
    pub play_res: PlayResInfo,
    pub total_events: usize,
    pub protected_count: usize,
    pub needs_confirmation_count: usize,
    pub style_recommendations: Vec<StyleRecommendation>,
    pub selected_styles: Vec<String>,
    pub mode: TransformMode,
    pub events: Vec<EventSummaryDto>,
    pub diagnostics: Vec<Diagnostic>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewFrameMeta {
    pub generation: u64,
    pub variant: String,
    pub canvas_width: u32,
    pub canvas_height: u32,
    pub dirty_x: u32,
    pub dirty_y: u32,
    pub dirty_width: u32,
    pub dirty_height: u32,
    pub active_count: usize,
    pub render_time_us: u64,
    pub micro_ass_bytes: usize,
    pub missing_fonts: Vec<String>,
    pub warnings: Vec<String>,
    pub recovered_from_crash: bool,
}

/// Extract ONLY `dirty_rect` from `premul_rgba`, unpremultiply to straight RGBA for direct
/// Canvas `ImageData` rendering, and pack `[u32 LE meta_len][meta_json][dirty_rgba_bytes]`.
pub fn pack_binary_preview_frame(
    meta: &PreviewFrameMeta,
    premul_rgba: &[u8],
    full_w: u32,
    dirty: Option<Rect>,
) -> Result<Vec<u8>, String> {
    let meta_json = serde_json::to_vec(meta).map_err(|e| e.to_string())?;
    let meta_len = meta_json.len() as u32;

    let Some(rect) = dirty.filter(|r| !r.is_empty()) else {
        let mut out = Vec::with_capacity(4 + meta_json.len());
        out.extend_from_slice(&meta_len.to_le_bytes());
        out.extend_from_slice(&meta_json);
        return Ok(out);
    };

    let rw = rect.width as usize;
    let rh = rect.height as usize;
    let dirty_bytes = rw * rh * 4;
    let mut out = Vec::with_capacity(4 + meta_json.len() + dirty_bytes);
    out.extend_from_slice(&meta_len.to_le_bytes());
    out.extend_from_slice(&meta_json);

    let full_stride = full_w as usize * 4;
    let x0 = rect.x as usize;
    let y0 = rect.y as usize;
    for dy in 0..rh {
        let row_start = (y0 + dy) * full_stride + x0 * 4;
        let row_end = row_start + rw * 4;
        if row_end <= premul_rgba.len() {
            for px in premul_rgba[row_start..row_end].chunks_exact(4) {
                out.extend_from_slice(&unpremultiply_rgba_pixel(px[0], px[1], px[2], px[3]));
            }
        } else {
            out.resize(out.len() + rw * 4, 0);
        }
    }

    Ok(out)
}

pub struct WorkspaceState {
    pub files: Vec<LoadedSubtitleEntry>,
}

impl WorkspaceState {
    pub fn with_demo() -> Self {
        let doc = parse_subtitle_bytes(DEMO_SUBTITLE_ASS.as_bytes(), None, None)
            .expect("Built-in demo subtitle must parse cleanly");
        let demo = LoadedSubtitleEntry::from_document(
            "演示字幕 · 寂静之海 (双语)".to_string(),
            None,
            true,
            doc,
            None,
        );
        Self { files: vec![demo] }
    }
}

pub struct AppState {
    pub workspace: Mutex<WorkspaceState>,
    pub worker: Mutex<Option<RenderWorkerSupervisor>>,
    pub fonts: Mutex<SystemFontIndex>,
    pub preset_store: PresetStore,
}

impl AppState {
    pub fn new() -> Self {
        Self {
            workspace: Mutex::new(WorkspaceState::with_demo()),
            worker: Mutex::new(None),
            fonts: Mutex::new(SystemFontIndex::load_system()),
            preset_store: PresetStore::from_system_default(),
        }
    }
}
