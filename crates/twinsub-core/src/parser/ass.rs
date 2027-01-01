use std::collections::HashSet;

use crate::diagnostics::{Diagnostic, DiagnosticCode, DiagnosticScope};
use crate::encoding::DecodedText;
use crate::model::ast::{
    AssDocument, AssEvent, AssSection, AssSectionItem, AssSectionKind, AssStyleDef, EventKind,
    PlayResInfo, RawLine, SourceFormat,
};
use crate::model::color::parse_ass_style_color;
use crate::model::time::{Centiseconds, TimeRange, parse_ass_time};
use crate::parser::ass_tags::{detect_protection, parse_ass_text};

const DEFAULT_V4PLUS_STYLE_FORMAT: &[&str] = &[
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
];

const DEFAULT_V4_STYLE_FORMAT: &[&str] = &[
    "name",
    "fontname",
    "fontsize",
    "primarycolour",
    "secondarycolour",
    "tertiarycolour",
    "backcolour",
    "bold",
    "italic",
    "borderstyle",
    "outline",
    "shadow",
    "alignment",
    "marginl",
    "marginr",
    "marginv",
    "alphalevel",
    "encoding",
];

const DEFAULT_EVENT_FORMAT: &[&str] = &[
    "layer", "start", "end", "style", "name", "marginl", "marginr", "marginv", "effect", "text",
];

