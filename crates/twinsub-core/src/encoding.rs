use chardetng::EncodingDetector;
use encoding_rs::{Encoding, UTF_8, UTF_16BE, UTF_16LE};
use serde::{Deserialize, Serialize};

use crate::diagnostics::{CoreError, Diagnostic, DiagnosticCode, DiagnosticScope};

pub const SOFT_FILE_SIZE_LIMIT: usize = 20 * 1024 * 1024;
pub const HARD_FILE_SIZE_LIMIT: usize = 64 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LineEnding {
    CrLf,
    Lf,
}

impl LineEnding {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::CrLf => "\r\n",
            Self::Lf => "\n",
        }
    }
}

#[derive(Debug, Clone)]
pub struct DecodedText {
    pub text: String,
    pub encoding_name: String,
    pub had_bom: bool,
    pub line_ending: LineEnding,
    pub diagnostics: Vec<Diagnostic>,
}

fn detect_line_ending(text: &str) -> LineEnding {
    let mut crlf = 0usize;
    let mut lf = 0usize;
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\r' && i + 1 < bytes.len() && bytes[i + 1] == b'\n' {
            crlf += 1;
            i += 2;
        } else if bytes[i] == b'\n' {
            lf += 1;
            i += 1;
        } else {
            i += 1;
        }
    }
    if crlf > lf {
        LineEnding::CrLf
    } else {
        LineEnding::Lf
    }
}

fn decode_utf32(bytes: &[u8], little_endian: bool) -> (String, bool) {
    let mut out = String::with_capacity(bytes.len() / 4);
    let mut had_replacement = false;
    let mut chunks = bytes.chunks_exact(4);
    for c in &mut chunks {
        let code = if little_endian {
            u32::from_le_bytes([c[0], c[1], c[2], c[3]])
        } else {
            u32::from_be_bytes([c[0], c[1], c[2], c[3]])
        };
        if let Some(ch) = char::from_u32(code) {
            out.push(ch);
        } else {
            out.push('\u{FFFD}');
            had_replacement = true;
        }
    }
    if !chunks.remainder().is_empty() {
        out.push('\u{FFFD}');
        had_replacement = true;
    }
    (out, had_replacement)
}

