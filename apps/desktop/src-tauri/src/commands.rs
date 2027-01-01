use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use tauri::State;
use tauri::ipc::Response;

use twinsub_core::model::ast::{EventKind, STANDARD_EVENTS_FORMAT, STANDARD_V4PLUS_STYLES_FORMAT};
use twinsub_core::{
    Diagnostic, PresetV2, TransformMode, atomic_write_non_overwriting, build_micro_ass_for_event,
    builtin_presets, convert_document, parse_subtitle_file,
};
use twinsub_render_client::{RenderFrameRequest, RenderWorkerSupervisor, WorkerConfig};

use crate::presets_store::{
    AppPreferences, StoredPresetEntry, decode_share_code, encode_share_code,
};
use crate::state::{
    AppState, FileSummaryDto, LoadedSubtitleEntry, PreviewFrameMeta, pack_binary_preview_frame,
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
                added.push(entry.to_summary());
                ws.files.push(entry);
            }
            Err(e) => {
                errors.push(format!("{raw_path}: {e}"));
            }
        }
    }

    Ok(OpenFilesResponse { added, errors })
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
    let Some(path) = entry.path.clone() else {
        return Err("Demo file cannot be reloaded from disk".to_string());
    };
    let doc = parse_subtitle_file(&path, encoding.as_deref()).map_err(|e| e.to_string())?;
    entry.selected_styles = doc.recommended_style_names();
    entry.excluded_events.clear();
    entry.order_overrides.clear();
    entry.encoding_override = encoding;
    entry.doc = doc;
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
        let ws = state.workspace.lock().map_err(|e| e.to_string())?;
        let entry = ws
            .files
            .iter()
            .find(|f| f.id == request.file_id)
            .ok_or_else(|| "File not found".to_string())?;

        if request.variant == "before" {
            build_raw_before_micro_ass(&entry.doc, request.event_id)
                .map(|(t, ms, cnt)| {
                    let len = t.len();
                    (t, ms, cnt, len)
                })
                .ok_or_else(|| "Event not found".to_string())?
        } else {
            let ev = entry
                .doc
                .ass
                .find_event(request.event_id)
                .ok_or_else(|| "Event not found".to_string())?;
            let mid_ms = (ev.time.start.to_ms() + ev.time.duration_cs() as u64 * 5) as i64;
            let opts = twinsub_core::ConvertOptions {
                mode: request.mode,
                selected_styles: Some(request.selected_styles.clone()),
                excluded_events: request.excluded_events.iter().copied().collect(),
                order_overrides: request.order_overrides.clone(),
                merge_dual_events: false,
                output_mode_override: None,
            };
            let micro = build_micro_ass_for_event(&entry.doc, request.event_id, &request.preset, &opts)
                .ok_or_else(|| "Failed generating Micro-ASS".to_string())?;
            (
                micro.ass_text,
                mid_ms,
                micro.active_event_ids.len(),
                micro.byte_len,
            )
        }
    };

    let mut worker_guard = state.worker.lock().map_err(|e| e.to_string())?;
    if worker_guard.is_none() {
        let sup = RenderWorkerSupervisor::new(WorkerConfig::default()).map_err(|e| e.to_string())?;
        *worker_guard = Some(sup);
    }
    let sup = worker_guard.as_mut().unwrap();
    sup.publish_latest_generation(request.generation);
    let frame = sup
        .render_frame_for_generation(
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

    let packed = pack_binary_preview_frame(&meta, &frame.rgba_premultiplied, frame.width, frame.dirty_rect)?;
    Ok(Response::new(packed))
}

#[tauri::command]
pub fn export_single_ass(
    file_id: String,
    preset: PresetV2,
    out_path: Option<String>,
    state: State<'_, AppState>,
) -> Result<ExportResultDto, String> {
    let ws = state.workspace.lock().map_err(|e| e.to_string())?;
    let entry = ws
        .files
        .iter()
        .find(|f| f.id == file_id)
        .ok_or_else(|| "File not found".to_string())?;
    if entry.is_demo {
        return Err("演示字幕仅用于实时预览体验，导出时已自动排除。请先拖入您的字幕文件。".to_string());
    }

    let opts = entry.to_convert_options();
    let res = convert_document(&entry.doc, &preset, &opts);

    let target = if let Some(p) = out_path {
        PathBuf::from(p)
    } else if let Some(src) = &entry.path {
        let parent = src.parent().unwrap_or_else(|| std::path::Path::new("."));
        let stem = src
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "subtitle".to_string());
        parent.join(format!("{stem}.twinsub.ass"))
    } else {
        return Err("Please choose an output path".to_string());
    };

    let mut protected = HashSet::new();
    if let Some(src) = &entry.path {
        protected.insert(src.clone());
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
pub fn refresh_system_fonts(state: State<'_, AppState>) -> Result<Vec<String>, String> {
    let mut f = state.fonts.lock().map_err(|e| e.to_string())?;
    f.refresh();
    Ok(f.list_families().to_vec())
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
