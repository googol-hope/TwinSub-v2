use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use tauri::ipc::Response;
use tauri::{AppHandle, Emitter, State};

use twinsub_app::batch_export::{BatchExportRequest, run_batch_export_job};
use twinsub_app::presets_store::{AppPreferences, StoredPresetEntry, encode_share_code};
use twinsub_app::services::{
    BatchStartResponse, ClassifiedPathsDto, DualMergeCommitRequest, DualMergePreviewDto,
    DualMergeRequest, ExportResultDto, ExtractMkvResponse, ImportPresetResponse,
    InitWorkspaceResponse, OpenFilesResponse, PreviewRenderRequest, ReferenceAssInspectDto,
    ReferenceExtractRequest, ScanFolderResponse,
};
use twinsub_app::state::{AppState, FileSummaryDto, pack_binary_dirty_preview_frame};
use twinsub_core::{PresetV2, ReferenceExtractionResult, ScanOptions, TransformMode, scan_subtitle_files_with_options};
use twinsub_mkv::{MkvProbeResult, extract_mkv_tracks, probe_mkv_tracks};

#[tauri::command]
pub fn init_workspace(state: State<'_, AppState>) -> Result<InitWorkspaceResponse, String> {
    twinsub_app::services::init_workspace(state.inner())
}

#[tauri::command]
pub fn classify_dropped_paths(paths: Vec<String>) -> ClassifiedPathsDto {
    twinsub_app::services::classify_dropped_paths(paths)
}

#[tauri::command]
pub fn open_subtitle_files(
    paths: Vec<String>,
    state: State<'_, AppState>,
) -> Result<OpenFilesResponse, String> {
    twinsub_app::services::open_subtitle_files(paths, state.inner())
}

#[tauri::command]
pub fn select_and_load_file(
    file_id: String,
    state: State<'_, AppState>,
) -> Result<FileSummaryDto, String> {
    twinsub_app::services::select_and_load_file(&file_id, state.inner())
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

    twinsub_app::services::add_extracted_mkv_tracks(Path::new(&path), extracted, state.inner())
}

#[tauri::command]
pub fn inspect_reference_ass(
    path: Option<String>,
    file_id: Option<String>,
    encoding: Option<String>,
    state: State<'_, AppState>,
) -> Result<ReferenceAssInspectDto, String> {
    twinsub_app::services::inspect_reference_ass(path, file_id, encoding, state.inner())
}

#[tauri::command]
pub fn extract_preset_from_reference(
    request: ReferenceExtractRequest,
    state: State<'_, AppState>,
) -> Result<ReferenceExtractionResult, String> {
    twinsub_app::services::extract_preset_from_reference(request, state.inner())
}

#[tauri::command]
pub fn preview_dual_file_merge(
    request: DualMergeRequest,
    state: State<'_, AppState>,
) -> Result<DualMergePreviewDto, String> {
    twinsub_app::services::preview_dual_file_merge(request, state.inner())
}

#[tauri::command]
pub fn commit_dual_file_merge(
    request: DualMergeCommitRequest,
    state: State<'_, AppState>,
) -> Result<FileSummaryDto, String> {
    twinsub_app::services::commit_dual_file_merge(request, state.inner())
}

#[tauri::command]
pub fn reload_file_encoding(
    file_id: String,
    encoding: Option<String>,
    state: State<'_, AppState>,
) -> Result<FileSummaryDto, String> {
    let mut ws = state.workspace.lock().map_err(|e| e.to_string())?;
    ws.reload_file_encoding(&file_id, encoding)
}

#[tauri::command]
pub fn remove_file(file_id: String, state: State<'_, AppState>) -> Result<(), String> {
    let mut ws = state.workspace.lock().map_err(|e| e.to_string())?;
    ws.remove_file(&file_id);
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
    ws.update_file_scope(&file_id, selected_styles, excluded_events, order_overrides, mode)
}

#[tauri::command]
pub fn render_preview_frame(
    request: PreviewRenderRequest,
    state: State<'_, AppState>,
) -> Result<Response, String> {
    let rendered = twinsub_app::services::render_preview_frame_dirty(request, state.inner())?;
    let packed = pack_binary_dirty_preview_frame(&rendered.meta, &rendered.dirty_straight_rgba)?;
    Ok(Response::new(packed))
}

#[tauri::command]
pub fn export_single_ass(
    file_id: String,
    preset: PresetV2,
    out_path: Option<String>,
    state: State<'_, AppState>,
) -> Result<ExportResultDto, String> {
    twinsub_app::services::export_single_ass(&file_id, preset, out_path, state.inner())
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

    let (items, protected_sources, excluded_demo_count) = {
        let ws = state.workspace.lock().map_err(|e| {
            state.batch_cancel.finish();
            e.to_string()
        })?;
        ws.collect_batch_items()
    };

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
    twinsub_app::services::refresh_system_fonts(state.inner())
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
    Ok(ImportPresetResponse {
        preset,
        diagnostics,
    })
}

#[tauri::command]
pub fn import_preset_file(
    path: String,
    state: State<'_, AppState>,
) -> Result<ImportPresetResponse, String> {
    twinsub_app::services::import_preset_file(&path, state.inner())
}

#[tauri::command]
pub fn export_preset_file(path: String, preset: PresetV2) -> Result<(), String> {
    twinsub_app::services::export_preset_file(&path, &preset)
}

#[tauri::command]
pub fn encode_preset_share_code(preset: PresetV2) -> Result<String, String> {
    encode_share_code(&preset)
}

#[tauri::command]
pub fn decode_preset_share_code(code: String) -> Result<PresetV2, String> {
    twinsub_app::services::decode_preset_share_code(&code)
}

#[tauri::command]
pub fn save_preferences(prefs: AppPreferences, state: State<'_, AppState>) -> Result<(), String> {
    state.preset_store.save_preferences(&prefs)
}