pub fn decode_bytes(
    bytes: &[u8],
    override_encoding: Option<&str>,
) -> Result<DecodedText, CoreError> {
    if bytes.len() > HARD_FILE_SIZE_LIMIT {
        return Err(CoreError::FileTooLarge {
            size: bytes.len(),
            limit: HARD_FILE_SIZE_LIMIT,
        });
    }

    let mut diagnostics = Vec::new();
    if bytes.len() > SOFT_FILE_SIZE_LIMIT {
        diagnostics.push(Diagnostic::warning(
            DiagnosticCode::FileSizeSoftLimitExceeded,
            DiagnosticScope::File,
            format!(
                "File size {:.1} MB exceeds soft threshold {:.1} MB; proceeding with caution.",
                bytes.len() as f64 / (1024.0 * 1024.0),
                SOFT_FILE_SIZE_LIMIT as f64 / (1024.0 * 1024.0)
            ),
        ));
    }

    // Manual encoding override takes highest priority.
    if let Some(label) = override_encoding.map(str::trim).filter(|s| !s.is_empty()) {
        let normalized = label.to_ascii_lowercase().replace('_', "-");
        if normalized == "utf-32le" || normalized == "utf32le" {
            let (slice, had_bom) = match bytes.strip_prefix(&[0xFF, 0xFE, 0x00, 0x00]) {
                Some(rest) => (rest, true),
                None => (bytes, false),
            };
            let (text, had_err) = decode_utf32(slice, true);
            if had_err {
                diagnostics.push(Diagnostic::warning(
                    DiagnosticCode::EncodingFallback,
                    DiagnosticScope::File,
                    "Some invalid UTF-32LE code points were replaced with U+FFFD.",
                ));
            }
            let line_ending = detect_line_ending(&text);
            return Ok(DecodedText {
                text,
                encoding_name: "UTF-32LE".to_string(),
                had_bom,
                line_ending,
                diagnostics,
            });
        }
        if normalized == "utf-32be" || normalized == "utf32be" {
            let (slice, had_bom) = match bytes.strip_prefix(&[0x00, 0x00, 0xFE, 0xFF]) {
                Some(rest) => (rest, true),
                None => (bytes, false),
            };
            let (text, had_err) = decode_utf32(slice, false);
            if had_err {
                diagnostics.push(Diagnostic::warning(
                    DiagnosticCode::EncodingFallback,
                    DiagnosticScope::File,
                    "Some invalid UTF-32BE code points were replaced with U+FFFD.",
                ));
            }
            let line_ending = detect_line_ending(&text);
            return Ok(DecodedText {
                text,
                encoding_name: "UTF-32BE".to_string(),
                had_bom,
                line_ending,
                diagnostics,
            });
        }

        let enc = Encoding::for_label(normalized.as_bytes())
            .ok_or_else(|| CoreError::InvalidEncoding(label.to_string()))?;
        let (cow, had_errors) = enc.decode_without_bom_handling(bytes);
        let mut text = cow.into_owned();
        let had_bom = if text.starts_with('\u{FEFF}') {
            text.remove(0);
            true
        } else {
            false
        };
        if had_errors {
            diagnostics.push(Diagnostic::warning(
                DiagnosticCode::EncodingFallback,
                DiagnosticScope::File,
                format!(
                    "Some bytes could not be cleanly decoded using override encoding '{}'.",
                    enc.name()
                ),
            ));
        }
        let line_ending = detect_line_ending(&text);
        return Ok(DecodedText {
            text,
            encoding_name: enc.name().to_string(),
            had_bom,
            line_ending,
            diagnostics,
        });
    }

    // BOM detection in strict order: UTF-32LE, UTF-32BE, UTF-8, UTF-16LE, UTF-16BE.
    if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE, 0x00, 0x00]) {
        let (text, had_err) = decode_utf32(rest, true);
        if had_err {
            diagnostics.push(Diagnostic::warning(
                DiagnosticCode::EncodingFallback,
                DiagnosticScope::File,
                "Some invalid UTF-32LE code points were replaced with U+FFFD.",
            ));
        }
        let line_ending = detect_line_ending(&text);
        return Ok(DecodedText {
            text,
            encoding_name: "UTF-32LE".to_string(),
            had_bom: true,
            line_ending,
            diagnostics,
        });
    }
    if let Some(rest) = bytes.strip_prefix(&[0x00, 0x00, 0xFE, 0xFF]) {
        let (text, had_err) = decode_utf32(rest, false);
        if had_err {
            diagnostics.push(Diagnostic::warning(
                DiagnosticCode::EncodingFallback,
                DiagnosticScope::File,
                "Some invalid UTF-32BE code points were replaced with U+FFFD.",
            ));
        }
        let line_ending = detect_line_ending(&text);
        return Ok(DecodedText {
            text,
            encoding_name: "UTF-32BE".to_string(),
            had_bom: true,
            line_ending,
            diagnostics,
        });
    }
    if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        if let Ok(s) = std::str::from_utf8(rest) {
            let line_ending = detect_line_ending(s);
            return Ok(DecodedText {
                text: s.to_string(),
                encoding_name: "UTF-8".to_string(),
                had_bom: true,
                line_ending,
                diagnostics,
            });
        }
        let (cow, _, _) = UTF_8.decode(bytes);
        let text = cow.into_owned();
        diagnostics.push(Diagnostic::warning(
            DiagnosticCode::EncodingFallback,
            DiagnosticScope::File,
            "UTF-8 BOM detected but file contained invalid UTF-8 sequences; replaced invalid bytes.",
        ));
        let line_ending = detect_line_ending(&text);
        return Ok(DecodedText {
            text,
            encoding_name: "UTF-8".to_string(),
            had_bom: true,
            line_ending,
            diagnostics,
        });
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        let (cow, had_err) = UTF_16LE.decode_without_bom_handling(rest);
        let text = cow.into_owned();
        if had_err {
            diagnostics.push(Diagnostic::warning(
                DiagnosticCode::EncodingFallback,
                DiagnosticScope::File,
                "Some invalid UTF-16LE sequences were replaced with U+FFFD.",
            ));
        }
        let line_ending = detect_line_ending(&text);
        return Ok(DecodedText {
            text,
            encoding_name: "UTF-16LE".to_string(),
            had_bom: true,
            line_ending,
            diagnostics,
        });
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        let (cow, had_err) = UTF_16BE.decode_without_bom_handling(rest);
        let text = cow.into_owned();
        if had_err {
            diagnostics.push(Diagnostic::warning(
                DiagnosticCode::EncodingFallback,
                DiagnosticScope::File,
                "Some invalid UTF-16BE sequences were replaced with U+FFFD.",
            ));
        }
        let line_ending = detect_line_ending(&text);
        return Ok(DecodedText {
            text,
            encoding_name: "UTF-16BE".to_string(),
            had_bom: true,
            line_ending,
            diagnostics,
        });
    }

    // Strict UTF-8 check before statistical detection.
    if let Ok(s) = std::str::from_utf8(bytes) {
        let line_ending = detect_line_ending(s);
        return Ok(DecodedText {
            text: s.to_string(),
            encoding_name: "UTF-8".to_string(),
            had_bom: false,
            line_ending,
            diagnostics,
        });
    }

    // Fallback to chardetng statistical encoding detection.
    let mut detector = EncodingDetector::new();
    let sample_len = bytes.len().min(256 * 1024);
    detector.feed(&bytes[..sample_len], sample_len == bytes.len());
    let detected = detector.guess(None, true);
    let (cow, had_err) = detected.decode_without_bom_handling(bytes);
    let text = cow.into_owned();
    let line_ending = detect_line_ending(&text);
    diagnostics.push(Diagnostic::warning(
        DiagnosticCode::EncodingFallback,
        DiagnosticScope::File,
        format!(
            "Non-UTF-8 input detected; decoded using fallback encoding '{}'{}",
            detected.name(),
            if had_err {
                " (with replacement characters)"
            } else {
                ""
            }
        ),
    ));

    Ok(DecodedText {
        text,
        encoding_name: detected.name().to_string(),
        had_bom: false,
        line_ending,
        diagnostics,
    })
}