pub fn parse_ass_document(decoded: DecodedText) -> AssDocument {
    let mut diagnostics = decoded.diagnostics;
    let mut preamble = Vec::new();
    let mut sections: Vec<AssSection> = Vec::new();
    let mut styles: Vec<AssStyleDef> = Vec::new();
    let mut events: Vec<AssEvent> = Vec::new();

    let mut styles_format: Vec<String> = DEFAULT_V4PLUS_STYLE_FORMAT
        .iter()
        .map(|s| s.to_string())
        .collect();
    let mut events_format: Vec<String> = DEFAULT_EVENT_FORMAT
        .iter()
        .map(|s| s.to_string())
        .collect();

    let mut raw_play_res_x: Option<u32> = None;
    let mut raw_play_res_y: Option<u32> = None;
    let mut has_play_res_x_line = false;
    let mut has_play_res_y_line = false;
    let mut scaled_border_and_shadow: Option<String> = None;
    let mut is_legacy_v4 = false;
    let mut seen_style_names: HashSet<String> = HashSet::new();
    let mut next_event_id = 1usize;

    let lines = split_lines_preserve_raw(&decoded.text);
    for (idx, raw_str) in lines.into_iter().enumerate() {
        let line_number = idx + 1;
        let raw_line = RawLine {
            line_number,
            raw: raw_str.to_string(),
        };
        let trimmed = raw_str.trim();

        // Check for section header `[...]`.
        if trimmed.starts_with('[') && trimmed.ends_with(']') && trimmed.len() >= 3 {
            let kind = classify_section(trimmed);
            if matches!(kind, AssSectionKind::V4Styles) {
                is_legacy_v4 = true;
                styles_format = DEFAULT_V4_STYLE_FORMAT
                    .iter()
                    .map(|s| s.to_string())
                    .collect();
                diagnostics.push(Diagnostic::warning(
                    DiagnosticCode::LegacyV4Styles,
                    DiagnosticScope::File,
                    "Legacy [V4 Styles] section detected; mapped columns to V4+ for analysis.",
                ));
            }
            sections.push(AssSection {
                header: raw_str.to_string(),
                kind,
                items: Vec::new(),
            });
            continue;
        }

        let Some(section) = sections.last_mut() else {
            preamble.push(raw_line);
            continue;
        };

        match &section.kind {
            AssSectionKind::ScriptInfo => {
                if let Some((key, val)) = trimmed.split_once(':') {
                    let k = key.trim().to_ascii_lowercase();
                    let v = val.trim();
                    match k.as_str() {
                        "playresx" => {
                            has_play_res_x_line = true;
                            raw_play_res_x = v.parse::<u32>().ok().filter(|&n| n > 0);
                        }
                        "playresy" => {
                            has_play_res_y_line = true;
                            raw_play_res_y = v.parse::<u32>().ok().filter(|&n| n > 0);
                        }
                        "scaledborderandshadow" => {
                            scaled_border_and_shadow = Some(v.to_string());
                        }
                        _ => {}
                    }
                }
                section.items.push(AssSectionItem::Raw(raw_line));
            }
            AssSectionKind::V4PlusStyles | AssSectionKind::V4Styles => {
                let is_v4 = matches!(section.kind, AssSectionKind::V4Styles);
                if let Some(rest) = strip_prefix_ci(trimmed, "Format:") {
                    let parsed_cols: Vec<String> = rest
                        .split(',')
                        .map(|c| c.trim().to_ascii_lowercase())
                        .filter(|c| !c.is_empty())
                        .collect();
                    if !parsed_cols.is_empty() {
                        styles_format = parsed_cols;
                    }
                    section.items.push(AssSectionItem::Raw(raw_line));
                } else if let Some(rest) = strip_prefix_ci(trimmed, "Style:") {
                    let style = parse_style_line(rest, &styles_format, is_v4, raw_line.clone());
                    if !seen_style_names.insert(style.name.clone()) {
                        diagnostics.push(Diagnostic::warning(
                            DiagnosticCode::DuplicateStyleName,
                            DiagnosticScope::Style(style.name.clone()),
                            format!(
                                "Duplicate style definition '{}' at line {}; effective lookup uses last definition (libass behavior).",
                                style.name, line_number
                            ),
                        ));
                    }
                    let style_idx = styles.len();
                    styles.push(style);
                    section.items.push(AssSectionItem::Style(style_idx));
                } else {
                    section.items.push(AssSectionItem::Raw(raw_line));
                }
            }
            AssSectionKind::Events => {
                if let Some(rest) = strip_prefix_ci(trimmed, "Format:") {
                    let parsed_cols: Vec<String> = rest
                        .split(',')
                        .map(|c| c.trim().to_ascii_lowercase())
                        .filter(|c| !c.is_empty())
                        .collect();
                    if !parsed_cols.is_empty() {
                        events_format = parsed_cols;
                    }
                    section.items.push(AssSectionItem::Raw(raw_line));
                } else if let Some(rest) = strip_prefix_ci(trimmed, "Dialogue:") {
                    match parse_event_line(
                        rest,
                        EventKind::Dialogue,
                        &events_format,
                        next_event_id,
                        raw_line.clone(),
                    ) {
                        Ok((ev, mut ev_diags)) => {
                            next_event_id += 1;
                            diagnostics.append(&mut ev_diags);
                            let ev_idx = events.len();
                            events.push(ev);
                            section.items.push(AssSectionItem::Event(ev_idx));
                        }
                        Err(msg) => {
                            diagnostics.push(Diagnostic::warning(
                                DiagnosticCode::MalformedLineSkipped,
                                DiagnosticScope::File,
                                format!("Line {line_number}: {msg}; preserved verbatim."),
                            ));
                            section.items.push(AssSectionItem::Raw(raw_line));
                        }
                    }
                } else if let Some(rest) = strip_prefix_ci(trimmed, "Comment:") {
                    match parse_event_line(
                        rest,
                        EventKind::Comment,
                        &events_format,
                        next_event_id,
                        raw_line.clone(),
                    ) {
                        Ok((ev, _ev_diags)) => {
                            next_event_id += 1;
                            let ev_idx = events.len();
                            events.push(ev);
                            section.items.push(AssSectionItem::Event(ev_idx));
                        }
                        Err(_) => {
                            section.items.push(AssSectionItem::Raw(raw_line));
                        }
                    }
                } else {
                    section.items.push(AssSectionItem::Raw(raw_line));
                }
            }
            AssSectionKind::Other(_) => {
                section.items.push(AssSectionItem::Raw(raw_line));
            }
        }
    }

    let play_res = PlayResInfo::from_raw(raw_play_res_x, raw_play_res_y);
    if play_res.was_inferred {
        diagnostics.push(Diagnostic::info(
            DiagnosticCode::PlayResInferred,
            DiagnosticScope::File,
            format!(
                "PlayRes missing (raw: {:?}x{:?}); inferred {}x{} using libass 0.17.5+ fallback rules.",
                play_res.raw_x, play_res.raw_y, play_res.effective_x, play_res.effective_y
            ),
        ));
    }

    AssDocument {
        source_format: if is_legacy_v4 {
            SourceFormat::Ssa
        } else {
            SourceFormat::Ass
        },
        encoding_detected: decoded.encoding_name,
        had_bom: decoded.had_bom,
        line_ending: decoded.line_ending,
        play_res,
        has_play_res_x_line,
        has_play_res_y_line,
        is_legacy_v4,
        scaled_border_and_shadow,
        preamble,
        sections,
        styles,
        events,
        events_format,
        styles_format,
        diagnostics,
    }
}

