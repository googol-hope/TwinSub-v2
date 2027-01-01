use crate::diagnostics::{Diagnostic, DiagnosticCode, DiagnosticScope};
use crate::encoding::DecodedText;
use crate::model::ast::{
    AssDocument, AssEvent, AssSection, AssSectionItem, AssSectionKind, AssStyleDef, AssTag,
    BoldValue, ColorChannel, EventKind, InlineSegment, PlayResInfo, RawLine,
    STANDARD_EVENTS_FORMAT, STANDARD_V4PLUS_STYLES_FORMAT, SourceFormat,
};
use crate::model::time::{Centiseconds, TimeRange, format_ass_time, parse_srt_time_ms};
use crate::parser::ass_tags::{detect_protection, is_likely_residual_ass_block, parse_override_block};

pub fn parse_srt_or_vtt_document(decoded: DecodedText, is_vtt_hint: bool) -> AssDocument {
    let mut diagnostics = decoded.diagnostics;
    let raw_lines: Vec<&str> = split_lines(&decoded.text);

    let is_vtt = is_vtt_hint
        || raw_lines
            .first()
            .is_some_and(|l| l.trim().to_ascii_uppercase().starts_with("WEBVTT"));

    let mut events = Vec::new();
    let mut next_event_id = 1usize;
    let mut i = 0usize;

    // Skip WEBVTT header block.
    if is_vtt && !raw_lines.is_empty() && raw_lines[0].trim().to_ascii_uppercase().starts_with("WEBVTT") {
        i += 1;
        while i < raw_lines.len() && !raw_lines[i].trim().is_empty() {
            i += 1;
        }
    }

    while i < raw_lines.len() {
        // Skip blank lines.
        if raw_lines[i].trim().is_empty() {
            i += 1;
            continue;
        }

        // Skip WebVTT metadata blocks (NOTE, STYLE, REGION).
        if is_vtt {
            let upper = raw_lines[i].trim().to_ascii_uppercase();
            if upper.starts_with("NOTE") || upper == "STYLE" || upper == "REGION" {
                i += 1;
                while i < raw_lines.len() && !raw_lines[i].trim().is_empty() {
                    i += 1;
                }
                continue;
            }
        }

        // Determine if current line is a cue index or directly a timing line.
        let timing_idx = if raw_lines[i].contains("-->") {
            i
        } else if i + 1 < raw_lines.len() && raw_lines[i + 1].contains("-->") {
            i + 1
        } else {
            diagnostics.push(Diagnostic::warning(
                DiagnosticCode::MalformedLineSkipped,
                DiagnosticScope::File,
                format!(
                    "Line {}: unrecognized SRT/VTT line skipped: '{}'.",
                    i + 1,
                    truncate_preview(raw_lines[i].trim(), 60)
                ),
            ));
            i += 1;
            continue;
        };

        let Some((start_ms, end_ms, had_settings)) = parse_timing_line(raw_lines[timing_idx]) else {
            diagnostics.push(Diagnostic::warning(
                DiagnosticCode::MalformedLineSkipped,
                DiagnosticScope::File,
                format!(
                    "Line {}: malformed timestamp line skipped: '{}'.",
                    timing_idx + 1,
                    truncate_preview(raw_lines[timing_idx].trim(), 60)
                ),
            ));
            i = timing_idx + 1;
            continue;
        };

        if had_settings {
            diagnostics.push(Diagnostic::info(
                DiagnosticCode::VttCueSettingsIgnored,
                DiagnosticScope::Event(next_event_id),
                "Trailing cue positioning/settings ignored on timing line.",
            ));
        }

        let start_cs = Centiseconds::from_ms_rounded(start_ms);
        let end_cs = Centiseconds::from_ms_rounded(end_ms);
        if end_cs <= start_cs {
            diagnostics.push(Diagnostic::warning(
                DiagnosticCode::TimeCollapsed,
                DiagnosticScope::Event(next_event_id),
                format!(
                    "Rounded cue duration collapsed to <= 0 ({} -> {}).",
                    format_ass_time(start_cs),
                    format_ass_time(end_cs)
                ),
            ));
        }

        // Collect cue text lines until next blank line (or next cue timing line if blank line missing).
        let mut text_lines = Vec::new();
        let mut j = timing_idx + 1;
        while j < raw_lines.len() && !raw_lines[j].trim().is_empty() {
            // Handle missing blank line between cues.
            if j > timing_idx + 1 && raw_lines[j].contains("-->") {
                break;
            }
            text_lines.push(raw_lines[j]);
            j += 1;
        }
        i = j;

        let joined_raw = text_lines.join("\\N");
        let (segments, mut text_diags) = parse_srt_cue_text(&text_lines, next_event_id);
        diagnostics.append(&mut text_diags);

        let protection = detect_protection("", &segments);
        let start_str = format_ass_time(start_cs);
        let end_str = format_ass_time(end_cs);
        let raw_ass_text = serialize_segments_simple(&segments);
        let raw_dialogue = format!(
            "Dialogue: 0,{},{},Default,,0,0,0,,{}",
            start_str, end_str, raw_ass_text
        );

        let event = AssEvent {
            id: next_event_id,
            raw_line: Some(RawLine {
                line_number: timing_idx + 1,
                raw: raw_dialogue,
            }),
            kind: EventKind::Dialogue,
            layer: 0,
            time: TimeRange {
                start: start_cs,
                end: end_cs,
                raw_start: Some(start_str),
                raw_end: Some(end_str),
            },
            style_name: "Default".to_string(),
            name: String::new(),
            margin_l: 0,
            margin_r: 0,
            margin_v: 0,
            effect: String::new(),
            raw_text: joined_raw,
            segments,
            protection,
        };
        events.push(event);
        next_event_id += 1;
    }

    let default_style = AssStyleDef::default_style("Default");
    let event_items: Vec<AssSectionItem> = (0..events.len()).map(AssSectionItem::Event).collect();

    let sections = vec![
        AssSection {
            header: "[Script Info]".to_string(),
            kind: AssSectionKind::ScriptInfo,
            items: vec![
                AssSectionItem::Raw(RawLine {
                    line_number: 1,
                    raw: "Title: Converted by TwinSub v2".to_string(),
                }),
                AssSectionItem::Raw(RawLine {
                    line_number: 2,
                    raw: "ScriptType: v4.00+".to_string(),
                }),
                AssSectionItem::Raw(RawLine {
                    line_number: 3,
                    raw: "WrapStyle: 0".to_string(),
                }),
                AssSectionItem::Raw(RawLine {
                    line_number: 4,
                    raw: "ScaledBorderAndShadow: yes".to_string(),
                }),
                AssSectionItem::Raw(RawLine {
                    line_number: 5,
                    raw: "PlayResX: 1920".to_string(),
                }),
                AssSectionItem::Raw(RawLine {
                    line_number: 6,
                    raw: "PlayResY: 1080".to_string(),
                }),
            ],
        },
        AssSection {
            header: "[V4+ Styles]".to_string(),
            kind: AssSectionKind::V4PlusStyles,
            items: vec![
                AssSectionItem::Raw(RawLine {
                    line_number: 7,
                    raw: STANDARD_V4PLUS_STYLES_FORMAT.to_string(),
                }),
                AssSectionItem::Style(0),
            ],
        },
        AssSection {
            header: "[Events]".to_string(),
            kind: AssSectionKind::Events,
            items: std::iter::once(AssSectionItem::Raw(RawLine {
                line_number: 8,
                raw: STANDARD_EVENTS_FORMAT.to_string(),
            }))
            .chain(event_items)
            .collect(),
        },
    ];

    AssDocument {
        source_format: if is_vtt {
            SourceFormat::WebVtt
        } else {
            SourceFormat::Srt
        },
        encoding_detected: decoded.encoding_name,
        had_bom: decoded.had_bom,
        line_ending: decoded.line_ending,
        play_res: PlayResInfo::from_raw(Some(1920), Some(1080)),
        has_play_res_x_line: true,
        has_play_res_y_line: true,
        is_legacy_v4: false,
        scaled_border_and_shadow: Some("yes".to_string()),
        preamble: Vec::new(),
        sections,
        styles: vec![default_style],
        events,
        events_format: vec![
            "layer", "start", "end", "style", "name", "marginl", "marginr", "marginv", "effect",
            "text",
        ]
        .into_iter()
        .map(String::from)
        .collect(),
        styles_format: vec![
            "name",
            "fontname",
            "fontsize",
            "primarycolour",
            "secondarycolour",
            "outlinecolour",
            "backcolour",
            "bold",
            "italic",
            "underline",
            "strikeout",
            "scalex",
            "scaley",
            "spacing",
            "angle",
            "borderstyle",
            "outline",
            "shadow",
            "alignment",
            "marginl",
            "marginr",
            "marginv",
            "encoding",
        ]
        .into_iter()
        .map(String::from)
        .collect(),
        diagnostics,
    }
}

