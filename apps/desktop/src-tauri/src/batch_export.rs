use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Instant;

use rayon::prelude::*;
use serde::{Deserialize, Serialize};

use twinsub_core::{
    ConvertOptions, Diagnostic, PresetV2, Severity, SubtitleDocument, TransformMode,
    atomic_write_non_overwriting, convert_document, parse_subtitle_file,
};

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum BatchOutputMode {
    SameDir,
    OutputDir { dir: String },
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchExportRequest {
    pub preset: PresetV2,
    pub output_mode: BatchOutputMode,
    pub max_jobs: Option<usize>,
}

pub enum BatchJobPayload {
    Disk {
        path: PathBuf,
        base_dir: Option<PathBuf>,
        encoding_override: Option<String>,
    },
    Virtual {
        doc: SubtitleDocument,
        suggested_out_path: Option<PathBuf>,
    },
}

pub struct BatchJobItem {
    pub file_id: String,
    pub file_name: String,
    pub payload: BatchJobPayload,
    pub scope_customized: bool,
    pub selected_styles: Vec<String>,
    pub excluded_events: HashSet<usize>,
    pub order_overrides: HashMap<usize, bool>,
    pub mode: TransformMode,
    pub merge_dual_events: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BatchFileStatus {
    Ok,
    Warning,
    Failed,
    Cancelled,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchFileOutcomeDto {
    pub file_id: String,
    pub file_name: String,
    pub status: BatchFileStatus,
    pub output_path: Option<String>,
    pub transformed_events: usize,
    pub protected_events: usize,
    pub passthrough_events: usize,
    pub error: Option<String>,
    pub diagnostics: Vec<Diagnostic>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchProgressEventDto {
    pub total: usize,
    pub completed: usize,
    pub succeeded: usize,
    pub with_warnings: usize,
    pub failed: usize,
    pub cancelled: usize,
    pub current_file: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchExportReportDto {
    pub total: usize,
    pub succeeded: usize,
    pub with_warnings: usize,
    pub failed: usize,
    pub cancelled: usize,
    pub elapsed_ms: u64,
    pub items: Vec<BatchFileOutcomeDto>,
}

fn resolve_target_path(
    file_name: &str,
    payload: &BatchJobPayload,
    output_mode: &BatchOutputMode,
) -> Result<PathBuf, String> {
    let fallback_stem = Path::new(file_name)
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "subtitle".to_string());

    match (output_mode, payload) {
        (BatchOutputMode::SameDir, BatchJobPayload::Disk { path, .. }) => {
            let parent = path.parent().unwrap_or_else(|| Path::new("."));
            let stem = path
                .file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or(fallback_stem);
            Ok(parent.join(format!("{stem}.twinsub.ass")))
        }
        (
            BatchOutputMode::SameDir,
            BatchJobPayload::Virtual {
                suggested_out_path, ..
            },
        ) => {
            if let Some(p) = suggested_out_path {
                Ok(p.clone())
            } else {
                Err("内存字幕缺乏默认输出路径，请选择「统一输出到指定文件夹」".to_string())
            }
        }
        (BatchOutputMode::OutputDir { dir }, BatchJobPayload::Disk { path, base_dir, .. }) => {
            let out_root = PathBuf::from(dir);
            if let Some(base) = base_dir {
                if let Ok(rel) = path.strip_prefix(base) {
                    let rel_parent = rel.parent().unwrap_or_else(|| Path::new(""));
                    let stem = rel
                        .file_stem()
                        .map(|s| s.to_string_lossy().to_string())
                        .unwrap_or(fallback_stem);
                    return Ok(out_root.join(rel_parent).join(format!("{stem}.twinsub.ass")));
                }
            }
            let stem = path
                .file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or(fallback_stem);
            Ok(out_root.join(format!("{stem}.twinsub.ass")))
        }
        (
            BatchOutputMode::OutputDir { dir },
            BatchJobPayload::Virtual {
                suggested_out_path, ..
            },
        ) => {
            let out_root = PathBuf::from(dir);
            let fname = suggested_out_path
                .as_ref()
                .and_then(|p| p.file_name())
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| format!("{fallback_stem}.twinsub.ass"));
            Ok(out_root.join(fname))
        }
    }
}

/// Streaming bounded-concurrency batch export engine.
/// Each worker task executes `load -> convert -> atomic_write_non_overwriting -> drop(doc)`
/// so memory stays bounded even on large season folders.
pub fn run_batch_export_job<F>(
    items: Vec<BatchJobItem>,
    preset: PresetV2,
    output_mode: BatchOutputMode,
    protected_sources: HashSet<PathBuf>,
    cancel: Arc<AtomicBool>,
    max_jobs: usize,
    on_progress: F,
) -> BatchExportReportDto
where
    F: Fn(BatchProgressEventDto) + Send + Sync,
{
    let start = Instant::now();
    let total = items.len();
    let completed = AtomicUsize::new(0);
    let succeeded = AtomicUsize::new(0);
    let with_warnings = AtomicUsize::new(0);
    let failed = AtomicUsize::new(0);
    let cancelled = AtomicUsize::new(0);

    let cpu_cap = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4);
    let threads = max_jobs.clamp(1, cpu_cap.clamp(1, 4));
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(threads)
        .build()
        .expect("Failed to build bounded batch export thread pool");

    let outcomes: Vec<BatchFileOutcomeDto> = pool.install(|| {
        items
            .into_par_iter()
            .map(|item| {
                let file_name = item.file_name.clone();
                if cancel.load(Ordering::Acquire) {
                    let c = cancelled.fetch_add(1, Ordering::Relaxed) + 1;
                    let done = completed.fetch_add(1, Ordering::Relaxed) + 1;
                    on_progress(BatchProgressEventDto {
                        total,
                        completed: done,
                        succeeded: succeeded.load(Ordering::Relaxed),
                        with_warnings: with_warnings.load(Ordering::Relaxed),
                        failed: failed.load(Ordering::Relaxed),
                        cancelled: c,
                        current_file: file_name.clone(),
                    });
                    return BatchFileOutcomeDto {
                        file_id: item.file_id,
                        file_name,
                        status: BatchFileStatus::Cancelled,
                        output_path: None,
                        transformed_events: 0,
                        protected_events: 0,
                        passthrough_events: 0,
                        error: None,
                        diagnostics: Vec::new(),
                    };
                }

                let target_res = resolve_target_path(&item.file_name, &item.payload, &output_mode);
                let target = match target_res {
                    Ok(t) => t,
                    Err(err) => {
                        let f = failed.fetch_add(1, Ordering::Relaxed) + 1;
                        let done = completed.fetch_add(1, Ordering::Relaxed) + 1;
                        on_progress(BatchProgressEventDto {
                            total,
                            completed: done,
                            succeeded: succeeded.load(Ordering::Relaxed),
                            with_warnings: with_warnings.load(Ordering::Relaxed),
                            failed: f,
                            cancelled: cancelled.load(Ordering::Relaxed),
                            current_file: file_name.clone(),
                        });
                        return BatchFileOutcomeDto {
                            file_id: item.file_id,
                            file_name,
                            status: BatchFileStatus::Failed,
                            output_path: None,
                            transformed_events: 0,
                            protected_events: 0,
                            passthrough_events: 0,
                            error: Some(err),
                            diagnostics: Vec::new(),
                        };
                    }
                };

                let doc_res = match item.payload {
                    BatchJobPayload::Disk {
                        path,
                        encoding_override,
                        ..
                    } => parse_subtitle_file(&path, encoding_override.as_deref())
                        .map_err(|e| e.to_string()),
                    BatchJobPayload::Virtual { doc, .. } => Ok(doc),
                };

                let outcome = match doc_res {
                    Ok(doc) => {
                        let opts = ConvertOptions {
                            mode: item.mode,
                            selected_styles: if item.scope_customized {
                                Some(item.selected_styles)
                            } else {
                                None
                            },
                            excluded_events: item.excluded_events,
                            order_overrides: item.order_overrides,
                            merge_dual_events: item.merge_dual_events,
                            output_mode_override: None,
                        };
                        let res = convert_document(&doc, &preset, &opts);
                        // Combine file parse diagnostics and conversion diagnostics lightly.
                        let mut diags = doc.diagnostics.clone();
                        diags.extend(res.diagnostics);
                        // Drop parsed AST immediately before disk I/O completes / next file runs.
                        drop(doc);

                        let write_res = atomic_write_non_overwriting(
                            &target,
                            res.ass_text.as_bytes(),
                            &protected_sources,
                        );
                        drop(res.ass_text);

                        match write_res {
                            Ok(written) => {
                                let has_warn = diags
                                    .iter()
                                    .any(|d| d.severity != Severity::Info);
                                if has_warn {
                                    with_warnings.fetch_add(1, Ordering::Relaxed);
                                } else {
                                    succeeded.fetch_add(1, Ordering::Relaxed);
                                }
                                BatchFileOutcomeDto {
                                    file_id: item.file_id,
                                    file_name: file_name.clone(),
                                    status: if has_warn {
                                        BatchFileStatus::Warning
                                    } else {
                                        BatchFileStatus::Ok
                                    },
                                    output_path: Some(written.display().to_string()),
                                    transformed_events: res.stats.transformed_events,
                                    protected_events: res.stats.protected_events,
                                    passthrough_events: res.stats.passthrough_events,
                                    error: None,
                                    diagnostics: diags,
                                }
                            }
                            Err(err) => {
                                failed.fetch_add(1, Ordering::Relaxed);
                                BatchFileOutcomeDto {
                                    file_id: item.file_id,
                                    file_name: file_name.clone(),
                                    status: BatchFileStatus::Failed,
                                    output_path: None,
                                    transformed_events: 0,
                                    protected_events: 0,
                                    passthrough_events: 0,
                                    error: Some(err.to_string()),
                                    diagnostics: diags,
                                }
                            }
                        }
                    }
                    Err(err) => {
                        failed.fetch_add(1, Ordering::Relaxed);
                        BatchFileOutcomeDto {
                            file_id: item.file_id,
                            file_name: file_name.clone(),
                            status: BatchFileStatus::Failed,
                            output_path: None,
                            transformed_events: 0,
                            protected_events: 0,
                            passthrough_events: 0,
                            error: Some(err),
                            diagnostics: Vec::new(),
                        }
                    }
                };

                let done = completed.fetch_add(1, Ordering::Relaxed) + 1;
                on_progress(BatchProgressEventDto {
                    total,
                    completed: done,
                    succeeded: succeeded.load(Ordering::Relaxed),
                    with_warnings: with_warnings.load(Ordering::Relaxed),
                    failed: failed.load(Ordering::Relaxed),
                    cancelled: cancelled.load(Ordering::Relaxed),
                    current_file: file_name,
                });

                outcome
            })
            .collect()
    });

    BatchExportReportDto {
        total,
        succeeded: succeeded.load(Ordering::Relaxed),
        with_warnings: with_warnings.load(Ordering::Relaxed),
        failed: failed.load(Ordering::Relaxed),
        cancelled: cancelled.load(Ordering::Relaxed),
        elapsed_ms: start.elapsed().as_millis() as u64,
        items: outcomes,
    }
}
