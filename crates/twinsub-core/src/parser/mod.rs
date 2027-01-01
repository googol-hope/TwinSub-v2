pub mod ass;
pub mod ass_tags;
pub mod srt;

use std::path::Path;

use crate::analyzer::analyze_document;
use crate::diagnostics::CoreError;
use crate::encoding::decode_bytes;
use crate::model::ast::{AssDocument, SourceFormat};
use crate::model::ir::SubtitleDocument;

pub fn detect_format(text: &str, file_hint: Option<&Path>) -> SourceFormat {
    let ext = file_hint
        .and_then(|p| p.extension())
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase());

    // Content sniffing first for strong markers.
    let head: String = text.chars().take(4096).collect();
    let head_lower = head.to_ascii_lowercase();

    if head_lower.contains("[script info]")
        || head_lower.contains("[v4+ styles]")
        || head_lower.contains("[v4 styles]")
        || head_lower.contains("[events]")
    {
        if head_lower.contains("[v4 styles]") && !head_lower.contains("[v4+ styles]") {
            return SourceFormat::Ssa;
        }
        return SourceFormat::Ass;
    }

    if head.trim_start().to_ascii_uppercase().starts_with("WEBVTT") {
        return SourceFormat::WebVtt;
    }

    if head.contains("-->") {
        return match ext.as_deref() {
            Some("vtt") => SourceFormat::WebVtt,
            _ => SourceFormat::Srt,
        };
    }

    match ext.as_deref() {
        Some("ass") => SourceFormat::Ass,
        Some("ssa") => SourceFormat::Ssa,
        Some("vtt") => SourceFormat::WebVtt,
        _ => SourceFormat::Srt,
    }
}

pub fn parse_raw_document(
    bytes: &[u8],
    file_hint: Option<&Path>,
    encoding_override: Option<&str>,
) -> Result<AssDocument, CoreError> {
    let decoded = decode_bytes(bytes, encoding_override)?;
    let fmt = detect_format(&decoded.text, file_hint);
    let doc = match fmt {
        SourceFormat::Ass | SourceFormat::Ssa => ass::parse_ass_document(decoded),
        SourceFormat::Srt => srt::parse_srt_or_vtt_document(decoded, false),
        SourceFormat::WebVtt => srt::parse_srt_or_vtt_document(decoded, true),
    };
    Ok(doc)
}

pub fn parse_subtitle_bytes(
    bytes: &[u8],
    file_hint: Option<&Path>,
    encoding_override: Option<&str>,
) -> Result<SubtitleDocument, CoreError> {
    let ass = parse_raw_document(bytes, file_hint, encoding_override)?;
    Ok(analyze_document(ass))
}

pub fn check_file_size_limit(len: u64) -> Result<(), CoreError> {
    let limit = crate::encoding::HARD_FILE_SIZE_LIMIT as u64;
    if len > limit {
        return Err(CoreError::FileTooLarge {
            size: len.min(usize::MAX as u64) as usize,
            limit: crate::encoding::HARD_FILE_SIZE_LIMIT,
        });
    }
    Ok(())
}

pub fn parse_subtitle_file(
    path: &Path,
    encoding_override: Option<&str>,
) -> Result<SubtitleDocument, CoreError> {
    let meta = std::fs::metadata(path)?;
    check_file_size_limit(meta.len())?;
    let bytes = std::fs::read(path)?;
    parse_subtitle_bytes(&bytes, Some(path), encoding_override)
}
