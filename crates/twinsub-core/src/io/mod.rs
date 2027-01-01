pub mod atomic;

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use serde::Serialize;

use crate::diagnostics::{Diagnostic, DiagnosticCode, DiagnosticScope};

const SUBTITLE_EXTENSIONS: &[&str] = &["ass", "ssa", "srt", "vtt"];

#[derive(Debug, Clone, Copy, Default)]
pub struct ScanOptions {
    pub include_mkv: bool,
}

#[derive(Debug, Clone, Copy, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanProgress {
    pub scanned_dirs: usize,
    pub found_files: usize,
    pub skipped_entries: usize,
}

pub struct DirectoryScanResult {
    pub files: Vec<PathBuf>,
    pub mkv_files: Vec<PathBuf>,
    pub diagnostics: Vec<Diagnostic>,
    pub cancelled: bool,
}

/// Safely enumerate subtitle files layer-by-layer without following symlinks/junctions,
/// isolating unreadable subdirectories so sibling directories keep scanning.
pub fn scan_subtitle_files(root: &Path) -> DirectoryScanResult {
    scan_subtitle_files_with_options(root, ScanOptions::default(), None, |_| {})
}

/// Safely enumerate subtitle (and optionally MKV) files with cancellation and progress reporting.
pub fn scan_subtitle_files_with_options<F>(
    root: &Path,
    options: ScanOptions,
    cancel: Option<&AtomicBool>,
    mut on_progress: F,
) -> DirectoryScanResult
where
    F: FnMut(ScanProgress),
{
    let mut files = Vec::new();
    let mut mkv_files = Vec::new();
    let mut diagnostics = Vec::new();
    let mut seen_canonical: HashSet<String> = HashSet::new();
    let mut seen_mkv_canonical: HashSet<String> = HashSet::new();
    let mut stack = vec![root.to_path_buf()];
    let mut progress = ScanProgress::default();
    let mut cancelled = false;

    while let Some(dir) = stack.pop() {
        if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
            cancelled = true;
            break;
        }

        progress.scanned_dirs += 1;

        let entries = match fs::read_dir(&dir) {
            Ok(e) => e,
            Err(err) => {
                progress.skipped_entries += 1;
                diagnostics.push(Diagnostic::warning(
                    DiagnosticCode::DirectoryScanSkipped,
                    DiagnosticScope::File,
                    format!("Skipped unreadable directory '{}': {err}", dir.display()),
                ));
                on_progress(progress);
                continue;
            }
        };

        for entry_res in entries {
            if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
                cancelled = true;
                break;
            }

            let entry = match entry_res {
                Ok(e) => e,
                Err(err) => {
                    progress.skipped_entries += 1;
                    diagnostics.push(Diagnostic::warning(
                        DiagnosticCode::DirectoryScanSkipped,
                        DiagnosticScope::File,
                        format!("Skipped directory entry under '{}': {err}", dir.display()),
                    ));
                    continue;
                }
            };

            let path = entry.path();
            let meta = match fs::symlink_metadata(&path) {
                Ok(m) => m,
                Err(err) => {
                    progress.skipped_entries += 1;
                    diagnostics.push(Diagnostic::warning(
                        DiagnosticCode::DirectoryScanSkipped,
                        DiagnosticScope::File,
                        format!("Skipped unreadable path '{}': {err}", path.display()),
                    ));
                    continue;
                }
            };

            // Skip symlinks and Windows directory junctions to prevent infinite loops.
            if meta.file_type().is_symlink() || is_windows_reparse_point(&meta) {
                progress.skipped_entries += 1;
                diagnostics.push(Diagnostic::info(
                    DiagnosticCode::DirectoryScanSkipped,
                    DiagnosticScope::File,
                    format!("Skipped symlink/junction: '{}'", path.display()),
                ));
                continue;
            }

            if meta.is_dir() {
                stack.push(path);
            } else if meta.is_file() {
                let ext = path
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(|e| e.to_ascii_lowercase());
                if let Some(ext) = ext {
                    if SUBTITLE_EXTENSIONS.contains(&ext.as_str()) {
                        let key = canonical_dedup_key(&path);
                        if seen_canonical.insert(key) {
                            files.push(path);
                            progress.found_files += 1;
                        }
                    } else if options.include_mkv && ext == "mkv" {
                        let key = canonical_dedup_key(&path);
                        if seen_mkv_canonical.insert(key) {
                            mkv_files.push(path);
                            progress.found_files += 1;
                        }
                    }
                }
            }
        }

        on_progress(progress);
        if cancelled {
            break;
        }
    }

    files.sort();
    mkv_files.sort();
    DirectoryScanResult {
        files,
        mkv_files,
        diagnostics,
        cancelled,
    }
}

fn canonical_dedup_key(path: &Path) -> String {
    let key = fs::canonicalize(path)
        .unwrap_or_else(|_| path.to_path_buf())
        .to_string_lossy()
        .to_string();
    #[cfg(windows)]
    let key = key.to_ascii_lowercase();
    key
}

#[cfg(windows)]
fn is_windows_reparse_point(meta: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
    meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
}

#[cfg(not(windows))]
fn is_windows_reparse_point(_meta: &fs::Metadata) -> bool {
    false
}