fn split_lines(text: &str) -> Vec<&str> {
    if text.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut start = 0usize;
    let bytes = text.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'\r' {
            out.push(&text[start..i]);
            if i + 1 < bytes.len() && bytes[i + 1] == b'\n' {
                i += 2;
            } else {
                i += 1;
            }
            start = i;
        } else if bytes[i] == b'\n' {
            out.push(&text[start..i]);
            i += 1;
            start = i;
        } else {
            i += 1;
        }
    }
    if start < bytes.len() {
        out.push(&text[start..]);
    }
    out
}

fn parse_timing_line(line: &str) -> Option<(u64, u64, bool)> {
    let (left, right) = line.split_once("-->")?;
    let start_ms = parse_srt_time_ms(left.trim())?;
    let right_trimmed = right.trim();
    let mut tokens = right_trimmed.split_whitespace();
    let end_token = tokens.next()?;
    let end_ms = parse_srt_time_ms(end_token)?;
    let had_settings = tokens.next().is_some();
    Some((start_ms, end_ms, had_settings))
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum HtmlTagKind {
    Bold,
    Italic,
    Underline,
    Strike,
    Font,
}

/// Tolerant SRT/VTT cue parser handling:
/// - `<b>`, `<i>`, `<u>`, `<s>`, `<font color="..." face="..." size="...">`
/// - Unclosed & cross-nested tags (`<b><i>text</b></i>`) repaired via stack
/// - Residual ASS override tags (`{\an8}`) vs literal braces (`{sighs}`)
/// - Literal `\N` converted to `HardBreak`
fn parse_srt_cue_text(lines: &[&str], event_id: usize) -> (Vec<InlineSegment>, Vec<Diagnostic>) {
    let mut segments = Vec::new();
    let mut diagnostics = Vec::new();
    let mut tag_stack: Vec<HtmlTagKind> = Vec::new();
    let mut html_repaired = false;
    let mut literal_brace_warned = false;
    let mut residual_ass_warned = false;

    for (line_idx, line) in lines.iter().enumerate() {
        if line_idx > 0 {
            segments.push(InlineSegment::HardBreak);
        }
        let mut buf = String::new();
        let bytes = line.as_bytes();
        let mut i = 0;

        while i < bytes.len() {
            match bytes[i] {
                b'{' => {
                    if let Some(rel_close) = line[i + 1..].find('}') {
                        let close = i + 1 + rel_close;
                        let inner = &line[i + 1..close];
                        if is_likely_residual_ass_block(inner) {
                            if !buf.is_empty() {
                                segments.push(InlineSegment::Text(std::mem::take(&mut buf)));
                            }
                            let tags = parse_override_block(inner);
                            segments.push(InlineSegment::OverrideBlock(tags));
                            if !residual_ass_warned {
                                diagnostics.push(Diagnostic::info(
                                    DiagnosticCode::ResidualAssTagPreserved,
                                    DiagnosticScope::Event(event_id),
                                    format!("Residual ASS override block '{{{inner}}}' preserved."),
                                ));
                                residual_ass_warned = true;
                            }
                            i = close + 1;
                            continue;
                        } else {
                            // Literal braces (e.g. "{sighs}") kept as text.
                            buf.push_str(&line[i..=close]);
                            if !literal_brace_warned {
                                diagnostics.push(Diagnostic::info(
                                    DiagnosticCode::LiteralBracesPreserved,
                                    DiagnosticScope::Event(event_id),
                                    format!("Literal braces '{{{inner}}}' preserved as text."),
                                ));
                                literal_brace_warned = true;
                            }
                            i = close + 1;
                            continue;
                        }
                    } else {
                        buf.push('{');
                        i += 1;
                    }
                }
                b'<' => {
                    if let Some(rel_close) = line[i + 1..].find('>') {
                        let close = i + 1 + rel_close;
                        let tag_inner = line[i + 1..close].trim();
                        if let Some(override_tags) =
                            handle_html_tag(tag_inner, &mut tag_stack, &mut html_repaired)
                        {
                            if !buf.is_empty() {
                                segments.push(InlineSegment::Text(std::mem::take(&mut buf)));
                            }
                            if !override_tags.is_empty() {
                                segments.push(InlineSegment::OverrideBlock(override_tags));
                            }
                            i = close + 1;
                            continue;
                        }
                    }
                    buf.push('<');
                    i += 1;
                }
                b'\\' if i + 1 < bytes.len() && bytes[i + 1] == b'N' => {
                    if !buf.is_empty() {
                        segments.push(InlineSegment::Text(std::mem::take(&mut buf)));
                    }
                    segments.push(InlineSegment::HardBreak);
                    i += 2;
                }
                _ => {
                    let ch = line[i..].chars().next().unwrap();
                    buf.push(ch);
                    i += ch.len_utf8();
                }
            }
        }

        if !buf.is_empty() {
            segments.push(InlineSegment::Text(buf));
        }
    }

    // Auto-close any unclosed HTML tags at cue end.
    if !tag_stack.is_empty() {
        html_repaired = true;
        let mut close_tags = Vec::new();
        while let Some(kind) = tag_stack.pop() {
            close_tags.push(closing_ass_tag(&kind));
        }
        segments.push(InlineSegment::OverrideBlock(close_tags));
    }

    if html_repaired {
        diagnostics.push(Diagnostic::warning(
            DiagnosticCode::HtmlTagRepaired,
            DiagnosticScope::Event(event_id),
            "Unclosed or cross-nested HTML tags in SRT/VTT cue were automatically repaired.",
        ));
    }

    (segments, diagnostics)
}

fn handle_html_tag(
    tag_inner: &str,
    stack: &mut Vec<HtmlTagKind>,
    repaired: &mut bool,
) -> Option<Vec<AssTag>> {
    let lower = tag_inner.to_ascii_lowercase();
    if let Some(rest) = lower.strip_prefix('/') {
        let name = rest.trim();
        let target = match name {
            "b" => HtmlTagKind::Bold,
            "i" => HtmlTagKind::Italic,
            "u" => HtmlTagKind::Underline,
            "s" => HtmlTagKind::Strike,
            "font" => HtmlTagKind::Font,
            _ => return None,
        };
        if let Some(pos) = stack.iter().rposition(|k| *k == target) {
            let mut tags = Vec::new();
            if pos + 1 < stack.len() {
                // Cross-nested close: close intervening tags cleanly and mark repaired.
                *repaired = true;
            }
            while stack.len() > pos {
                if let Some(popped) = stack.pop() {
                    tags.push(closing_ass_tag(&popped));
                }
            }
            return Some(tags);
        } else {
            // Stray closing tag without matching open.
            *repaired = true;
            return Some(Vec::new());
        }
    }

    match lower.as_str() {
        "b" => {
            stack.push(HtmlTagKind::Bold);
            Some(vec![AssTag::Bold(Some(BoldValue::Bool(true)))])
        }
        "i" => {
            stack.push(HtmlTagKind::Italic);
            Some(vec![AssTag::Italic(Some(true))])
        }
        "u" => {
            stack.push(HtmlTagKind::Underline);
            Some(vec![AssTag::Underline(Some(true))])
        }
        "s" => {
            stack.push(HtmlTagKind::Strike);
            Some(vec![AssTag::Strikeout(Some(true))])
        }
        _ if lower.starts_with("font ") || lower == "font" => {
            stack.push(HtmlTagKind::Font);
            let mut tags = Vec::new();
            if let Some(color_hex) = extract_html_attr(tag_inner, "color") {
                if let Ok(rgba) = crate::model::color::RgbaColor::from_hex_and_opacity(&color_hex, 1.0)
                {
                    tags.push(AssTag::Color {
                        channel: ColorChannel::Primary,
                        bgr: Some(rgba.to_bgr()),
                    });
                }
            }
            if let Some(face) = extract_html_attr(tag_inner, "face") {
                if !face.is_empty() {
                    tags.push(AssTag::FontName(Some(face)));
                }
            }
            if let Some(size_str) = extract_html_attr(tag_inner, "size") {
                if let Ok(sz) = size_str.parse::<f32>() {
                    if sz > 0.0 {
                        tags.push(AssTag::FontSize(Some(sz)));
                    }
                }
            }
            Some(tags)
        }
        _ => None,
    }
}

fn closing_ass_tag(kind: &HtmlTagKind) -> AssTag {
    match kind {
        HtmlTagKind::Bold => AssTag::Bold(Some(BoldValue::Bool(false))),
        HtmlTagKind::Italic => AssTag::Italic(Some(false)),
        HtmlTagKind::Underline => AssTag::Underline(Some(false)),
        HtmlTagKind::Strike => AssTag::Strikeout(Some(false)),
        HtmlTagKind::Font => AssTag::Reset(None),
    }
}

fn extract_html_attr(tag_inner: &str, attr_name: &str) -> Option<String> {
    let lower = tag_inner.to_ascii_lowercase();
    let needle = format!("{attr_name}=");
    let pos = lower.find(&needle)?;
    let val_start = pos + needle.len();
    let rest = tag_inner[val_start..].trim_start();
    if let Some(quoted) = rest.strip_prefix('"') {
        let end = quoted.find('"')?;
        Some(quoted[..end].trim().to_string())
    } else if let Some(quoted) = rest.strip_prefix('\'') {
        let end = quoted.find('\'')?;
        Some(quoted[..end].trim().to_string())
    } else {
        let end = rest
            .find(|c: char| c.is_ascii_whitespace())
            .unwrap_or(rest.len());
        Some(rest[..end].trim().to_string())
    }
}

fn serialize_segments_simple(segments: &[InlineSegment]) -> String {
    let mut out = String::new();
    for seg in segments {
        match seg {
            InlineSegment::Text(s) => out.push_str(s),
            InlineSegment::HardBreak => out.push_str("\\N"),
            InlineSegment::SoftBreak => out.push_str("\\n"),
            InlineSegment::HardSpace => out.push_str("\\h"),
            InlineSegment::OverrideBlock(tags) => {
                out.push('{');
                for t in tags {
                    out.push_str(&format_tag_raw(t));
                }
                out.push('}');
            }
        }
    }
    out
}

pub fn format_tag_raw(tag: &AssTag) -> String {
    match tag {
        AssTag::Bold(Some(bv)) => bv.to_ass_tag(),
        AssTag::Bold(None) => "\\b".to_string(),
        AssTag::Italic(Some(true)) => "\\i1".to_string(),
        AssTag::Italic(Some(false)) => "\\i0".to_string(),
        AssTag::Italic(None) => "\\i".to_string(),
        AssTag::Underline(Some(true)) => "\\u1".to_string(),
        AssTag::Underline(Some(false)) => "\\u0".to_string(),
        AssTag::Underline(None) => "\\u".to_string(),
        AssTag::Strikeout(Some(true)) => "\\s1".to_string(),
        AssTag::Strikeout(Some(false)) => "\\s0".to_string(),
        AssTag::Strikeout(None) => "\\s".to_string(),
        AssTag::FontName(Some(n)) => format!("\\fn{n}"),
        AssTag::FontName(None) => "\\fn".to_string(),
        AssTag::FontSize(Some(s)) => {
            format!("\\fs{}", crate::model::ast::format_ass_num(*s))
        }
        AssTag::FontSize(None) => "\\fs".to_string(),
        AssTag::FontSpacing(Some(s)) => {
            format!("\\fsp{}", crate::model::ast::format_ass_num(*s))
        }
        AssTag::FontSpacing(None) => "\\fsp".to_string(),
        AssTag::Color { channel, bgr } => {
            let prefix = match channel {
                ColorChannel::Primary => "\\c",
                ColorChannel::Secondary => "\\2c",
                ColorChannel::Outline => "\\3c",
                ColorChannel::Back => "\\4c",
            };
            match bgr {
                Some(c) => format!("{prefix}{}", crate::model::color::format_ass_inline_bgr(*c)),
                None => prefix.to_string(),
            }
        }
        AssTag::Alpha { channel, alpha } => {
            let prefix = match channel {
                crate::model::ast::AlphaChannel::All => "\\alpha",
                crate::model::ast::AlphaChannel::Primary => "\\1a",
                crate::model::ast::AlphaChannel::Secondary => "\\2a",
                crate::model::ast::AlphaChannel::Outline => "\\3a",
                crate::model::ast::AlphaChannel::Back => "\\4a",
            };
            match alpha {
                Some(a) => {
                    format!("{prefix}{}", crate::model::color::format_ass_inline_alpha(*a))
                }
                None => prefix.to_string(),
            }
        }
        AssTag::Border(Some(b)) => {
            format!("\\bord{}", crate::model::ast::format_ass_num(*b))
        }
        AssTag::Border(None) => "\\bord".to_string(),
        AssTag::Shadow(Some(s)) => {
            format!("\\shad{}", crate::model::ast::format_ass_num(*s))
        }
        AssTag::Shadow(None) => "\\shad".to_string(),
        AssTag::Alignment(an) => format!("\\an{an}"),
        AssTag::Reset(Some(name)) => format!("\\r{name}"),
        AssTag::Reset(None) => "\\r".to_string(),
        AssTag::Blur(b) => format!("\\blur{}", crate::model::ast::format_ass_num(*b)),
        AssTag::BorderEdge(b) => format!("\\be{}", crate::model::ast::format_ass_num(*b)),
        AssTag::ScaleX(v) => format!("\\fscx{}", crate::model::ast::format_ass_num(*v)),
        AssTag::ScaleY(v) => format!("\\fscy{}", crate::model::ast::format_ass_num(*v)),
        AssTag::RotateZ(v) => format!("\\frz{}", crate::model::ast::format_ass_num(*v)),
        AssTag::Fade(raw) => raw.clone(),
        AssTag::WrapStyle(q) => format!("\\q{q}"),
        AssTag::Comment(c) => c.clone(),
        AssTag::Protected { raw, .. } => raw.clone(),
        AssTag::Opaque(raw) => raw.clone(),
        AssTag::OtherKnown { raw, .. } => raw.clone(),
    }
}

fn truncate_preview(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(max_chars).collect();
        out.push_str("...");
        out
    }
}
