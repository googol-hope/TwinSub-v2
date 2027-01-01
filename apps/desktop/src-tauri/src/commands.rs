use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tauri::ipc::Response;
use tauri::{AppHandle, Emitter, State};

use twinsub_core::model::ast::{EventKind, PlayResInfo, STANDARD_EVENTS_FORMAT, STANDARD_V4PLUS_STYLES_FORMAT};
use twinsub_core::model::ir::BilingualTopology;
use twinsub_core::{
    Diagnostic, MergeRoleHint, PresetV2, ReferenceExtractionResult, ScanOptions,
    SubtitleDocument, TransformMode, atomic_write_non_overwriting, build_micro_ass_for_event,
    builtin_presets, convert_document, extract_from_event, extract_from_styles, merge_dual_files,
    parse_subtitle_bytes, parse_subtitle_file, scan_subtitle_files_with_options,
};
use twinsub_mkv::{MkvProbeResult, extract_mkv_tracks, probe_mkv_tracks};
use twinsub_render_client::{RenderFrameRequest, RenderWorkerSupervisor, WorkerConfig};

use crate::batch_export::{
    BatchExportRequest, BatchJobItem, BatchJobPayload, run_batch_export_job,
};
use crate::presets_store::{
    AppPreferences, StoredPresetEntry, decode_share_code, encode_share_code,
};
use crate::state::{
    AppState, FileSummaryDto, LoadedSubtitleEntry, PreviewFrameMeta, QueueSource,
    pack_binary_dirty_preview_frame,
};

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InitWorkspaceResponse {
    pub files: Vec<FileSummaryDto>,
    pub builtin_presets: Vec<PresetV2>,
    pub user_presets: Vec<StoredPresetEntry>,
    pub system_fonts: Vec<String>,
    pub preferences: AppPreferences,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewRenderRequest {
    pub generation: u64,
    pub file_id: String,
    pub event_id: usize,
    pub variant: String, // "after" | "before"
    pub width: u32,
    pub height: u32,
    pub preset: PresetV2,
    pub selected_styles: Vec<String>,
    pub excluded_events: Vec<usize>,
    pub order_overrides: HashMap<usize, bool>,
    pub mode: TransformMode,
    pub refresh_fonts: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportResultDto {
    pub output_path: String,
    pub transformed_events: usize,
    pub protected_events: usize,
    pub passthrough_events: usize,
    pub diagnostics: Vec<Diagnostic>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportPresetResponse {
    pub preset: PresetV2,
    pub diagnostics: Vec<Diagnostic>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenFilesResponse {
    pub added: Vec<FileSummaryDto>,
    pub errors: Vec<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClassifiedPathsDto {
    pub subtitle_files: Vec<String>,
    pub folders: Vec<String>,
    pub mkv_files: Vec<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanFolderResponse {
    pub added: Vec<FileSummaryDto>,
    pub mkv_files: Vec<String>,
    pub diagnostics: Vec<Diagnostic>,
    pub cancelled: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtractMkvResponse {
    pub added: Vec<FileSummaryDto>,
    pub errors: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReferenceStyleInfoDto {
    pub name: String,
    pub fontname: String,
    pub fontsize: f32,
    pub primary_color: String,
    pub primary_opacity: f32,
    pub outline_color: String,
    pub border_style: i32,
    pub bold: bool,
    pub italic: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReferenceEventCandidateDto {
    pub id: usize,
    pub style_name: String,
    pub start_str: String,
    pub end_str: String,
    pub visible_text: String,
    pub is_bilingual: bool,
    pub is_protected: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReferenceAssInspectDto {
    pub source_label: String,
    pub play_res: PlayResInfo,
    pub styles: Vec<ReferenceStyleInfoDto>,
    pub events: Vec<ReferenceEventCandidateDto>,
    pub diagnostics: Vec<Diagnostic>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum ReferenceExtractMode {
    Event { event_id: usize },
    Styles { zh_style: String, en_style: String },
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReferenceExtractRequest {
    pub path: Option<String>,
    pub file_id: Option<String>,
    pub encoding: Option<String>,
    pub name_override: Option<String>,
    pub target: ReferenceExtractMode,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum MergeSourceSpec {
    Path { path: String, encoding: Option<String> },
    WorkspaceFile { file_id: String },
}

#[derive(Debug, Clone, Copy, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum MergeRoleHintDto {
    #[default]
    Auto,
    FirstIsChinese,
    SecondIsChinese,
}

impl From<MergeRoleHintDto> for MergeRoleHint {
    fn from(value: MergeRoleHintDto) -> Self {
        match value {
            MergeRoleHintDto::Auto => MergeRoleHint::Auto,
            MergeRoleHintDto::FirstIsChinese => MergeRoleHint::FirstIsChinese,
            MergeRoleHintDto::SecondIsChinese => MergeRoleHint::SecondIsChinese,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DualMergeRequest {
    pub source_a: MergeSourceSpec,
    pub source_b: MergeSourceSpec,
    pub role_hint: MergeRoleHintDto,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DualMergeCommitRequest {
    pub source_a: MergeSourceSpec,
    pub source_b: MergeSourceSpec,
    pub role_hint: MergeRoleHintDto,
    pub merge_dual_events: bool,
    pub output_name: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MergePairSampleDto {
    pub start_str: String,
    pub end_str: String,
    pub zh_text: String,
    pub en_text: String,
    pub overlap_ratio: f32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DualMergePreviewDto {
    pub label_a: String,
    pub label_b: String,
    pub zh_source_label: String,
    pub en_source_label: String,
    pub paired_count: usize,
    pub partial_overlap_count: usize,
    pub unpaired_zh_count: usize,
    pub unpaired_en_count: usize,
    pub sample_pairs: Vec<MergePairSampleDto>,
    pub diagnostics: Vec<Diagnostic>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchStartResponse {
    pub total: usize,
    pub excluded_demo_count: usize,
}

#[tauri::command]
pub fn init_workspace(state: State<'_, AppState>) -> Result<InitWorkspaceResponse, String> {
    let files: Vec<FileSummaryDto> = {
        let ws = state.workspace.lock().map_err(|e| e.to_string())?;
        ws.files.iter().map(|e| e.to_summary()).collect()
    };
    let system_fonts: Vec<String> = {
        let f = state.fonts.lock().map_err(|e| e.to_string())?;
        f.list_families().to_vec()
    };
    let user_presets = state.preset_store.list_user_presets();
    let preferences = state.preset_store.load_preferences();
    Ok(InitWorkspaceResponse {
        files,
        builtin_presets: builtin_presets(),
        user_presets,
        system_fonts,
        preferences,
    })
}

#[tauri::command]
pub fn classify_dropped_paths(paths: Vec<String>) -> ClassifiedPathsDto {
    let mut subtitle_files = Vec::new();
    let mut folders = Vec::new();
    let mut mkv_files = Vec::new();

    for raw in paths {
        let p = Path::new(&raw);
        let Ok(meta) = fs::symlink_metadata(p) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            folders.push(raw);
        } else if meta.is_file() {
            let ext = p
                .extension()
                .and_then(|e| e.to_str())
                .map(|s| s.to_ascii_lowercase());
            match ext.as_deref() {
                Some("ass" | "ssa" | "srt" | "vtt") => subtitle_files.push(raw),
                Some("mkv") => mkv_files.push(raw),
                _ => {}
            }
        }
    }

    ClassifiedPathsDto {
        subtitle_files,
        folders,
        mkv_files,
    }
}

#[tauri::command]
pub fn open_subtitle_files(
    paths: Vec<String>,
    state: State<'_, AppState>,
) -> Result<OpenFilesResponse, String> {
    let mut added = Vec::new();
    let mut errors = Vec::new();
    let mut ws = state.workspace.lock().map_err(|e| e.to_string())?;

    for raw_path in paths {
        let path = PathBuf::from(&raw_path);
        match parse_subtitle_file(&path, None) {
            Ok(doc) => {
                let file_name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_else(|| raw_path.clone());
                let entry = LoadedSubtitleEntry::from_document(
                    file_name,
                    Some(path),
                    false,
                    doc,
                    None,
                );
                let id = entry.id.clone();
                added.push(entry.to_summary());
                ws.files.push(entry);
                let _ = ws.ensure_loaded(&id);
            }
            Err(e) => {
                errors.push(format!("{raw_path}: {e}"));
            }
        }
    }

    Ok(OpenFilesResponse { added, errors })
}

#[tauri::command]
pub fn select_and_load_file(
    file_id: String,
    state: State<'_, AppState>,
) -> Result<FileSummaryDto, String> {
    let mut ws = state.workspace.lock().map_err(|e| e.to_string())?;
    let entry = ws.ensure_loaded(&file_id)?;
    Ok(entry.to_summary())
}

#[tauri::command]
pub async fn scan_folder_to_queue(
    folder_path: String,
    include_mkv: bool,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<ScanFolderResponse, String> {
    let Some(cancel_flag) = state.scan_cancel.try_begin() else {
        return Err("已有文件夹扫描正在进行中".to_string());
    };
    let slot = Arc::clone(&state.scan_cancel);
    let root = PathBuf::from(&folder_path);
    let app_clone = app.clone();

    let scan_res = tauri::async_runtime::spawn_blocking(move || {
        let res = scan_subtitle_files_with_options(
            &root,
            ScanOptions { include_mkv },
            Some(&cancel_flag),
            move |progress| {
                let _ = app_clone.emit("twinsub://scan-progress", progress);
            },
        );
        slot.finish();
        (root, res)
    })
    .await
    .map_err(|e| {
        state.scan_cancel.finish();
        format!("扫描任务异常: {e}")
    })?;

    let (base_dir, scan) = scan_res;
    let mut added = Vec::new();
    {
        let mut ws = state.workspace.lock().map_err(|e| e.to_string())?;
        for path in scan.files {
            if let Some(summary) = ws.enqueue_lazy_disk_file(path, Some(base_dir.clone())) {
                added.push(summary);
            }
        }
    }

    let mkv_files = scan
        .mkv_files
        .into_iter()
        .map(|p| p.display().to_string())
        .collect();

    Ok(ScanFolderResponse {
        added,
        mkv_files,
        diagnostics: scan.diagnostics,
        cancelled: scan.cancelled,
    })
}

#[tauri::command]
pub fn cancel_folder_scan(state: State<'_, AppState>) -> Result<(), String> {
    state.scan_cancel.request_cancel();
    Ok(())
}

#[tauri::command]
pub async fn probe_mkv_file(path: String) -> Result<MkvProbeResult, String> {
    tauri::async_runtime::spawn_blocking(move || {
        probe_mkv_tracks(Path::new(&path)).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn extract_mkv_to_workspace(
    path: String,
    track_numbers: Vec<u64>,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<ExtractMkvResponse, String> {
    let mkv_path = PathBuf::from(&path);
    let app_clone = app.clone();
    let extracted = tauri::async_runtime::spawn_blocking(move || {
        extract_mkv_tracks(&mkv_path, &track_numbers, None, move |progress| {
            let _ = app_clone.emit("twinsub://mkv-progress", progress);
        })
        .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())??;

    let source_path = PathBuf::from(&path);
    let parent = source_path
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .to_path_buf();
    let video_stem = source_path
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "video".to_string());

    let mut added = Vec::new();
    let mut errors = Vec::new();
    let mut ws = state.workspace.lock().map_err(|e| e.to_string())?;

    for item in extracted {
        match parse_subtitle_bytes(
            item.content.as_bytes(),
            Some(Path::new(&item.suggested_filename)),
            Some("utf-8"),
        ) {
            Ok(doc) => {
                let lang_tag = item
                    .info
                    .language
                    .clone()
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or_else(|| format!("track{}", item.info.track_number));
                let suggested_out = parent.join(format!("{video_stem}.{lang_tag}.twinsub.ass"));
                let display_name = if let Some(n) = &item.info.name {
                    format!("{video_stem} · #{}/{} ({n})", item.info.track_number, lang_tag)
                } else {
                    format!("{video_stem} · #{}/{}", item.info.track_number, lang_tag)
                };
                let entry = LoadedSubtitleEntry::from_virtual_document(
                    display_name,
                    "MKV 抽取".to_string(),
                    Some(suggested_out),
                    doc,
                    false,
                );
                added.push(entry.to_summary());
                ws.files.push(entry);
            }
            Err(e) => {
                errors.push(format!("轨道 #{}: {e}", item.info.track_number));
            }
        }
    }

    Ok(ExtractMkvResponse { added, errors })
}

fn load_reference_doc(
    path: Option<&str>,
    file_id: Option<&str>,
    encoding: Option<&str>,
    state: &AppState,
) -> Result<(String, SubtitleDocument), String> {
    if let Some(p) = path.filter(|s| !s.trim().is_empty()) {
        let pb = PathBuf::from(p);
        let label = pb
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| p.to_string());
        let doc = parse_subtitle_file(&pb, encoding).map_err(|e| e.to_string())?;
        return Ok((label, doc));
    }
    if let Some(fid) = file_id.filter(|s| !s.trim().is_empty()) {
        let mut ws = state.workspace.lock().map_err(|e| e.to_string())?;
        let entry = ws.ensure_loaded(fid)?;
        let doc = entry
            .doc
            .clone()
            .ok_or_else(|| "参考字幕尚未加载".to_string())?;
        return Ok((entry.file_name.clone(), doc));
    }
    Err("请提供参考 ASS 文件路径或已载入的工作台文件".to_string())
}

pub fn build_reference_inspect_dto(
    source_label: String,
    doc: &SubtitleDocument,
) -> ReferenceAssInspectDto {
    let styles: Vec<ReferenceStyleInfoDto> = doc
        .ass
        .styles
        .iter()
        .map(|s| ReferenceStyleInfoDto {
            name: s.name.clone(),
            fontname: s.fontname.clone(),
            fontsize: s.fontsize,
            primary_color: s.primary_colour.to_hex(),
            primary_opacity: s.primary_colour.opacity(),
            outline_color: s.outline_colour.to_hex(),
            border_style: s.border_style,
            bold: s.is_bold(),
            italic: s.is_italic(),
        })
        .collect();

    let mut events: Vec<ReferenceEventCandidateDto> = doc
        .ass
        .events
        .iter()
        .enumerate()
        .filter(|(_, ev)| ev.kind == EventKind::Dialogue)
        .map(|(idx, ev)| {
            let topo = &doc.event_topologies[idx];
            let is_bilingual = matches!(
                topo,
                BilingualTopology::SingleEventMultiLine { .. }
                    | BilingualTopology::DualEventPair { .. }
                    | BilingualTopology::DualFilePair { .. }
            );
            let is_protected = matches!(topo, BilingualTopology::Protected { .. });
            ReferenceEventCandidateDto {
                id: ev.id,
                style_name: ev.style_name.clone(),
                start_str: ev.time.start_str(),
                end_str: ev.time.end_str(),
                visible_text: ev.visible_text(),
                is_bilingual,
                is_protected,
            }
        })
        .collect();

    // Prioritize bilingual non-protected candidates at the top while keeping stable ID order.
    events.sort_by_key(|e| (!e.is_bilingual, e.is_protected, e.id));
    events.truncate(200);

    ReferenceAssInspectDto {
        source_label,
        play_res: doc.ass.play_res,
        styles,
        events,
        diagnostics: doc.diagnostics.clone(),
    }
}

#[tauri::command]
pub fn inspect_reference_ass(
    path: Option<String>,
    file_id: Option<String>,
    encoding: Option<String>,
    state: State<'_, AppState>,
) -> Result<ReferenceAssInspectDto, String> {
    let (label, doc) = load_reference_doc(
        path.as_deref(),
        file_id.as_deref(),
        encoding.as_deref(),
        state.inner(),
    )?;
    Ok(build_reference_inspect_dto(label, &doc))
}

#[tauri::command]
pub fn extract_preset_from_reference(
    request: ReferenceExtractRequest,
    state: State<'_, AppState>,
) -> Result<ReferenceExtractionResult, String> {
    let (_, doc) = load_reference_doc(
        request.path.as_deref(),
        request.file_id.as_deref(),
        request.encoding.as_deref(),
        state.inner(),
    )?;
    match request.target {
        ReferenceExtractMode::Event { event_id } => {
            extract_from_event(&doc, event_id, request.name_override.as_deref())
                .map_err(|e| e.to_string())
        }
        ReferenceExtractMode::Styles { zh_style, en_style } => extract_from_styles(
            &doc,
            &zh_style,
            &en_style,
            request.name_override.as_deref(),
        )
        .map_err(|e| e.to_string()),
    }
}

fn load_merge_source(
    spec: &MergeSourceSpec,
    state: &AppState,
) -> Result<(String, Option<PathBuf>, SubtitleDocument), String> {
    match spec {
        MergeSourceSpec::Path { path, encoding } => {
            let pb = PathBuf::from(path);
            let label = pb
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| path.clone());
            let doc = parse_subtitle_file(&pb, encoding.as_deref()).map_err(|e| e.to_string())?;
            Ok((label, Some(pb), doc))
        }
        MergeSourceSpec::WorkspaceFile { file_id } => {
            let mut ws = state.workspace.lock().map_err(|e| e.to_string())?;
            let entry = ws.ensure_loaded(file_id)?;
            let doc = entry
                .doc
                .clone()
                .ok_or_else(|| "源文件尚未加载".to_string())?;
            let ref_path = entry
                .disk_path()
                .map(|p| p.to_path_buf())
                .or_else(|| entry.suggested_out_path().map(|p| p.to_path_buf()));
            Ok((entry.file_name.clone(), ref_path, doc))
        }
    }
}

pub fn build_dual_merge_preview(
    label_a: &str,
    label_b: &str,
    doc_a: &SubtitleDocument,
    doc_b: &SubtitleDocument,
    role_hint: MergeRoleHint,
) -> (DualMergePreviewDto, twinsub_core::MergedSubtitleResult) {
    let merged = merge_dual_files(doc_a, doc_b, role_hint);

    let (zh_source_label, en_source_label) = match role_hint {
        MergeRoleHint::FirstIsChinese => (label_a.to_string(), label_b.to_string()),
        MergeRoleHint::SecondIsChinese => (label_b.to_string(), label_a.to_string()),
        MergeRoleHint::Auto => {
            let score = |d: &SubtitleDocument| -> isize {
                let mut zh = 0isize;
                let mut en = 0isize;
                for t in &d.event_topologies {
                    if let BilingualTopology::SingleLanguage { lang } = t {
                        if lang.is_chinese_side() {
                            zh += 1;
                        } else if lang.is_english_side() {
                            en += 1;
                        }
                    }
                }
                zh - en
            };
            if score(doc_a) >= score(doc_b) {
                (label_a.to_string(), label_b.to_string())
            } else {
                (label_b.to_string(), label_a.to_string())
            }
        }
    };

    let sample_pairs: Vec<MergePairSampleDto> = merged
        .document
        .dual_event_pairs
        .iter()
        .take(30)
        .filter_map(|p| {
            let zh_ev = merged.document.ass.find_event(p.zh_event)?;
            let en_ev = merged.document.ass.find_event(p.en_event)?;
            Some(MergePairSampleDto {
                start_str: zh_ev.time.start_str(),
                end_str: zh_ev.time.end_str(),
                zh_text: zh_ev.visible_text().replace('\n', " / "),
                en_text: en_ev.visible_text().replace('\n', " / "),
                overlap_ratio: p.overlap_ratio,
            })
        })
        .collect();

    let dto = DualMergePreviewDto {
        label_a: label_a.to_string(),
        label_b: label_b.to_string(),
        zh_source_label,
        en_source_label,
        paired_count: merged.paired_count,
        partial_overlap_count: merged.partial_overlap_count,
        unpaired_zh_count: merged.unpaired_zh_count,
        unpaired_en_count: merged.unpaired_en_count,
        sample_pairs,
        diagnostics: merged.diagnostics.clone(),
    };
    (dto, merged)
}

#[tauri::command]
pub fn preview_dual_file_merge(
    request: DualMergeRequest,
    state: State<'_, AppState>,
) -> Result<DualMergePreviewDto, String> {
    let (label_a, _, doc_a) = load_merge_source(&request.source_a, state.inner())?;
    let (label_b, _, doc_b) = load_merge_source(&request.source_b, state.inner())?;
    let (preview, _) =
        build_dual_merge_preview(&label_a, &label_b, &doc_a, &doc_b, request.role_hint.into());
    Ok(preview)
}

#[tauri::command]
pub fn commit_dual_file_merge(
    request: DualMergeCommitRequest,
    state: State<'_, AppState>,
) -> Result<FileSummaryDto, String> {
    let (label_a, path_a, doc_a) = load_merge_source(&request.source_a, state.inner())?;
    let (label_b, path_b, doc_b) = load_merge_source(&request.source_b, state.inner())?;
    let (_, merged) =
        build_dual_merge_preview(&label_a, &label_b, &doc_a, &doc_b, request.role_hint.into());

    let base_path = path_a.or(path_b);
    let base_stem = base_path
        .as_ref()
        .and_then(|p| p.file_stem())
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "merged".to_string())
        .trim_end_matches(['.', '_', '-'])
        .to_string();
    let clean_stem = base_stem
        .strip_suffix(".zh")
        .or_else(|| base_stem.strip_suffix(".en"))
        .or_else(|| base_stem.strip_suffix(".chs"))
        .or_else(|| base_stem.strip_suffix(".eng"))
        .or_else(|| base_stem.strip_suffix(".twinsub"))
        .unwrap_or(&base_stem)
        .to_string();

    let display_name = request
        .output_name
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| format!("{clean_stem}.bilingual.ass"));
    let suggested_out_path = base_path.and_then(|p| {
        p.parent()
            .map(|dir| dir.join(format!("{clean_stem}.bilingual.twinsub.ass")))
    });

    let entry = LoadedSubtitleEntry::from_virtual_document(
        display_name,
        "双文件合轨".to_string(),
        suggested_out_path,
        merged.document,
        request.merge_dual_events,
    );
    let summary = entry.to_summary();
    let mut ws = state.workspace.lock().map_err(|e| e.to_string())?;
    ws.files.push(entry);
    Ok(summary)
}

#[tauri::command]
pub fn reload_file_encoding(
    file_id: String,
    encoding: Option<String>,
    state: State<'_, AppState>,
) -> Result<FileSummaryDto, String> {
    let mut ws = state.workspace.lock().map_err(|e| e.to_string())?;
    let entry = ws
        .files
        .iter_mut()
        .find(|f| f.id == file_id)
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

#[tauri::command]
pub fn remove_file(file_id: String, state: State<'_, AppState>) -> Result<(), String> {
    let mut ws = state.workspace.lock().map_err(|e| e.to_string())?;
    ws.files.retain(|f| f.id != file_id);
    Ok(())
}

#[tauri::command]
pub fn update_file_scope(
    file_id: String,
    selected_styles: Vec<String>,
    excluded_events: Vec<usize>,
    order_overrides: HashMap<usize, bool>,
    mode: TransformMode,
    state: State<'_, AppState>,
) -> Result<(), String> {
    let mut ws = state.workspace.lock().map_err(|e| e.to_string())?;
    let entry = ws
        .files
        .iter_mut()
        .find(|f| f.id == file_id)
        .ok_or_else(|| "File not found".to_string())?;
    entry.selected_styles = selected_styles;
    entry.scope_customized = true;
    entry.excluded_events = excluded_events.into_iter().collect();
    entry.order_overrides = order_overrides;
    entry.mode = mode;
    Ok(())
}

/// Build an unmodified raw Micro-ASS snippet for "Before" comparison rendering.
fn build_raw_before_micro_ass(doc: &twinsub_core::SubtitleDocument, event_id: usize) -> Option<(String, i64, usize)> {
    let ev = doc.ass.find_event(event_id)?;
    let mid_cs = ev.time.start.0 + ev.time.duration_cs() / 2;
    let active: Vec<_> = doc
        .ass
        .events
        .iter()
        .filter(|e| {
            e.kind == EventKind::Dialogue
                && e.time.start.0 <= mid_cs
                && mid_cs < e.time.end.0
        })
        .collect();
    let needed_styles: HashSet<&str> = active.iter().map(|e| e.style_name.as_str()).collect();

    let mut lines = Vec::new();
    lines.push("[Script Info]".to_string());
    lines.push("ScriptType: v4.00+".to_string());
    lines.push("WrapStyle: 0".to_string());
    lines.push("ScaledBorderAndShadow: yes".to_string());
    lines.push(format!("PlayResX: {}", doc.ass.play_res.effective_x));
    lines.push(format!("PlayResY: {}", doc.ass.play_res.effective_y));
    lines.push(String::new());
    lines.push("[V4+ Styles]".to_string());
    lines.push(STANDARD_V4PLUS_STYLES_FORMAT.to_string());
    for st in &doc.ass.styles {
        if needed_styles.contains(st.name.as_str()) {
            lines.push(
                st.raw_line
                    .as_ref()
                    .map(|r| r.raw.clone())
                    .unwrap_or_else(|| st.to_ass_line()),
            );
        }
    }
    lines.push(String::new());
    lines.push("[Events]".to_string());
    lines.push(STANDARD_EVENTS_FORMAT.to_string());
    for a in &active {
        lines.push(
            a.raw_line
                .as_ref()
                .map(|r| r.raw.clone())
                .unwrap_or_else(|| a.format_dialogue_line(&a.style_name, a.margin_v, &a.raw_text)),
        );
    }
    let mut text = lines.join("\n");
    text.push('\n');
    Some((text, mid_cs as i64 * 10, active.len()))
}

#[tauri::command]
pub fn render_preview_frame(
    request: PreviewRenderRequest,
    state: State<'_, AppState>,
) -> Result<Response, String> {
    let (ass_text, timestamp_ms, active_count, micro_bytes) = {
        let mut ws = state.workspace.lock().map_err(|e| e.to_string())?;
        let entry = ws.ensure_loaded(&request.file_id)?;
        let doc = entry
            .doc
            .as_ref()
            .ok_or_else(|| "File not loaded".to_string())?;

        if request.variant == "before" {
            build_raw_before_micro_ass(doc, request.event_id)
                .map(|(t, ms, cnt)| {
                    let len = t.len();
                    (t, ms, cnt, len)
                })
                .ok_or_else(|| "Event not found".to_string())?
        } else {
            let ev = doc
                .ass
                .find_event(request.event_id)
                .ok_or_else(|| "Event not found".to_string())?;
            let mid_ms = (ev.time.start.to_ms() + ev.time.duration_cs() as u64 * 5) as i64;
            let opts = twinsub_core::ConvertOptions {
                mode: request.mode,
                selected_styles: Some(request.selected_styles.clone()),
                excluded_events: request.excluded_events.iter().copied().collect(),
                order_overrides: request.order_overrides.clone(),
                merge_dual_events: entry.merge_dual_events,
                output_mode_override: None,
            };
            let micro = build_micro_ass_for_event(doc, request.event_id, &request.preset, &opts)
                .ok_or_else(|| "Failed generating Micro-ASS".to_string())?;
            (
                micro.ass_text,
                mid_ms,
                micro.active_event_ids.len(),
                micro.byte_len,
            )
        }
    };

    // Lazily initialize RenderWorkerSupervisor without nested locks (worker <-> fonts).
    let needs_init = {
        let worker_guard = state.worker.lock().map_err(|e| e.to_string())?;
        worker_guard.is_none()
    };
    let initial_fonts = if needs_init {
        Some(state.fonts.lock().map_err(|e| e.to_string())?.clone())
    } else {
        None
    };

    let mut worker_guard = state.worker.lock().map_err(|e| e.to_string())?;
    if worker_guard.is_none() {
        let config = WorkerConfig {
            initial_slot_pixels: 1280 * 720,
            initial_font_index: initial_fonts,
            ..WorkerConfig::default()
        };
        let sup = RenderWorkerSupervisor::new(config).map_err(|e| e.to_string())?;
        *worker_guard = Some(sup);
    }
    let sup = worker_guard.as_mut().unwrap();
    sup.publish_latest_generation(request.generation);
    let frame = sup
        .render_frame_dirty_straight_rgba(
            request.generation,
            &RenderFrameRequest {
                width: request.width,
                height: request.height,
                timestamp_ms,
                ass_utf8: ass_text.into_bytes(),
                refresh_fonts: request.refresh_fonts,
                crop_rect: None,
            },
        )
        .map_err(|e| e.to_string())?;
    drop(worker_guard);

    let (dx, dy, dw, dh) = match frame.dirty_rect {
        Some(r) => (r.x, r.y, r.width, r.height),
        None => (0, 0, 0, 0),
    };
    let meta = PreviewFrameMeta {
        generation: frame.generation,
        variant: request.variant,
        canvas_width: frame.width,
        canvas_height: frame.height,
        dirty_x: dx,
        dirty_y: dy,
        dirty_width: dw,
        dirty_height: dh,
        active_count,
        render_time_us: frame.render_time_us,
        micro_ass_bytes: micro_bytes,
        missing_fonts: frame.missing_fonts,
        warnings: frame.warnings,
        recovered_from_crash: frame.recovered_from_crash,
    };

    let packed = pack_binary_dirty_preview_frame(&meta, &frame.dirty_straight_rgba)?;
    Ok(Response::new(packed))
}

#[tauri::command]
pub fn export_single_ass(
    file_id: String,
    preset: PresetV2,
    out_path: Option<String>,
    state: State<'_, AppState>,
) -> Result<ExportResultDto, String> {
    let mut ws = state.workspace.lock().map_err(|e| e.to_string())?;
    let entry = ws.ensure_loaded(&file_id)?;
    if entry.is_demo() {
        return Err("演示字幕仅用于实时预览体验，导出时已自动排除。请先拖入您的字幕文件。".to_string());
    }
    let doc = entry
        .doc
        .as_ref()
        .ok_or_else(|| "File not loaded".to_string())?;

    let opts = entry.to_convert_options();
    let res = convert_document(doc, &preset, &opts);

    let target = if let Some(p) = out_path {
        PathBuf::from(p)
    } else if let Some(src) = entry.disk_path() {
        let parent = src.parent().unwrap_or_else(|| Path::new("."));
        let stem = src
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "subtitle".to_string());
        parent.join(format!("{stem}.twinsub.ass"))
    } else if let Some(suggested) = entry.suggested_out_path() {
        suggested.to_path_buf()
    } else {
        return Err("Please choose an output path".to_string());
    };

    let mut protected = HashSet::new();
    if let Some(src) = entry.disk_path() {
        protected.insert(src.to_path_buf());
    }
    let written = atomic_write_non_overwriting(&target, res.ass_text.as_bytes(), &protected)
        .map_err(|e| e.to_string())?;

    Ok(ExportResultDto {
        output_path: written.display().to_string(),
        transformed_events: res.stats.transformed_events,
        protected_events: res.stats.protected_events,
        passthrough_events: res.stats.passthrough_events,
        diagnostics: res.diagnostics,
    })
}

#[tauri::command]
pub fn start_batch_export(
    request: BatchExportRequest,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<BatchStartResponse, String> {
    let Some(cancel_flag) = state.batch_cancel.try_begin() else {
        return Err("已有批量导出任务正在运行".to_string());
    };

    let mut items = Vec::new();
    let mut protected_sources = HashSet::new();
    let mut excluded_demo_count = 0usize;

    {
        let ws = state.workspace.lock().map_err(|e| {
            state.batch_cancel.finish();
            e.to_string()
        })?;
        for entry in &ws.files {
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
    }

    if items.is_empty() {
        state.batch_cancel.finish();
        return Err("队列中没有可导出的真实字幕文件（演示字幕已自动排除）".to_string());
    }

    let total = items.len();
    let max_jobs = request.max_jobs.unwrap_or(4);
    let slot = Arc::clone(&state.batch_cancel);

    std::thread::spawn(move || {
        let app_progress = app.clone();
        let report = run_batch_export_job(
            items,
            request.preset,
            request.output_mode,
            protected_sources,
            cancel_flag,
            max_jobs,
            move |progress| {
                let _ = app_progress.emit("twinsub://batch-export-progress", progress);
            },
        );
        slot.finish();
        let _ = app.emit("twinsub://batch-export-finished", report);
    });

    Ok(BatchStartResponse {
        total,
        excluded_demo_count,
    })
}

#[tauri::command]
pub fn cancel_batch_export(state: State<'_, AppState>) -> Result<(), String> {
    state.batch_cancel.request_cancel();
    Ok(())
}

#[tauri::command]
pub fn refresh_system_fonts(state: State<'_, AppState>) -> Result<Vec<String>, String> {
    let (families, refreshed_index) = {
        let mut f = state.fonts.lock().map_err(|e| e.to_string())?;
        f.refresh();
        (f.list_families().to_vec(), f.clone())
    };
    if let Some(sup) = state.worker.lock().map_err(|e| e.to_string())?.as_mut() {
        sup.set_font_index(refreshed_index);
    }
    Ok(families)
}

#[tauri::command]
pub fn save_user_preset(
    storage_id: Option<String>,
    preset: PresetV2,
    state: State<'_, AppState>,
) -> Result<StoredPresetEntry, String> {
    state.preset_store.save_user_preset(storage_id, preset)
}

#[tauri::command]
pub fn delete_user_preset(storage_id: String, state: State<'_, AppState>) -> Result<(), String> {
    state.preset_store.delete_user_preset(&storage_id)
}

#[tauri::command]
pub fn import_preset_text(
    text: String,
    state: State<'_, AppState>,
) -> Result<ImportPresetResponse, String> {
    let (preset, diagnostics) = state.preset_store.import_preset_text(&text)?;
    Ok(ImportPresetResponse { preset, diagnostics })
}

#[tauri::command]
pub fn import_preset_file(
    path: String,
    state: State<'_, AppState>,
) -> Result<ImportPresetResponse, String> {
    let content = fs::read_to_string(&path).map_err(|e| e.to_string())?;
    let (preset, diagnostics) = state.preset_store.import_preset_text(&content)?;
    Ok(ImportPresetResponse { preset, diagnostics })
}

#[tauri::command]
pub fn export_preset_file(path: String, preset: PresetV2) -> Result<(), String> {
    let json = serde_json::to_string_pretty(&preset).map_err(|e| e.to_string())?;
    fs::write(&path, json.as_bytes()).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn encode_preset_share_code(preset: PresetV2) -> Result<String, String> {
    encode_share_code(&preset)
}

#[tauri::command]
pub fn decode_preset_share_code(code: String) -> Result<PresetV2, String> {
    let json = decode_share_code(&code)?;
    let (preset, _) = twinsub_core::parse_preset_json(&json).map_err(|e| e.to_string())?;
    Ok(preset)
}

#[tauri::command]
pub fn save_preferences(
    prefs: AppPreferences,
    state: State<'_, AppState>,
) -> Result<(), String> {
    state.preset_store.save_preferences(&prefs)
}