fn split_lines_preserve_raw(text: &str) -> Vec<&str> {
    if text.is_empty() {
        return Vec::new();
    }
    let mut lines = Vec::new();
    let mut start = 0usize;
    let bytes = text.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'\r' {
            lines.push(&text[start..i]);
            if i + 1 < bytes.len() && bytes[i + 1] == b'\n' {
                i += 2;
            } else {
                i += 1;
            }
            start = i;
        } else if bytes[i] == b'\n' {
            lines.push(&text[start..i]);
            i += 1;
            start = i;
        } else {
            i += 1;
        }
    }
    if start < bytes.len() {
        lines.push(&text[start..]);
    }
    lines
}

fn classify_section(trimmed: &str) -> AssSectionKind {
    let inner = trimmed[1..trimmed.len() - 1].trim().to_ascii_lowercase();
    match inner.as_str() {
        "script info" => AssSectionKind::ScriptInfo,
        "v4+ styles" => AssSectionKind::V4PlusStyles,
        "v4 styles" => AssSectionKind::V4Styles,
        "events" => AssSectionKind::Events,
        other => AssSectionKind::Other(other.to_string()),
    }
}

fn strip_prefix_ci<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    if s.get(..prefix.len())
        .is_some_and(|head| head.eq_ignore_ascii_case(prefix))
    {
        Some(&s[prefix.len()..])
    } else {
        None
    }
}

fn parse_style_line(
    rest: &str,
    format: &[String],
    is_legacy_v4: bool,
    raw_line: RawLine,
) -> AssStyleDef {
    let cols: Vec<&str> = rest.split(',').collect();
    let mut style = AssStyleDef::default_style("Default");
    style.raw_line = Some(raw_line);

    for (idx, field_name) in format.iter().enumerate() {
        let Some(raw_val) = cols.get(idx) else {
            continue;
        };
        let val = raw_val.trim();
        match field_name.as_str() {
            "name" => style.name = val.to_string(),
            "fontname" => style.fontname = val.to_string(),
            "fontsize" => {
                if let Ok(v) = val.parse::<f32>() {
                    style.fontsize = v;
                }
            }
            "primarycolour" => {
                if let Some(c) = parse_ass_style_color(val) {
                    style.primary_colour = c;
                }
            }
            "secondarycolour" => {
                if let Some(c) = parse_ass_style_color(val) {
                    style.secondary_colour = c;
                }
            }
            "outlinecolour" | "tertiarycolour" => {
                if let Some(c) = parse_ass_style_color(val) {
                    style.outline_colour = c;
                }
            }
            "backcolour" => {
                if let Some(c) = parse_ass_style_color(val) {
                    style.back_colour = c;
                }
            }
            "bold" => {
                if let Ok(v) = val.parse::<i32>() {
                    style.bold = v;
                }
            }
            "italic" => {
                if let Ok(v) = val.parse::<i32>() {
                    style.italic = v;
                }
            }
            "underline" => {
                if let Ok(v) = val.parse::<i32>() {
                    style.underline = v;
                }
            }
            "strikeout" => {
                if let Ok(v) = val.parse::<i32>() {
                    style.strike_out = v;
                }
            }
            "scalex" => {
                if let Ok(v) = val.parse::<f32>() {
                    style.scale_x = v;
                }
            }
            "scaley" => {
                if let Ok(v) = val.parse::<f32>() {
                    style.scale_y = v;
                }
            }
            "spacing" => {
                if let Ok(v) = val.parse::<f32>() {
                    style.spacing = v;
                }
            }
            "angle" => {
                if let Ok(v) = val.parse::<f32>() {
                    style.angle = v;
                }
            }
            "borderstyle" => {
                if let Ok(v) = val.parse::<i32>() {
                    style.border_style = v;
                }
            }
            "outline" => {
                if let Ok(v) = val.parse::<f32>() {
                    style.outline = v;
                }
            }
            "shadow" => {
                if let Ok(v) = val.parse::<f32>() {
                    style.shadow = v;
                }
            }
            "alignment" => {
                if let Ok(v) = val.parse::<u8>() {
                    style.alignment = if is_legacy_v4 {
                        match v {
                            1 => 1,
                            2 => 2,
                            3 => 3,
                            5 => 7,
                            6 => 8,
                            7 => 9,
                            9 => 4,
                            10 => 5,
                            11 => 6,
                            other => other,
                        }
                    } else {
                        v
                    };
                }
            }
            "marginl" => {
                if let Ok(v) = val.parse::<i32>() {
                    style.margin_l = v;
                }
            }
            "marginr" => {
                if let Ok(v) = val.parse::<i32>() {
                    style.margin_r = v;
                }
            }
            "marginv" => {
                if let Ok(v) = val.parse::<i32>() {
                    style.margin_v = v;
                }
            }
            "encoding" => {
                if let Ok(v) = val.parse::<i32>() {
                    style.encoding = v;
                }
            }
            _ => {}
        }
    }

    style
}

