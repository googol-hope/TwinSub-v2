use crate::diagnostics::{Diagnostic, DiagnosticCode, DiagnosticScope};
use crate::model::ast::{
    AlphaChannel, AssTag, BoldValue, ColorChannel, InlineSegment, ProtectionReason,
};
use crate::model::color::{parse_ass_inline_alpha, parse_ass_inline_bgr};

/// Parse ASS dialogue text into structured `InlineSegment` tokens using a zero-regex state machine.
pub fn parse_ass_text(input: &str, event_id: usize) -> (Vec<InlineSegment>, Vec<Diagnostic>) {
    let mut segments = Vec::new();
    let mut diagnostics = Vec::new();
    let mut buf = String::new();
    let bytes = input.as_bytes();
    let mut i = 0;

    while i < bytes.len() {
        match bytes[i] {
            b'{' => {
                // Find matching '}', accounting for balanced parentheses inside override tags.
                let mut j = i + 1;
                let mut paren_depth = 0usize;
                let mut found_close = None;
                while j < bytes.len() {
                    match bytes[j] {
                        b'(' => paren_depth += 1,
                        b')' => paren_depth = paren_depth.saturating_sub(1),
                        b'}' if paren_depth == 0 => {
                            found_close = Some(j);
                            break;
                        }
                        b'}' => {
                            // Stray '}' inside unclosed paren: treat as end of block for recovery.
                            found_close = Some(j);
                            break;
                        }
                        _ => {}
                    }
                    j += 1;
                }

                if let Some(close) = found_close {
                    if !buf.is_empty() {
                        segments.push(InlineSegment::Text(std::mem::take(&mut buf)));
                    }
                    let inner = &input[i + 1..close];
                    let tags = parse_override_block(inner);
                    segments.push(InlineSegment::OverrideBlock(tags));
                    i = close + 1;
                } else {
                    // Unclosed '{': degrade gracefully to literal text and emit diagnostic.
                    diagnostics.push(Diagnostic::warning(
                        DiagnosticCode::UnclosedOverrideBlock,
                        DiagnosticScope::Event(event_id),
                        "Unclosed '{' in ASS dialogue text; preserved as literal text.",
                    ));
                    buf.push('{');
                    i += 1;
                }
            }
            b'\\' if i + 1 < bytes.len() => match bytes[i + 1] {
                b'N' => {
                    if !buf.is_empty() {
                        segments.push(InlineSegment::Text(std::mem::take(&mut buf)));
                    }
                    segments.push(InlineSegment::HardBreak);
                    i += 2;
                }
                b'n' => {
                    if !buf.is_empty() {
                        segments.push(InlineSegment::Text(std::mem::take(&mut buf)));
                    }
                    segments.push(InlineSegment::SoftBreak);
                    i += 2;
                }
                b'h' => {
                    if !buf.is_empty() {
                        segments.push(InlineSegment::Text(std::mem::take(&mut buf)));
                    }
                    segments.push(InlineSegment::HardSpace);
                    i += 2;
                }
                _ => {
                    buf.push('\\');
                    i += 1;
                }
            },
            _ => {
                let ch = input[i..].chars().next().unwrap();
                buf.push(ch);
                i += ch.len_utf8();
            }
        }
    }

    if !buf.is_empty() {
        segments.push(InlineSegment::Text(buf));
    }

    (segments, diagnostics)
}

/// Split `{...}` inner content into individual ASS tags without breaking inside `(...)` (e.g. `\t(...)`).
pub fn parse_override_block(inner: &str) -> Vec<AssTag> {
    let mut tags = Vec::new();
    let bytes = inner.as_bytes();
    let mut i = 0;

    while i < bytes.len() {
        if bytes[i] == b'\\' {
            let start = i;
            i += 1;
            let mut paren_depth = 0usize;
            while i < bytes.len() {
                match bytes[i] {
                    b'(' => {
                        paren_depth += 1;
                        i += 1;
                    }
                    b')' => {
                        paren_depth = paren_depth.saturating_sub(1);
                        i += 1;
                    }
                    b'\\' if paren_depth == 0 => break,
                    _ => i += 1,
                }
            }
            let raw = &inner[start..i];
            if raw.len() > 1 {
                tags.push(parse_single_tag(raw));
            }
        } else {
            let start = i;
            while i < bytes.len() && bytes[i] != b'\\' {
                i += 1;
            }
            let comment = inner[start..i].trim();
            if !comment.is_empty() {
                tags.push(AssTag::Comment(comment.to_string()));
            }
        }
    }

    tags
}

