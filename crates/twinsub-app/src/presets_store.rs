use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use twinsub_core::{Diagnostic, PresetV2, parse_preset_json};

const SHARE_PREFIX: &str = "TWINSUB2:";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppPreferences {
    pub last_preset_id: String,
    pub theme: String,
    pub backdrop_id: String,
}

impl Default for AppPreferences {
    fn default() -> Self {
        Self {
            last_preset_id: "netflix-cinema".to_string(),
            theme: "dark".to_string(),
            backdrop_id: "midnight".to_string(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredPresetEntry {
    /// Safe UUID storage key (used as `<storage_id>.json` filename on disk).
    pub storage_id: String,
    pub preset: PresetV2,
}

#[derive(Clone)]
pub struct PresetStore {
    root_dir: PathBuf,
}

impl PresetStore {
    pub fn from_system_default() -> Self {
        let base = if cfg!(windows) {
            std::env::var_os("LOCALAPPDATA")
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from("."))
                .join("TwinSub")
        } else if cfg!(target_os = "macos") {
            std::env::var_os("HOME")
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from("."))
                .join("Library")
                .join("Application Support")
                .join("TwinSub")
        } else {
            std::env::var_os("XDG_DATA_HOME")
                .map(PathBuf::from)
                .unwrap_or_else(|| {
                    std::env::var_os("HOME")
                        .map(PathBuf::from)
                        .unwrap_or_else(|| PathBuf::from("."))
                        .join(".local")
                        .join("share")
                })
                .join("twinsub")
        };
        Self { root_dir: base }
    }

    pub fn from_root(root_dir: impl Into<PathBuf>) -> Self {
        Self {
            root_dir: root_dir.into(),
        }
    }

    fn presets_dir(&self) -> PathBuf {
        self.root_dir.join("presets")
    }

    fn settings_path(&self) -> PathBuf {
        self.root_dir.join("settings.json")
    }

    fn is_valid_storage_id(id: &str) -> bool {
        Uuid::parse_str(id).is_ok()
    }

    pub fn list_user_presets(&self) -> Vec<StoredPresetEntry> {
        let dir = self.presets_dir();
        let Ok(entries) = fs::read_dir(&dir) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("json") {
                continue;
            }
            let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            if !Self::is_valid_storage_id(stem) {
                continue;
            }
            if let Ok(content) = fs::read_to_string(&path) {
                if let Ok((preset, _)) = parse_preset_json(&content) {
                    out.push(StoredPresetEntry {
                        storage_id: stem.to_string(),
                        preset,
                    });
                }
            }
        }
        out.sort_by(|a, b| a.preset.name.cmp(&b.preset.name));
        out
    }

    pub fn save_user_preset(
        &self,
        storage_id: Option<String>,
        mut preset: PresetV2,
    ) -> Result<StoredPresetEntry, String> {
        let dir = self.presets_dir();
        fs::create_dir_all(&dir).map_err(|e| format!("Failed creating presets dir: {e}"))?;

        let key = match storage_id.as_deref() {
            Some(id) if Self::is_valid_storage_id(id) => id.to_string(),
            _ => Uuid::new_v4().to_string(),
        };
        preset.version = 2;
        if preset.id.trim().is_empty() {
            preset.id = format!("user-{}", &key[..8]);
        }

        let target = dir.join(format!("{key}.json"));
        let tmp = dir.join(format!(".{key}.tmp"));
        let json = serde_json::to_string_pretty(&preset).map_err(|e| e.to_string())?;
        fs::write(&tmp, json.as_bytes()).map_err(|e| e.to_string())?;
        fs::rename(&tmp, &target).map_err(|e| {
            let _ = fs::remove_file(&tmp);
            e.to_string()
        })?;

        Ok(StoredPresetEntry {
            storage_id: key,
            preset,
        })
    }

    pub fn delete_user_preset(&self, storage_id: &str) -> Result<(), String> {
        if !Self::is_valid_storage_id(storage_id) {
            return Err("Invalid preset storage ID".to_string());
        }
        let target = self.presets_dir().join(format!("{storage_id}.json"));
        if target.exists() {
            fs::remove_file(&target).map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    pub fn import_preset_text(&self, text: &str) -> Result<(PresetV2, Vec<Diagnostic>), String> {
        let trimmed = text.trim();
        if trimmed.starts_with(SHARE_PREFIX) {
            let decoded = decode_share_code(trimmed)?;
            parse_preset_json(&decoded).map_err(|e| e.to_string())
        } else {
            parse_preset_json(trimmed).map_err(|e| e.to_string())
        }
    }

    pub fn load_preferences(&self) -> AppPreferences {
        let path = self.settings_path();
        fs::read_to_string(&path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save_preferences(&self, prefs: &AppPreferences) -> Result<(), String> {
        fs::create_dir_all(&self.root_dir).map_err(|e| e.to_string())?;
        let target = self.settings_path();
        let tmp = self.root_dir.join(".settings.tmp");
        let data = serde_json::to_string_pretty(prefs).map_err(|e| e.to_string())?;
        fs::write(&tmp, data.as_bytes()).map_err(|e| e.to_string())?;
        fs::rename(&tmp, &target).map_err(|e| {
            let _ = fs::remove_file(&tmp);
            e.to_string()
        })?;
        Ok(())
    }

    pub fn root_dir(&self) -> &Path {
        &self.root_dir
    }
}

pub fn encode_share_code(preset: &PresetV2) -> Result<String, String> {
    let json = serde_json::to_vec(preset).map_err(|e| e.to_string())?;
    Ok(format!("{SHARE_PREFIX}{}", base64url_encode(&json)))
}

pub fn decode_share_code(code: &str) -> Result<String, String> {
    let body = code
        .trim()
        .strip_prefix(SHARE_PREFIX)
        .ok_or_else(|| "Share code must start with TWINSUB2:".to_string())?;
    let bytes = base64url_decode(body.trim())?;
    String::from_utf8(bytes).map_err(|e| format!("Invalid UTF-8 in share code: {e}"))
}

// Minimal dependency-free RFC 4648 base64url encoder/decoder (no padding).
const B64_TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

fn base64url_encode(input: &[u8]) -> String {
    let mut out = String::with_capacity((input.len() * 4).div_ceil(3));
    let mut i = 0;
    while i < input.len() {
        let b0 = input[i] as u32;
        let b1 = if i + 1 < input.len() {
            input[i + 1] as u32
        } else {
            0
        };
        let b2 = if i + 2 < input.len() {
            input[i + 2] as u32
        } else {
            0
        };
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(B64_TABLE[((n >> 18) & 63) as usize] as char);
        out.push(B64_TABLE[((n >> 12) & 63) as usize] as char);
        if i + 1 < input.len() {
            out.push(B64_TABLE[((n >> 6) & 63) as usize] as char);
        }
        if i + 2 < input.len() {
            out.push(B64_TABLE[(n & 63) as usize] as char);
        }
        i += 3;
    }
    out
}

fn base64url_val(b: u8) -> Option<u32> {
    match b {
        b'A'..=b'Z' => Some((b - b'A') as u32),
        b'a'..=b'z' => Some((b - b'a') as u32 + 26),
        b'0'..=b'9' => Some((b - b'0') as u32 + 52),
        b'-' | b'+' => Some(62),
        b'_' | b'/' => Some(63),
        _ => None,
    }
}

fn base64url_decode(input: &str) -> Result<Vec<u8>, String> {
    let cleaned: Vec<u8> = input
        .bytes()
        .filter(|&b| !b.is_ascii_whitespace() && b != b'=')
        .collect();
    let mut out = Vec::with_capacity(cleaned.len() * 3 / 4);
    let mut i = 0;
    while i < cleaned.len() {
        let rem = cleaned.len() - i;
        if rem == 1 {
            return Err("Invalid base64url length".to_string());
        }
        let v0 = base64url_val(cleaned[i]).ok_or("Invalid base64url char")?;
        let v1 = base64url_val(cleaned[i + 1]).ok_or("Invalid base64url char")?;
        let v2 = if rem > 2 {
            base64url_val(cleaned[i + 2]).ok_or("Invalid base64url char")?
        } else {
            0
        };
        let v3 = if rem > 3 {
            base64url_val(cleaned[i + 3]).ok_or("Invalid base64url char")?
        } else {
            0
        };
        let n = (v0 << 18) | (v1 << 12) | (v2 << 6) | v3;
        out.push(((n >> 16) & 0xFF) as u8);
        if rem > 2 {
            out.push(((n >> 8) & 0xFF) as u8);
        }
        if rem > 3 {
            out.push((n & 0xFF) as u8);
        }
        i += 4;
    }
    Ok(out)
}