fn parse_event_line(
    rest: &str,
    kind: EventKind,
    format: &[String],
    event_id: usize,
    raw_line: RawLine,
) -> Result<(AssEvent, Vec<Diagnostic>), String> {
    let rest = rest.trim_start();
    let expected = format.len();
    if expected == 0 {
        return Err("Empty Events Format definition".to_string());
    }

    let mut cols: Vec<&str> = rest.splitn(expected, ',').collect();
    if cols.len() < expected {
        // Tolerate missing trailing empty columns only if we have start/end/style.
        if cols.len() < 4 {
            return Err(format!(
                "Malformed event line: expected {expected} columns, found {}",
                cols.len()
            ));
        }
        while cols.len() < expected {
            cols.push("");
        }
    }

    let mut layer = 0i32;
    let mut raw_start_str = String::new();
    let mut raw_end_str = String::new();
    let mut start_cs = Centiseconds(0);
    let mut end_cs = Centiseconds(0);
    let mut style_name = String::new();
    let mut name = String::new();
    let mut margin_l = 0i32;
    let mut margin_r = 0i32;
    let mut margin_v = 0i32;
    let mut effect = String::new();
    let mut raw_text = String::new();

    for (idx, field_name) in format.iter().enumerate() {
        let val = cols.get(idx).copied().unwrap_or("");
        match field_name.as_str() {
            "layer" | "marked" => {
                layer = val.trim().parse::<i32>().unwrap_or(0);
            }
            "start" => {
                raw_start_str = val.trim().to_string();
                start_cs = parse_ass_time(val).ok_or_else(|| {
                    format!("Invalid event start timestamp: '{}'", val.trim())
                })?;
            }
            "end" => {
                raw_end_str = val.trim().to_string();
                end_cs = parse_ass_time(val).ok_or_else(|| {
                    format!("Invalid event end timestamp: '{}'", val.trim())
                })?;
            }
            "style" => style_name = val.trim().to_string(),
            "name" => name = val.trim().to_string(),
            "marginl" => margin_l = val.trim().parse::<i32>().unwrap_or(0),
            "marginr" => margin_r = val.trim().parse::<i32>().unwrap_or(0),
            "marginv" => margin_v = val.trim().parse::<i32>().unwrap_or(0),
            "effect" => effect = val.trim().to_string(),
            "text" => raw_text = val.to_string(),
            _ => {}
        }
    }

    let (segments, diagnostics) = parse_ass_text(&raw_text, event_id);
    let protection = if kind == EventKind::Dialogue {
        detect_protection(&effect, &segments)
    } else {
        None
    };

    let event = AssEvent {
        id: event_id,
        raw_line: Some(raw_line),
        kind,
        layer,
        time: TimeRange {
            start: start_cs,
            end: end_cs,
            raw_start: Some(raw_start_str),
            raw_end: Some(raw_end_str),
        },
        style_name,
        name,
        margin_l,
        margin_r,
        margin_v,
        effect,
        raw_text,
        segments,
        protection,
    };

    Ok((event, diagnostics))
}