fn parse_single_tag(raw: &str) -> AssTag {
    let body = raw.strip_prefix('\\').unwrap_or(raw);
    let body_trimmed = body.trim();
    if body_trimmed.is_empty() {
        return AssTag::Opaque(raw.to_string());
    }

    // Check function-like tags with '(' first.
    if let Some((name, _args)) = body_trimmed.split_once('(') {
        let name_lower = name.trim().to_ascii_lowercase();
        return match name_lower.as_str() {
            "t" => AssTag::Protected {
                name: "t".to_string(),
                raw: raw.to_string(),
            },
            "clip" | "iclip" => {
                if is_simple_rect_clip(body_trimmed) {
                    AssTag::OtherKnown {
                        name: name_lower,
                        raw: raw.to_string(),
                    }
                } else {
                    AssTag::Protected {
                        name: name_lower,
                        raw: raw.to_string(),
                    }
                }
            }
            "pos" | "move" | "org" => AssTag::Protected {
                name: name_lower,
                raw: raw.to_string(),
            },
            "fad" | "fade" => AssTag::Fade(raw.to_string()),
            _ => AssTag::Opaque(raw.to_string()),
        };
    }

    // Multi-character prefix tags (ordered longest-first to avoid ambiguity).
    let exact_prefixes: &[(&str, &str)] = &[
        ("alpha", "alpha"),
        ("xbord", "xbord"),
        ("ybord", "ybord"),
        ("xshad", "xshad"),
        ("yshad", "yshad"),
        ("bord", "bord"),
        ("shad", "shad"),
        ("blur", "blur"),
        ("fscx", "fscx"),
        ("fscy", "fscy"),
        ("frz", "frz"),
        ("frx", "frx"),
        ("fry", "fry"),
        ("fax", "fax"),
        ("fay", "fay"),
        ("fsp", "fsp"),
        ("pbo", "pbo"),
        ("fn", "fn"),
        ("fs", "fs"),
        ("fe", "fe"),
        ("fr", "frz"),
        ("be", "be"),
        ("an", "an"),
        ("kf", "kf"),
        ("ko", "ko"),
        ("kt", "kt"),
        ("1c", "1c"),
        ("2c", "2c"),
        ("3c", "3c"),
        ("4c", "4c"),
        ("1a", "1a"),
        ("2a", "2a"),
        ("3a", "3a"),
        ("4a", "4a"),
    ];

    for &(prefix, canonical) in exact_prefixes {
        if body_trimmed
            .get(..prefix.len())
            .is_some_and(|head| head.eq_ignore_ascii_case(prefix))
        {
            let rest = body_trimmed[prefix.len()..].trim();
            // Ensure `fr` doesn't capture something like `fra...` unless valid numeric arg.
            if prefix == "a" || prefix == "an" {
                if !rest.is_empty() && !rest.bytes().next().unwrap().is_ascii_digit() {
                    continue;
                }
            }
            return match canonical {
                "alpha" => AssTag::Alpha {
                    channel: AlphaChannel::All,
                    alpha: if rest.is_empty() {
                        None
                    } else {
                        parse_ass_inline_alpha(rest)
                    },
                },
                "1a" => AssTag::Alpha {
                    channel: AlphaChannel::Primary,
                    alpha: if rest.is_empty() {
                        None
                    } else {
                        parse_ass_inline_alpha(rest)
                    },
                },
                "2a" => AssTag::Alpha {
                    channel: AlphaChannel::Secondary,
                    alpha: if rest.is_empty() {
                        None
                    } else {
                        parse_ass_inline_alpha(rest)
                    },
                },
                "3a" => AssTag::Alpha {
                    channel: AlphaChannel::Outline,
                    alpha: if rest.is_empty() {
                        None
                    } else {
                        parse_ass_inline_alpha(rest)
                    },
                },
                "4a" => AssTag::Alpha {
                    channel: AlphaChannel::Back,
                    alpha: if rest.is_empty() {
                        None
                    } else {
                        parse_ass_inline_alpha(rest)
                    },
                },
                "1c" => AssTag::Color {
                    channel: ColorChannel::Primary,
                    bgr: if rest.is_empty() {
                        None
                    } else {
                        parse_ass_inline_bgr(rest)
                    },
                },
                "2c" => AssTag::Color {
                    channel: ColorChannel::Secondary,
                    bgr: if rest.is_empty() {
                        None
                    } else {
                        parse_ass_inline_bgr(rest)
                    },
                },
                "3c" => AssTag::Color {
                    channel: ColorChannel::Outline,
                    bgr: if rest.is_empty() {
                        None
                    } else {
                        parse_ass_inline_bgr(rest)
                    },
                },
                "4c" => AssTag::Color {
                    channel: ColorChannel::Back,
                    bgr: if rest.is_empty() {
                        None
                    } else {
                        parse_ass_inline_bgr(rest)
                    },
                },
                "bord" => {
                    if rest.is_empty() {
                        AssTag::Border(None)
                    } else if let Ok(v) = rest.parse::<f32>() {
                        AssTag::Border(Some(v))
                    } else {
                        AssTag::Opaque(raw.to_string())
                    }
                }
                "shad" => {
                    if rest.is_empty() {
                        AssTag::Shadow(None)
                    } else if let Ok(v) = rest.parse::<f32>() {
                        AssTag::Shadow(Some(v))
                    } else {
                        AssTag::Opaque(raw.to_string())
                    }
                }
                "blur" => rest
                    .parse::<f32>()
                    .map(AssTag::Blur)
                    .unwrap_or_else(|_| AssTag::Opaque(raw.to_string())),
                "be" => rest
                    .parse::<f32>()
                    .map(AssTag::BorderEdge)
                    .unwrap_or_else(|_| AssTag::Opaque(raw.to_string())),
                "fn" => AssTag::FontName(if rest.is_empty() {
                    None
                } else {
                    Some(rest.to_string())
                }),
                "fs" => {
                    if rest.is_empty() {
                        AssTag::FontSize(None)
                    } else if let Ok(v) = rest.parse::<f32>() {
                        AssTag::FontSize(Some(v))
                    } else {
                        AssTag::Opaque(raw.to_string())
                    }
                }
                "fsp" => {
                    if rest.is_empty() {
                        AssTag::FontSpacing(None)
                    } else if let Ok(v) = rest.parse::<f32>() {
                        AssTag::FontSpacing(Some(v))
                    } else {
                        AssTag::Opaque(raw.to_string())
                    }
                }
                "fscx" => rest
                    .parse::<f32>()
                    .map(AssTag::ScaleX)
                    .unwrap_or_else(|_| AssTag::Opaque(raw.to_string())),
                "fscy" => rest
                    .parse::<f32>()
                    .map(AssTag::ScaleY)
                    .unwrap_or_else(|_| AssTag::Opaque(raw.to_string())),
                "frz" => rest
                    .parse::<f32>()
                    .map(AssTag::RotateZ)
                    .unwrap_or_else(|_| AssTag::Opaque(raw.to_string())),
                "an" => rest
                    .parse::<u8>()
                    .ok()
                    .filter(|&n| (1..=9).contains(&n))
                    .map(AssTag::Alignment)
                    .unwrap_or_else(|| AssTag::Opaque(raw.to_string())),
                "kf" | "ko" | "kt" => AssTag::Protected {
                    name: canonical.to_string(),
                    raw: raw.to_string(),
                },
                "xbord" | "ybord" | "xshad" | "yshad" | "frx" | "fry" | "fax" | "fay" | "fe"
                | "pbo" => AssTag::OtherKnown {
                    name: canonical.to_string(),
                    raw: raw.to_string(),
                },
                _ => AssTag::Opaque(raw.to_string()),
            };
        }
    }

    // Single-letter tags.
    let first = body_trimmed.as_bytes()[0];
    if !first.is_ascii() {
        return AssTag::Opaque(raw.to_string());
    }
    let rest = body_trimmed[1..].trim();
    match first {
        b'b' | b'B' => {
            if rest.is_empty() {
                AssTag::Bold(None)
            } else if rest == "0" {
                AssTag::Bold(Some(BoldValue::Bool(false)))
            } else if rest == "1" {
                AssTag::Bold(Some(BoldValue::Bool(true)))
            } else if let Ok(w) = rest.parse::<u16>() {
                if w == 0 {
                    AssTag::Bold(Some(BoldValue::Bool(false)))
                } else if w == 1 {
                    AssTag::Bold(Some(BoldValue::Bool(true)))
                } else {
                    AssTag::Bold(Some(BoldValue::Weight(w)))
                }
            } else {
                AssTag::Opaque(raw.to_string())
            }
        }
        b'i' | b'I' => match rest {
            "" => AssTag::Italic(None),
            "0" => AssTag::Italic(Some(false)),
            "1" => AssTag::Italic(Some(true)),
            _ => AssTag::Opaque(raw.to_string()),
        },
        b'u' | b'U' => match rest {
            "" => AssTag::Underline(None),
            "0" => AssTag::Underline(Some(false)),
            "1" => AssTag::Underline(Some(true)),
            _ => AssTag::Opaque(raw.to_string()),
        },
        b's' | b'S' => match rest {
            "" => AssTag::Strikeout(None),
            "0" => AssTag::Strikeout(Some(false)),
            "1" => AssTag::Strikeout(Some(true)),
            _ => AssTag::Opaque(raw.to_string()),
        },
        b'c' | b'C' => AssTag::Color {
            channel: ColorChannel::Primary,
            bgr: if rest.is_empty() {
                None
            } else {
                parse_ass_inline_bgr(rest)
            },
        },
        b'r' | b'R' => AssTag::Reset(if rest.is_empty() {
            None
        } else {
            Some(rest.to_string())
        }),
        b'k' | b'K' => AssTag::Protected {
            name: if first == b'K' {
                "K".to_string()
            } else {
                "k".to_string()
            },
            raw: raw.to_string(),
        },
        b'p' | b'P' => {
            if let Ok(scale) = rest.parse::<u32>() {
                if scale >= 1 {
                    AssTag::Protected {
                        name: "p".to_string(),
                        raw: raw.to_string(),
                    }
                } else {
                    AssTag::OtherKnown {
                        name: "p".to_string(),
                        raw: raw.to_string(),
                    }
                }
            } else {
                AssTag::Opaque(raw.to_string())
            }
        }
        b'q' | b'Q' => rest
            .parse::<u8>()
            .ok()
            .map(AssTag::WrapStyle)
            .unwrap_or_else(|| AssTag::Opaque(raw.to_string())),
        b'a' | b'A' => legacy_alignment_to_numpad(rest)
            .map(AssTag::Alignment)
            .unwrap_or_else(|| AssTag::Opaque(raw.to_string())),
        _ => AssTag::Opaque(raw.to_string()),
    }
}

