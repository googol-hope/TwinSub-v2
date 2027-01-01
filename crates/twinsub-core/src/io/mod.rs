pub mod atomic;

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use crate::diagnostics::{Diagnostic, DiagnosticCode, DiagnosticScope};

const SUBTITLE_EXTENSIONS: &[&str] = &["ass", "ssa", "srt", "vtt"];

pub struct DirectoryScanResult {
    pub files: Vec<PathBuf>,
    pub diagnostics: Vec<Diagnostic>,
}

/// Safely enumerate subtitle files layer-by-layer without following symlinks/junctions,
/// isolating unreadable subdirectories so sibling directories keep scanning.
pub fn scan_subtitle_files(root: &Path) -> DirectoryScanResult {
    let mut files = Vec::new();
    let mut diagnostics = Vec::new();
    let mut seen_canonical: HashSet<String> = HashSet::new();
    let mut stack = vec![root.to_path_buf()];

    while let Some(dir) = stack.pop() {
        let entries = match fs::read_dir(&dir) {
            Ok(e) => e,
            Err(err) => {
                diagnostics.push(Diagnostic::warning(
                    DiagnosticCode::DirectoryScanSkipped,
                    DiagnosticScope::File,
                    format!("Skipped unreadable directory '{}': {err}", dir.display()),
                ));
                continue;
            }
        };

        for entry_res in entries {
            let entry = match entry_res {
                Ok(e) => e,
                Err(err) => {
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
                let is_sub = path
                    .extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| SUBTITLE_EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()));
                if is_sub {
                    let key = fs::canonicalize(&path)
                        .unwrap_or_else(|_| path.clone())
                        .to_string_lossy()
                        .to_string();
                    #[cfg(windows)]
                    let key = key.to_ascii_lowercase();
                    if seen_canonical.insert(key) {
                        files.push(path);
                    }
                }
            }
        }
    }

    files.sort();
    DirectoryScanResult { files, diagnostics }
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
