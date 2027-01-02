use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use twinsub_core::model::ast::{EventKind, PlayResInfo, SourceFormat};
use twinsub_core::model::ir::{BilingualTopology, StyleRecommendation};
use twinsub_core::{
    ConvertOptions, Diagnostic, SubtitleDocument, TransformMode, parse_subtitle_bytes,
    parse_subtitle_file,
};
use twinsub_render_client::{Rect, RenderWorkerSupervisor, SystemFontIndex, unpremultiply_rgba_pixel};

use crate::batch_export::{BatchJobItem, BatchJobPayload};
use crate::presets_store::PresetStore;

pub const DEFAULT_MAX_CACHED_DISK_DOCS: usize = 8;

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

#[derive(Debug, Clone)]
pub enum QueueSource {
    Demo,
    DiskFile {
        path: PathBuf,
        file_size: u64,
        base_dir: Option<PathBuf>,
    },
    MemoryVirtual {
        suggested_out_path: Option<PathBuf>,
        origin_label: String,
    },
}

pub struct LoadedSubtitleEntry {
    pub id: String,
    pub file_name: String,
    pub source: QueueSource,
    pub source_format_hint: SourceFormat,
    pub doc: Option<SubtitleDocument>,
    pub load_error: Option<String>,
    pub last_accessed: u64,
    pub selected_styles: Vec<String>,
    pub scope_customized: bool,
    pub excluded_events: HashSet<usize>,
    pub order_overrides: HashMap<usize, bool>,
    pub mode: TransformMode,
    pub merge_dual_events: bool,
    pub encoding_override: Option<String>,
}