/// Convert legacy SSA `\aN` alignment bitmask to ASS numpad `\an1..9`.
fn legacy_alignment_to_numpad(s: &str) -> Option<u8> {
    let v: u8 = s.parse().ok()?;
    let mapped = match v {
        1 => 1,
        2 => 2,
        3 => 3,
        5 => 7,
        6 => 8,
        7 => 9,
        9 => 4,
        10 => 5,
        11 => 6,
        _ => return None,
    };
    Some(mapped)
}

/// Returns true for rectangular `\clip(x1,y1,x2,y2)` (4 pure numeric args),
/// false for vector drawing clips `\clip(m ...)` / `\clip(scale, m ...)`.
fn is_simple_rect_clip(body: &str) -> bool {
    let Some((_, rest)) = body.split_once('(') else {
        return false;
    };
    let inner = rest.trim_end_matches(')').trim();
    let parts: Vec<&str> = inner.split(',').collect();
    parts.len() == 4 && parts.iter().all(|p| p.trim().parse::<f32>().is_ok())
}

/// Detect whether an event must be passed through untouched for safety.
pub fn detect_protection(effect: &str, segments: &[InlineSegment]) -> Option<ProtectionReason> {
    if !effect.trim().is_empty() {
        return Some(ProtectionReason::NonEmptyEffect);
    }

    for seg in segments {
        if let InlineSegment::OverrideBlock(tags) = seg {
            for tag in tags {
                match tag {
                    AssTag::Protected { name, .. } => match name.as_str() {
                        "t" => return Some(ProtectionReason::AnimationTag),
                        "k" | "K" | "kf" | "ko" | "kt" => {
                            return Some(ProtectionReason::KaraokeTag);
                        }
                        "p" => return Some(ProtectionReason::VectorDrawing),
                        "clip" | "iclip" => return Some(ProtectionReason::VectorClip),
                        "pos" | "move" | "org" => return Some(ProtectionReason::PositionedSign),
                        _ => return Some(ProtectionReason::OpaqueExtensionTag),
                    },
                    AssTag::Opaque(_) => return Some(ProtectionReason::OpaqueExtensionTag),
                    _ => {}
                }
            }
        }
    }

    None
}

/// Check if an override block text inside SRT looks like a valid residual ASS override block
/// (e.g. `{\an8}`, `{\i1}`, `{\b0}`, `{\c&H00FFFF&}`) vs literal braces like `{sighs}` or `{music}`.
pub fn is_likely_residual_ass_block(inner: &str) -> bool {
    let t = inner.trim();
    if !t.starts_with('\\') {
        return false;
    }
    let tags = parse_override_block(t);
    !tags.is_empty()
        && tags
            .iter()
            .any(|tag| !matches!(tag, AssTag::Opaque(_) | AssTag::Comment(_)))
}
