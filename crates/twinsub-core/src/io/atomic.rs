use std::collections::HashSet;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use uuid::Uuid;

use crate::diagnostics::CoreError;

fn normalize_path_key(path: &Path) -> String {
    let abs = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let s = abs.to_string_lossy().to_string();
    #[cfg(windows)]
    {
        s.to_ascii_lowercase()
    }
    #[cfg(not(windows))]
    {
        s
    }
}

fn candidate_path(base: &Path, attempt: usize) -> PathBuf {
    if attempt == 1 {
        return base.to_path_buf();
    }
    let parent = base.parent().unwrap_or_else(|| Path::new(""));
    let stem = base
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "output".to_string());
    let ext = base
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();
    parent.join(format!("{stem}.{attempt}{ext}"))
}

/// Atomically write `content` to `target_path` without ever overwriting an existing file
/// or touching any path in `protected_sources`.
///
/// Strategy:
/// 1. Write full payload into `.twinsub-<uuid>.tmp` in the same directory and `sync_all()`.
/// 2. Atomically claim `stem.ext`, `stem.2.ext`, `stem.3.ext`, ... using `hard_link`
///    (fails atomically with `AlreadyExists` under concurrent multi-thread/multi-process races).
/// 3. Remove `.tmp` on both success and failure.
pub fn atomic_write_non_overwriting(
    target_path: &Path,
    content: &[u8],
    protected_sources: &HashSet<PathBuf>,
) -> Result<PathBuf, CoreError> {
    let parent = target_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)?;

    let protected_keys: HashSet<String> = protected_sources
        .iter()
        .map(|p| normalize_path_key(p))
        .collect();

    let tmp_name = format!(".twinsub-{}.tmp", Uuid::new_v4());
    let tmp_path = parent.join(tmp_name);

    let write_res = (|| -> Result<(), CoreError> {
        let mut f = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp_path)?;
        f.write_all(content)?;
        f.sync_all()?;
        Ok(())
    })();

    if let Err(e) = write_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(e);
    }

    let mut attempt = 1usize;
    let max_attempts = 10_000usize;
    loop {
        if attempt > max_attempts {
            let _ = fs::remove_file(&tmp_path);
            return Err(CoreError::Io(std::io::Error::new(
                std::io::ErrorKind::AlreadyExists,
                "Exceeded max non-overwriting suffix attempts",
            )));
        }

        let cand = candidate_path(target_path, attempt);
        let cand_key = normalize_path_key(&cand);
        if protected_keys.contains(&cand_key) {
            attempt += 1;
            continue;
        }

        match fs::hard_link(&tmp_path, &cand) {
            Ok(()) => {
                let _ = fs::remove_file(&tmp_path);
                return Ok(cand);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                attempt += 1;
            }
            Err(e) if e.kind() == std::io::ErrorKind::Unsupported => {
                // Filesystem without hard link support: fall back to atomic create_new.
                match OpenOptions::new().write(true).create_new(true).open(&cand) {
                    Ok(mut out) => {
                        let w = out.write_all(content).and_then(|_| out.sync_all());
                        let _ = fs::remove_file(&tmp_path);
                        match w {
                            Ok(()) => return Ok(cand),
                            Err(err) => {
                                let _ = fs::remove_file(&cand);
                                return Err(CoreError::Io(err));
                            }
                        }
                    }
                    Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {
                        attempt += 1;
                    }
                    Err(err) => {
                        let _ = fs::remove_file(&tmp_path);
                        return Err(CoreError::Io(err));
                    }
                }
            }
            Err(e) => {
                let _ = fs::remove_file(&tmp_path);
                return Err(CoreError::Io(e));
            }
        }
    }
}