fn infer_format_from_path(path: &Path) -> SourceFormat {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .as_deref()
    {
        Some("ass") => SourceFormat::Ass,
        Some("ssa") => SourceFormat::Ssa,
        Some("vtt") => SourceFormat::WebVtt,
        _ => SourceFormat::Srt,
    }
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
        let source_format_hint = doc.ass.source_format;
        let source = if is_demo {
            QueueSource::Demo
        } else if let Some(p) = path {
            let file_size = std::fs::metadata(&p).map(|m| m.len()).unwrap_or(0);
            QueueSource::DiskFile {
                path: p,
                file_size,
                base_dir: None,
            }
        } else {
            QueueSource::MemoryVirtual {
                suggested_out_path: None,
                origin_label: "内存字幕".to_string(),
            }
        };
        Self {
            id: Uuid::new_v4().to_string(),
            file_name,
            source,
            source_format_hint,
            doc: Some(doc),
            load_error: None,
            last_accessed: 0,
            selected_styles,
            scope_customized: false,
            excluded_events: HashSet::new(),
            order_overrides: HashMap::new(),
            mode: TransformMode::Normal,
            merge_dual_events: false,
            encoding_override,
        }
    }

    pub fn from_virtual_document(
        file_name: String,
        origin_label: String,
        suggested_out_path: Option<PathBuf>,
        doc: SubtitleDocument,
        merge_dual_events: bool,
    ) -> Self {
        let selected_styles = doc.recommended_style_names();
        let source_format_hint = doc.ass.source_format;
        Self {
            id: Uuid::new_v4().to_string(),
            file_name,
            source: QueueSource::MemoryVirtual {
                suggested_out_path,
                origin_label,
            },
            source_format_hint,
            doc: Some(doc),
            load_error: None,
            last_accessed: 0,
            selected_styles,
            scope_customized: false,
            excluded_events: HashSet::new(),
            order_overrides: HashMap::new(),
            mode: TransformMode::Normal,
            merge_dual_events,
            encoding_override: None,
        }
    }

    pub fn lazy_from_disk(path: PathBuf, base_dir: Option<PathBuf>) -> Self {
        let file_name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| path.display().to_string());
        let file_size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        let source_format_hint = infer_format_from_path(&path);
        Self {
            id: Uuid::new_v4().to_string(),
            file_name,
            source: QueueSource::DiskFile {
                path,
                file_size,
                base_dir,
            },
            source_format_hint,
            doc: None,
            load_error: None,
            last_accessed: 0,
            selected_styles: Vec::new(),
            scope_customized: false,
            excluded_events: HashSet::new(),
            order_overrides: HashMap::new(),
            mode: TransformMode::Normal,
            merge_dual_events: false,
            encoding_override: None,
        }
    }

    pub fn is_demo(&self) -> bool {
        matches!(self.source, QueueSource::Demo)
    }

    pub fn disk_path(&self) -> Option<&Path> {
        match &self.source {
            QueueSource::DiskFile { path, .. } => Some(path.as_path()),
            _ => None,
        }
    }

    pub fn suggested_out_path(&self) -> Option<&Path> {
        match &self.source {
            QueueSource::MemoryVirtual {
                suggested_out_path, ..
            } => suggested_out_path.as_deref(),
            _ => None,
        }
    }

    pub fn to_convert_options(&self) -> ConvertOptions {
        ConvertOptions {
            mode: self.mode,
            selected_styles: if self.scope_customized || self.doc.is_some() {
                Some(self.selected_styles.clone())
            } else {
                None
            },
            excluded_events: self.excluded_events.clone(),
            order_overrides: self.order_overrides.clone(),
            merge_dual_events: self.merge_dual_events,
            output_mode_override: None,
        }
    }

    pub fn to_summary(&self) -> FileSummaryDto {
        let (path_str, file_size_bytes, origin_label) = match &self.source {
            QueueSource::Demo => (None, DEMO_SUBTITLE_ASS.len() as u64, Some("演示".to_string())),
            QueueSource::DiskFile { path, file_size, .. } => {
                (Some(path.display().to_string()), *file_size, None)
            }
            QueueSource::MemoryVirtual {
                suggested_out_path,
                origin_label,
            } => (
                suggested_out_path
                    .as_ref()
                    .map(|p| p.display().to_string()),
                0,
                Some(origin_label.clone()),
            ),
        };

        let Some(doc) = &self.doc else {
            return FileSummaryDto {
                id: self.id.clone(),
                file_name: self.file_name.clone(),
                path: path_str,
                is_demo: self.is_demo(),
                loaded: false,
                file_size_bytes,
                load_error: self.load_error.clone(),
                origin_label,
                source_format: self.source_format_hint,
                encoding_detected: "待加载".to_string(),
                encoding_override: self.encoding_override.clone(),
                play_res: PlayResInfo::from_raw(None, None),
                total_events: 0,
                protected_count: 0,
                needs_confirmation_count: 0,
                style_recommendations: Vec::new(),
                selected_styles: self.selected_styles.clone(),
                mode: self.mode,
                merge_dual_events: self.merge_dual_events,
                events: Vec::new(),
                diagnostics: Vec::new(),
            };
        };

        let events: Vec<EventSummaryDto> = doc
            .ass
            .events
            .iter()
            .enumerate()
            .filter(|(_, ev)| ev.kind == EventKind::Dialogue)
            .map(|(idx, ev)| {
                let topo = &doc.event_topologies[idx];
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
            path: path_str,
            is_demo: self.is_demo(),
            loaded: true,
            file_size_bytes,
            load_error: None,
            origin_label,
            source_format: doc.ass.source_format,
            encoding_detected: doc.ass.encoding_detected.clone(),
            encoding_override: self.encoding_override.clone(),
            play_res: doc.ass.play_res,
            total_events: events.len(),
            protected_count: doc.protected_event_count(),
            needs_confirmation_count: doc.needs_confirmation_count(),
            style_recommendations: doc.style_recommendations.clone(),
            selected_styles: self.selected_styles.clone(),
            mode: self.mode,
            merge_dual_events: self.merge_dual_events,
            events,
            diagnostics: doc.diagnostics.clone(),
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
    pub loaded: bool,
    pub file_size_bytes: u64,
    pub load_error: Option<String>,
    pub origin_label: Option<String>,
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
    pub merge_dual_events: bool,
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

/// Pack already-extracted dirty-rect straight RGBA bytes with metadata header:
/// `[u32 LE meta_len][meta_json][dirty_straight_rgba]`.
pub fn pack_binary_dirty_preview_frame(
    meta: &PreviewFrameMeta,
    dirty_straight_rgba: &[u8],
) -> Result<Vec<u8>, String> {
    let meta_json = serde_json::to_vec(meta).map_err(|e| e.to_string())?;
    let meta_len = meta_json.len() as u32;
    let mut out = Vec::with_capacity(4 + meta_json.len() + dirty_straight_rgba.len());
    out.extend_from_slice(&meta_len.to_le_bytes());
    out.extend_from_slice(&meta_json);
    out.extend_from_slice(dirty_straight_rgba);
    Ok(out)
}

pub struct WorkspaceState {
    pub files: Vec<LoadedSubtitleEntry>,
    pub access_clock: u64,
    pub max_cached_disk_docs: usize,
}

fn canonical_path_key(path: &Path) -> String {
    let key = std::fs::canonicalize(path)
        .unwrap_or_else(|_| path.to_path_buf())
        .to_string_lossy()
        .to_string();
    #[cfg(windows)]
    let key = key.to_ascii_lowercase();
    key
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
        Self {
            files: vec![demo],
            access_clock: 1,
            max_cached_disk_docs: DEFAULT_MAX_CACHED_DISK_DOCS,
        }
    }

    pub fn find_file(&self, file_id: &str) -> Option<&LoadedSubtitleEntry> {
        self.files.iter().find(|f| f.id == file_id)
    }

    pub fn find_file_mut(&mut self, file_id: &str) -> Option<&mut LoadedSubtitleEntry> {
        self.files.iter_mut().find(|f| f.id == file_id)
    }

    pub fn cached_disk_doc_count(&self) -> usize {
        self.files
            .iter()
            .filter(|f| matches!(f.source, QueueSource::DiskFile { .. }) && f.doc.is_some())
            .count()
    }

    pub fn enqueue_lazy_disk_file(
        &mut self,
        path: PathBuf,
        base_dir: Option<PathBuf>,
    ) -> Option<FileSummaryDto> {
        let target_key = canonical_path_key(&path);
        let exists = self.files.iter().any(|f| {
            f.disk_path()
                .is_some_and(|p| canonical_path_key(p) == target_key)
        });
        if exists {
            return None;
        }
        let entry = LoadedSubtitleEntry::lazy_from_disk(path, base_dir);
        let summary = entry.to_summary();
        self.files.push(entry);
        Some(summary)
    }

    /// Ensure the entry's `SubtitleDocument` is parsed and cached in the bounded LRU.
    /// Demo and MemoryVirtual entries are pinned and never evicted.
    pub fn ensure_loaded(&mut self, file_id: &str) -> Result<&LoadedSubtitleEntry, String> {
        self.access_clock = self.access_clock.wrapping_add(1);
        let tick = self.access_clock;

        let idx = self
            .files
            .iter()
            .position(|f| f.id == file_id)
            .ok_or_else(|| "File not found".to_string())?;

        if self.files[idx].doc.is_some() {
            self.files[idx].last_accessed = tick;
            return Ok(&self.files[idx]);
        }

        let (path, encoding_override) = match &self.files[idx].source {
            QueueSource::DiskFile { path, .. } => {
                (path.clone(), self.files[idx].encoding_override.clone())
            }
            _ => return Err("Entry has no backing document or disk path".to_string()),
        };

        match parse_subtitle_file(&path, encoding_override.as_deref()) {
            Ok(doc) => {
                let entry = &mut self.files[idx];
                if !entry.scope_customized {
                    entry.selected_styles = doc.recommended_style_names();
                }
                entry.source_format_hint = doc.ass.source_format;
                entry.load_error = None;
                entry.last_accessed = tick;
                entry.doc = Some(doc);
            }
            Err(err) => {
                let msg = err.to_string();
                self.files[idx].load_error = Some(msg.clone());
                return Err(msg);
            }
        }

        self.evict_lru_disk_docs(file_id);
        Ok(&self.files[idx])
    }

    pub fn reload_file_encoding(
        &mut self,
        file_id: &str,
        encoding: Option<String>,
    ) -> Result<FileSummaryDto, String> {
        let entry = self
            .find_file_mut(file_id)
            .ok_or_else(|| "File not found".to_string())?;
        let Some(path) = entry.disk_path().map(|p| p.to_path_buf()) else {
            return Err("Demo or virtual file cannot be reloaded from disk".to_string());
        };
        let doc = parse_subtitle_file(&path, encoding.as_deref()).map_err(|e| e.to_string())?;
        entry.selected_styles = doc.recommended_style_names();
        entry.scope_customized = false;
        entry.excluded_events.clear();
        entry.order_overrides.clear();
        entry.encoding_override = encoding;
        entry.source_format_hint = doc.ass.source_format;
        entry.load_error = None;
        entry.doc = Some(doc);
        Ok(entry.to_summary())
    }

    pub fn remove_file(&mut self, file_id: &str) {
        self.files.retain(|f| f.id != file_id);
    }

    pub fn update_file_scope(
        &mut self,
        file_id: &str,
        selected_styles: Vec<String>,
        excluded_events: Vec<usize>,
        order_overrides: HashMap<usize, bool>,
        mode: TransformMode,
    ) -> Result<(), String> {
        let entry = self
            .find_file_mut(file_id)
            .ok_or_else(|| "File not found".to_string())?;
        entry.selected_styles = selected_styles;
        entry.scope_customized = true;
        entry.excluded_events = excluded_events.into_iter().collect();
        entry.order_overrides = order_overrides;
        entry.mode = mode;
        Ok(())
    }

    /// Collect exportable batch items (excluding Demo entries) along with protected source paths
    /// and the number of excluded demo entries.
    pub fn collect_batch_items(&self) -> (Vec<BatchJobItem>, HashSet<PathBuf>, usize) {
        let mut items = Vec::new();
        let mut protected_sources = HashSet::new();
        let mut excluded_demo_count = 0usize;

        for entry in &self.files {
            match &entry.source {
                QueueSource::Demo => {
                    excluded_demo_count += 1;
                }
                QueueSource::DiskFile { path, base_dir, .. } => {
                    protected_sources.insert(path.clone());
                    items.push(BatchJobItem {
                        file_id: entry.id.clone(),
                        file_name: entry.file_name.clone(),
                        payload: BatchJobPayload::Disk {
                            path: path.clone(),
                            base_dir: base_dir.clone(),
                            encoding_override: entry.encoding_override.clone(),
                        },
                        scope_customized: entry.scope_customized,
                        selected_styles: entry.selected_styles.clone(),
                        excluded_events: entry.excluded_events.clone(),
                        order_overrides: entry.order_overrides.clone(),
                        mode: entry.mode,
                        merge_dual_events: entry.merge_dual_events,
                    });
                }
                QueueSource::MemoryVirtual {
                    suggested_out_path, ..
                } => {
                    if let Some(doc) = entry.doc.clone() {
                        items.push(BatchJobItem {
                            file_id: entry.id.clone(),
                            file_name: entry.file_name.clone(),
                            payload: BatchJobPayload::Virtual {
                                doc,
                                suggested_out_path: suggested_out_path.clone(),
                            },
                            scope_customized: entry.scope_customized,
                            selected_styles: entry.selected_styles.clone(),
                            excluded_events: entry.excluded_events.clone(),
                            order_overrides: entry.order_overrides.clone(),
                            mode: entry.mode,
                            merge_dual_events: entry.merge_dual_events,
                        });
                    }
                }
            }
        }

        (items, protected_sources, excluded_demo_count)
    }

    fn evict_lru_disk_docs(&mut self, pinned_id: &str) {
        let cap = self.max_cached_disk_docs.max(1);
        while self.cached_disk_doc_count() > cap {
            let victim_idx = self
                .files
                .iter()
                .enumerate()
                .filter(|(_, f)| {
                    f.id != pinned_id
                        && matches!(f.source, QueueSource::DiskFile { .. })
                        && f.doc.is_some()
                })
                .min_by_key(|(_, f)| f.last_accessed)
                .map(|(i, _)| i);
            match victim_idx {
                Some(i) => {
                    self.files[i].doc = None;
                }
                None => break,
            }
        }
    }
}

pub struct CancellationSlot {
    pub active: AtomicBool,
    pub cancel: Mutex<Arc<AtomicBool>>,
}

impl Default for CancellationSlot {
    fn default() -> Self {
        Self::new()
    }
}

impl CancellationSlot {
    pub fn new() -> Self {
        Self {
            active: AtomicBool::new(false),
            cancel: Mutex::new(Arc::new(AtomicBool::new(false))),
        }
    }

    pub fn try_begin(&self) -> Option<Arc<AtomicBool>> {
        if self
            .active
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return None;
        }
        let flag = Arc::new(AtomicBool::new(false));
        if let Ok(mut guard) = self.cancel.lock() {
            *guard = Arc::clone(&flag);
        }
        Some(flag)
    }

    pub fn request_cancel(&self) {
        if let Ok(guard) = self.cancel.lock() {
            guard.store(true, Ordering::Release);
        }
    }

    pub fn finish(&self) {
        self.active.store(false, Ordering::Release);
    }
}

pub struct AppState {
    pub workspace: Mutex<WorkspaceState>,
    pub worker: Mutex<Option<RenderWorkerSupervisor>>,
    pub fonts: Mutex<SystemFontIndex>,
    pub preset_store: PresetStore,
    pub scan_cancel: Arc<CancellationSlot>,
    pub batch_cancel: Arc<CancellationSlot>,
}

impl Default for AppState {
    fn default() -> Self {
        Self::new()
    }
}

impl AppState {
    pub fn new() -> Self {
        Self {
            workspace: Mutex::new(WorkspaceState::with_demo()),
            worker: Mutex::new(None),
            fonts: Mutex::new(SystemFontIndex::load_system()),
            preset_store: PresetStore::from_system_default(),
            scan_cancel: Arc::new(CancellationSlot::new()),
            batch_cancel: Arc::new(CancellationSlot::new()),
        }
    }
}
