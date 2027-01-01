pub mod micro_ass;

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::analyzer::lang::{classify_event_lines, line_visible_text, split_segments_into_lines};
use crate::diagnostics::{Diagnostic, DiagnosticCode, DiagnosticScope};
use crate::model::ast::{
    AssDocument, AssEvent, AssSectionKind, AssStyleDef, AssTag, BoldValue, EventKind,
    InlineSegment, format_ass_num,
};
use crate::model::color::RgbaColor;
use crate::model::ir::{BilingualTopology, LanguageTag, SubtitleDocument};
use crate::model::preset::{LanguageStyle, OutputMode, PresetV2};

pub const STYLE_BASE: &str = "TwinSub_Base";
pub const STYLE_ZH: &str = "TwinSub_ZH";
pub const STYLE_EN: &str = "TwinSub_EN";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TransformMode {
    #[default]
    Normal,
    Force,
}

#[derive(Debug, Clone, Default)]
pub struct ConvertOptions {
    pub mode: TransformMode,
    /// `None` uses automatically recommended dialogue styles.
    pub selected_styles: Option<Vec<String>>,
    /// Event IDs explicitly excluded by user (passed through verbatim).
    pub excluded_events: HashSet<usize>,
    /// Per-event override of `chinese_first` (also resolves `NeedsConfirmation` order).
    pub order_overrides: HashMap<usize, bool>,
    /// Whether same-file/merged dual-event pairs should be merged into a single Dialogue line.
    /// Defaults to `false` (preserve dual-event structure with zero timeline edits).
    pub merge_dual_events: bool,
    /// Optional override for output mode (`InlineSingleEvent` vs `DualStyleEvents`).
    pub output_mode_override: Option<OutputMode>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConvertStats {
    pub total_events: usize,
    pub transformed_events: usize,
    pub passthrough_events: usize,
    pub protected_events: usize,
    pub paired_dual_events: usize,
    pub needs_confirmation_events: usize,
}

#[derive(Debug, Clone)]
pub struct ConvertResult {
    pub ass_text: String,
    pub diagnostics: Vec<Diagnostic>,
    pub stats: ConvertStats,
}

/// Build an `AssStyleDef` from a `LanguageStyle` and layout config.
pub(crate) fn build_ass_style(
    name: &str,
    lang: &LanguageStyle,
    preset: &PresetV2,
) -> AssStyleDef {
    let primary = RgbaColor::from_hex_and_opacity(&lang.color, lang.opacity)
        .unwrap_or_else(|_| RgbaColor::new(255, 255, 255, 255));
    let shadow_col = RgbaColor::from_hex_and_opacity(&lang.shadow_color, lang.shadow_opacity)
        .unwrap_or_else(|_| RgbaColor::new(0, 0, 0, 191));

    let (border_style, outline_col, outline_w) = if preset.layout.background_box.enabled {
        let box_col = RgbaColor::from_hex_and_opacity(
            &preset.layout.background_box.color,
            preset.layout.background_box.opacity,
        )
        .unwrap_or_else(|_| RgbaColor::new(0, 0, 0, 166));
        (3, box_col, preset.layout.background_box.padding.max(0.0))
    } else {
        let out_col = RgbaColor::from_hex_and_opacity(&lang.outline_color, lang.outline_opacity)
            .unwrap_or_else(|_| RgbaColor::new(0, 0, 0, 255));
        (1, out_col, lang.outline_width.max(0.0))
    };

    AssStyleDef {
        raw_line: None,
        name: name.to_string(),
        fontname: lang.font.clone(),
        fontsize: lang.size.max(1.0),
        primary_colour: primary,
        secondary_colour: primary,
        outline_colour: outline_col,
        back_colour: shadow_col,
        bold: if lang.bold { -1 } else { 0 },
        italic: if lang.italic { -1 } else { 0 },
        underline: 0,
        strike_out: 0,
        scale_x: 100.0,
        scale_y: 100.0,
        spacing: lang.spacing,
        angle: 0.0,
        border_style,
        outline: outline_w,
        shadow: lang.shadow_depth.max(0.0),
        alignment: preset.layout.alignment.clamp(1, 9),
        margin_l: preset.layout.margin_horizontal.round().max(0.0) as i32,
        margin_r: preset.layout.margin_horizontal.round().max(0.0) as i32,
        margin_v: preset.layout.margin_bottom.round().max(0.0) as i32,
        encoding: 1,
    }
}

/// Determine the generated TwinSub styles for the given scaled preset and output mode.
pub(crate) fn build_twinsub_styles(
    scaled: &PresetV2,
    output_mode: OutputMode,
) -> (Vec<AssStyleDef>, bool) {
    match output_mode {
        OutputMode::InlineSingleEvent => {
            let base_is_zh = scaled.layout.chinese_first;
            let base_lang = if base_is_zh {
                &scaled.chinese
            } else {
                &scaled.english
            };
            (vec![build_ass_style(STYLE_BASE, base_lang, scaled)], base_is_zh)
        }
        OutputMode::DualStyleEvents => (
            vec![
                build_ass_style(STYLE_ZH, &scaled.chinese, scaled),
                build_ass_style(STYLE_EN, &scaled.english, scaled),
            ],
            true,
        ),
    }
}

fn is_twinsub_style_name(name: &str) -> bool {
    matches!(name, STYLE_BASE | STYLE_ZH | STYLE_EN)
}

/// Check whether a style is a distinct italic/narration style (not the main dialogue style).
fn is_distinct_italic_style(
    doc: &AssDocument,
    style_name: &str,
    dominant_style: Option<&str>,
) -> bool {
    let Some(style) = doc.find_style(style_name) else {
        return false;
    };
    if !style.is_italic() {
        return false;
    }
    let lower = style_name.to_ascii_lowercase();
    let name_hints_italic = lower.contains("italic")
        || lower.contains("narrat")
        || lower.contains("thought")
        || lower.contains("voiceover")
        || lower.contains("flashback")
        || lower.contains("旁白")
        || lower.contains("斜体");
    if name_hints_italic {
        return true;
    }
    // Distinct from the dominant style and explicitly italic.
    dominant_style.is_some_and(|dom| !dom.eq_ignore_ascii_case(style_name))
}

fn find_dominant_style(doc: &AssDocument, selected: &HashSet<String>) -> Option<String> {
    let mut counts: HashMap<&str, usize> = HashMap::new();
    for ev in &doc.events {
        if ev.kind == EventKind::Dialogue && selected.contains(&ev.style_name) {
            *counts.entry(&ev.style_name).or_insert(0) += 1;
        }
    }
    counts
        .into_iter()
        .max_by_key(|&(_, c)| c)
        .map(|(s, _)| s.to_string())
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct RenderedEmphasisState {
    bold: BoldValue,
    italic: bool,
    underline: bool,
    strikeout: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct SourceEmphasisState {
    bold: BoldValue,
    italic: bool,
    underline: bool,
    strikeout: bool,
}

impl SourceEmphasisState {
    fn from_style(style: Option<&AssStyleDef>) -> Self {
        match style {
            Some(s) => Self {
                bold: BoldValue::Bool(s.is_bold()),
                italic: s.is_italic(),
                underline: s.is_underline(),
                strikeout: s.is_strikeout(),
            },
            None => Self {
                bold: BoldValue::Bool(false),
                italic: false,
                underline: false,
                strikeout: false,
            },
        }
    }
}

/// Compute minimal incremental override tags to switch from `base_lang` (already set by style)
/// to `target_lang` in `inline_single_event` mode.
fn diff_lang_tags(
    base_lang: &LanguageStyle,
    target_lang: &LanguageStyle,
    preset: &PresetV2,
) -> String {
    let mut tags = String::new();

    if !target_lang.font.eq_ignore_ascii_case(&base_lang.font) {
        tags.push_str(&format!("\\fn{}", target_lang.font));
    }
    if (target_lang.size - base_lang.size).abs() > 0.05 {
        tags.push_str(&format!("\\fs{}", format_ass_num(target_lang.size)));
    }
    if (target_lang.spacing - base_lang.spacing).abs() > 0.05 {
        tags.push_str(&format!("\\fsp{}", format_ass_num(target_lang.spacing)));
    }

    let base_pri = RgbaColor::from_hex_and_opacity(&base_lang.color, base_lang.opacity)
        .unwrap_or_else(|_| RgbaColor::new(255, 255, 255, 255));
    let tgt_pri = RgbaColor::from_hex_and_opacity(&target_lang.color, target_lang.opacity)
        .unwrap_or_else(|_| RgbaColor::new(255, 255, 255, 255));
    if tgt_pri.to_rgb() != base_pri.to_rgb() {
        tags.push_str(&format!("\\1c{}", tgt_pri.to_ass_inline_bgr()));
    }
    if tgt_pri.ass_alpha() != base_pri.ass_alpha() {
        tags.push_str(&format!("\\1a{}", tgt_pri.to_ass_inline_alpha()));
    }

    if !preset.layout.background_box.enabled {
        let base_out =
            RgbaColor::from_hex_and_opacity(&base_lang.outline_color, base_lang.outline_opacity)
                .unwrap_or_else(|_| RgbaColor::new(0, 0, 0, 255));
        let tgt_out =
            RgbaColor::from_hex_and_opacity(&target_lang.outline_color, target_lang.outline_opacity)
                .unwrap_or_else(|_| RgbaColor::new(0, 0, 0, 255));
        if tgt_out.to_rgb() != base_out.to_rgb() {
            tags.push_str(&format!("\\3c{}", tgt_out.to_ass_inline_bgr()));
        }
        if tgt_out.ass_alpha() != base_out.ass_alpha() {
            tags.push_str(&format!("\\3a{}", tgt_out.to_ass_inline_alpha()));
        }
        if (target_lang.outline_width - base_lang.outline_width).abs() > 0.05 {
            tags.push_str(&format!(
                "\\bord{}",
                format_ass_num(target_lang.outline_width.max(0.0))
            ));
        }
    }

    let base_shd =
        RgbaColor::from_hex_and_opacity(&base_lang.shadow_color, base_lang.shadow_opacity)
            .unwrap_or_else(|_| RgbaColor::new(0, 0, 0, 191));
    let tgt_shd =
        RgbaColor::from_hex_and_opacity(&target_lang.shadow_color, target_lang.shadow_opacity)
            .unwrap_or_else(|_| RgbaColor::new(0, 0, 0, 191));
    if tgt_shd.to_rgb() != base_shd.to_rgb() {
        tags.push_str(&format!("\\4c{}", tgt_shd.to_ass_inline_bgr()));
    }
    if tgt_shd.ass_alpha() != base_shd.ass_alpha() {
        tags.push_str(&format!("\\4a{}", tgt_shd.to_ass_inline_alpha()));
    }
    if (target_lang.shadow_depth - base_lang.shadow_depth).abs() > 0.05 {
        tags.push_str(&format!(
            "\\shad{}",
            format_ass_num(target_lang.shadow_depth.max(0.0))
        ));
    }

    tags
}

/// Transform a sequence of physical lines (belonging to one language side) while properly merging
/// bold/italic emphasis in Normal mode or stripping overrides in Force mode.
#[allow(clippy::too_many_arguments)]
fn render_language_lines(
    doc: &AssDocument,
    source_style_name: &str,
    phys_lines: &[&[InlineSegment]],
    mode: TransformMode,
    preset_lang: &LanguageStyle,
    base_lang_for_style: &LanguageStyle,
    preset: &PresetV2,
    distinct_italic_style: bool,
    emit_diff_from_base: bool,
    initial_rendered_state: &mut RenderedEmphasisState,
) -> String {
    let orig_style = doc.find_style(source_style_name);
    let orig_default = SourceEmphasisState::from_style(orig_style);

    // Preset baseline for this language block:
    // IMPORTANT (fixes v1 bug): main dialogue style's `Bold=-1` does NOT override `preset_lang.bold`.
    // Only distinct italic/narration styles or explicit inline deltas activate emphasis.
    let target_base_bold = BoldValue::Bool(preset_lang.bold);
    let target_base_italic = preset_lang.italic || (mode == TransformMode::Normal && distinct_italic_style);

    let mut out = String::new();

    // Build prefix tags for style delta + bold/italic baseline.
    let mut prefix = String::new();
    if emit_diff_from_base {
        prefix.push_str(&diff_lang_tags(base_lang_for_style, preset_lang, preset));
    }
    if initial_rendered_state.bold != target_base_bold {
        prefix.push_str(&target_base_bold.to_ass_tag());
        initial_rendered_state.bold = target_base_bold;
    }
    if initial_rendered_state.italic != target_base_italic {
        prefix.push_str(if target_base_italic { "\\i1" } else { "\\i0" });
        initial_rendered_state.italic = target_base_italic;
    }
    if initial_rendered_state.underline {
        prefix.push_str("\\u0");
        initial_rendered_state.underline = false;
    }
    if initial_rendered_state.strikeout {
        prefix.push_str("\\s0");
        initial_rendered_state.strikeout = false;
    }

    if !prefix.is_empty() {
        out.push('{');
        out.push_str(&prefix);
        out.push('}');
    }

    let mut active_style_default = orig_default;

    for (line_i, line_segs) in phys_lines.iter().enumerate() {
        if line_i > 0 {
            out.push_str("\\N");
        }
        for seg in *line_segs {
            match seg {
                InlineSegment::Text(s) => out.push_str(s),
                InlineSegment::HardSpace => out.push_str("\\h"),
                InlineSegment::HardBreak => out.push_str("\\N"),
                InlineSegment::SoftBreak => out.push_str("\\n"),
                InlineSegment::OverrideBlock(tags) => {
                    let mut emit = String::new();
                    for tag in tags {
                        match tag {
                            AssTag::Alignment(an) if mode == TransformMode::Normal => {
                                emit.push_str(&format!("\\an{an}"));
                            }
                            AssTag::Reset(target_style_opt) if mode == TransformMode::Normal => {
                                // Track `\r` and `\rStyleName` scoping back to preset baseline
                                // rather than wiping preset bold/italic with `\b0\i0`.
                                let new_style = match target_style_opt {
                                    Some(name) => doc.find_style(name),
                                    None => orig_style,
                                };
                                active_style_default = SourceEmphasisState::from_style(new_style);

                                let reset_italic = preset_lang.italic
                                    || target_style_opt.as_deref().is_some_and(|n| {
                                        is_distinct_italic_style(doc, n, Some(source_style_name))
                                    })
                                    || (target_style_opt.is_none() && distinct_italic_style);
                                let desired_bold = target_base_bold;
                                let desired_italic = reset_italic;

                                if initial_rendered_state.bold != desired_bold {
                                    emit.push_str(&desired_bold.to_ass_tag());
                                    initial_rendered_state.bold = desired_bold;
                                }
                                if initial_rendered_state.italic != desired_italic {
                                    emit.push_str(if desired_italic { "\\i1" } else { "\\i0" });
                                    initial_rendered_state.italic = desired_italic;
                                }
                                if initial_rendered_state.underline != active_style_default.underline
                                {
                                    emit.push_str(if active_style_default.underline {
                                        "\\u1"
                                    } else {
                                        "\\u0"
                                    });
                                    initial_rendered_state.underline =
                                        active_style_default.underline;
                                }
                                if initial_rendered_state.strikeout != active_style_default.strikeout
                                {
                                    emit.push_str(if active_style_default.strikeout {
                                        "\\s1"
                                    } else {
                                        "\\s0"
                                    });
                                    initial_rendered_state.strikeout =
                                        active_style_default.strikeout;
                                }
                            }
                            AssTag::Bold(bv_opt) if mode == TransformMode::Normal => {
                                let new_src_bold = bv_opt.unwrap_or(active_style_default.bold);
                                // Inline delta logic:
                                // - If turning ON (or explicit weight), emit it.
                                // - If returning to source style default (e.g. `\b0` closing `\b1`),
                                //   return to `target_base_bold` (NOT hardcoded `\b0`!).
                                let desired = if new_src_bold == active_style_default.bold {
                                    target_base_bold
                                } else {
                                    new_src_bold
                                };
                                if initial_rendered_state.bold != desired {
                                    emit.push_str(&desired.to_ass_tag());
                                    initial_rendered_state.bold = desired;
                                }
                            }
                            AssTag::Italic(it_opt) if mode == TransformMode::Normal => {
                                let new_src_italic = it_opt.unwrap_or(active_style_default.italic);
                                let desired = if new_src_italic == active_style_default.italic {
                                    target_base_italic
                                } else {
                                    new_src_italic
                                };
                                if initial_rendered_state.italic != desired {
                                    emit.push_str(if desired { "\\i1" } else { "\\i0" });
                                    initial_rendered_state.italic = desired;
                                }
                            }
                            AssTag::Underline(u_opt) if mode == TransformMode::Normal => {
                                let new_u = u_opt.unwrap_or(active_style_default.underline);
                                if initial_rendered_state.underline != new_u {
                                    emit.push_str(if new_u { "\\u1" } else { "\\u0" });
                                    initial_rendered_state.underline = new_u;
                                }
                            }
                            AssTag::Strikeout(s_opt) if mode == TransformMode::Normal => {
                                let new_s = s_opt.unwrap_or(active_style_default.strikeout);
                                if initial_rendered_state.strikeout != new_s {
                                    emit.push_str(if new_s { "\\s1" } else { "\\s0" });
                                    initial_rendered_state.strikeout = new_s;
                                }
                            }
                            _ => {
                                // Color/font/size/outline/shadow/etc. overridden by preset.
                            }
                        }
                    }
                    if !emit.is_empty() {
                        out.push('{');
                        out.push_str(&emit);
                        out.push('}');
                    }
                }
            }
        }
    }

    out
}

/// Transform a single event (or merged pair) into one or two output ASS `Dialogue:` lines.
#[allow(clippy::too_many_arguments)]
pub(crate) fn transform_single_event_lines(
    doc: &SubtitleDocument,
    event_idx: usize,
    scaled: &PresetV2,
    output_mode: OutputMode,
    base_is_zh: bool,
    dominant_style: Option<&str>,
    selected_styles: &HashSet<String>,
    options: &ConvertOptions,
    paired_partner: Option<&AssEvent>,
    skip_as_merged_partner: bool,
    stats: &mut ConvertStats,
) -> Vec<String> {
    if skip_as_merged_partner {
        return Vec::new();
    }

    let ev = &doc.ass.events[event_idx];
    let topo = &doc.event_topologies[event_idx];
    let raw_fallback = || {
        ev.raw_line
            .as_ref()
            .map(|r| r.raw.clone())
            .unwrap_or_else(|| ev.format_dialogue_line(&ev.style_name, ev.margin_v, &ev.raw_text))
    };

    if ev.kind == EventKind::Comment {
        stats.passthrough_events += 1;
        return vec![raw_fallback()];
    }
    if ev.protection.is_some() {
        stats.protected_events += 1;
        stats.passthrough_events += 1;
        return vec![raw_fallback()];
    }
    if !selected_styles.contains(&ev.style_name) || options.excluded_events.contains(&ev.id) {
        stats.passthrough_events += 1;
        return vec![raw_fallback()];
    }

    let base_lang = if base_is_zh {
        &scaled.chinese
    } else {
        &scaled.english
    };
    let base_margin_v = scaled.layout.margin_bottom.round().max(0.0) as i32;

    let sep_between_blocks = if scaled.layout.line_gap > 0.05 && !scaled.layout.background_box.enabled
    {
        format!("\\N{{\\fs{}}}\\h\\N", format_ass_num(scaled.layout.line_gap))
    } else {
        "\\N".to_string()
    };

    // Case 1: Paired dual-event (either same-file or dual-file)
    if let Some(partner) = paired_partner {
        stats.paired_dual_events += 1;
        stats.transformed_events += 1;

        let (zh_ev, en_ev) = match topo {
            BilingualTopology::DualEventPair { zh_event, .. }
            | BilingualTopology::DualFilePair { zh_event, .. } => {
                if ev.id == *zh_event {
                    (ev, partner)
                } else {
                    (partner, ev)
                }
            }
            _ => (ev, partner),
        };

        let zh_lines_owned = split_segments_into_lines(&zh_ev.segments);
        let en_lines_owned = split_segments_into_lines(&en_ev.segments);
        let zh_refs: Vec<&[InlineSegment]> = zh_lines_owned.iter().map(|v| v.as_slice()).collect();
        let en_refs: Vec<&[InlineSegment]> = en_lines_owned.iter().map(|v| v.as_slice()).collect();

        let zh_distinct_it = is_distinct_italic_style(&doc.ass, &zh_ev.style_name, dominant_style);
        let en_distinct_it = is_distinct_italic_style(&doc.ass, &en_ev.style_name, dominant_style);
        let chinese_first = options
            .order_overrides
            .get(&zh_ev.id)
            .copied()
            .unwrap_or(scaled.layout.chinese_first);

        return match output_mode {
            OutputMode::InlineSingleEvent => {
                let mut state = RenderedEmphasisState {
                    bold: BoldValue::Bool(base_lang.bold),
                    italic: base_lang.italic,
                    underline: false,
                    strikeout: false,
                };
                let zh_text = render_language_lines(
                    &doc.ass,
                    &zh_ev.style_name,
                    &zh_refs,
                    options.mode,
                    &scaled.chinese,
                    base_lang,
                    scaled,
                    zh_distinct_it,
                    !base_is_zh,
                    &mut state,
                );
                let en_text = render_language_lines(
                    &doc.ass,
                    &en_ev.style_name,
                    &en_refs,
                    options.mode,
                    &scaled.english,
                    base_lang,
                    scaled,
                    en_distinct_it,
                    base_is_zh,
                    &mut state,
                );
                let combined = if chinese_first {
                    format!("{zh_text}{sep_between_blocks}{en_text}")
                } else {
                    format!("{en_text}{sep_between_blocks}{zh_text}")
                };
                vec![zh_ev.format_dialogue_line(STYLE_BASE, base_margin_v, &combined)]
            }
            OutputMode::DualStyleEvents => {
                let mut zh_state = RenderedEmphasisState {
                    bold: BoldValue::Bool(scaled.chinese.bold),
                    italic: scaled.chinese.italic,
                    underline: false,
                    strikeout: false,
                };
                let mut en_state = RenderedEmphasisState {
                    bold: BoldValue::Bool(scaled.english.bold),
                    italic: scaled.english.italic,
                    underline: false,
                    strikeout: false,
                };
                let zh_text = render_language_lines(
                    &doc.ass,
                    &zh_ev.style_name,
                    &zh_refs,
                    options.mode,
                    &scaled.chinese,
                    &scaled.chinese,
                    scaled,
                    zh_distinct_it,
                    false,
                    &mut zh_state,
                );
                let en_text = render_language_lines(
                    &doc.ass,
                    &en_ev.style_name,
                    &en_refs,
                    options.mode,
                    &scaled.english,
                    &scaled.english,
                    scaled,
                    en_distinct_it,
                    false,
                    &mut en_state,
                );
                let (zh_mv, en_mv) = compute_dual_margin_v(
                    base_margin_v,
                    scaled.layout.line_gap,
                    zh_refs.len(),
                    en_refs.len(),
                    scaled.chinese.size,
                    scaled.english.size,
                    chinese_first,
                );
                vec![
                    zh_ev.format_dialogue_line(STYLE_ZH, zh_mv, &zh_text),
                    en_ev.format_dialogue_line(STYLE_EN, en_mv, &en_text),
                ]
            }
        };
    }

    // Case 2: Unmerged dual-event pair (default: preserve dual-event structure & exact timestamps!)
    match topo {
        BilingualTopology::DualEventPair { zh_event, .. }
        | BilingualTopology::DualFilePair { zh_event, .. } => {
            stats.transformed_events += 1;
            let is_zh = ev.id == *zh_event;
            let target_lang = if is_zh { &scaled.chinese } else { &scaled.english };
            let lines_owned = split_segments_into_lines(&ev.segments);
            let line_refs: Vec<&[InlineSegment]> = lines_owned.iter().map(|v| v.as_slice()).collect();
            let distinct_it = is_distinct_italic_style(&doc.ass, &ev.style_name, dominant_style);

            match output_mode {
                OutputMode::InlineSingleEvent => {
                    let mut state = RenderedEmphasisState {
                        bold: BoldValue::Bool(base_lang.bold),
                        italic: base_lang.italic,
                        underline: false,
                        strikeout: false,
                    };
                    let txt = render_language_lines(
                        &doc.ass,
                        &ev.style_name,
                        &line_refs,
                        options.mode,
                        target_lang,
                        base_lang,
                        scaled,
                        distinct_it,
                        is_zh != base_is_zh,
                        &mut state,
                    );
                    vec![ev.format_dialogue_line(STYLE_BASE, base_margin_v, &txt)]
                }
                OutputMode::DualStyleEvents => {
                    let style_name = if is_zh { STYLE_ZH } else { STYLE_EN };
                    let mut state = RenderedEmphasisState {
                        bold: BoldValue::Bool(target_lang.bold),
                        italic: target_lang.italic,
                        underline: false,
                        strikeout: false,
                    };
                    let txt = render_language_lines(
                        &doc.ass,
                        &ev.style_name,
                        &line_refs,
                        options.mode,
                        target_lang,
                        target_lang,
                        scaled,
                        distinct_it,
                        false,
                        &mut state,
                    );
                    vec![ev.format_dialogue_line(style_name, base_margin_v, &txt)]
                }
            }
        }
        BilingualTopology::SingleEventMultiLine {
            chinese_lines,
            english_lines,
            source_chinese_first,
        } => {
            stats.transformed_events += 1;
            let phys_lines = split_segments_into_lines(&ev.segments);
            let zh_refs: Vec<&[InlineSegment]> = chinese_lines
                .iter()
                .filter_map(|&i| phys_lines.get(i).map(|v| v.as_slice()))
                .collect();
            let en_refs: Vec<&[InlineSegment]> = english_lines
                .iter()
                .filter_map(|&i| phys_lines.get(i).map(|v| v.as_slice()))
                .collect();
            let distinct_it = is_distinct_italic_style(&doc.ass, &ev.style_name, dominant_style);
            let chinese_first = options
                .order_overrides
                .get(&ev.id)
                .copied()
                .unwrap_or(scaled.layout.chinese_first);
            let _ = source_chinese_first;

            match output_mode {
                OutputMode::InlineSingleEvent => {
                    let mut state = RenderedEmphasisState {
                        bold: BoldValue::Bool(base_lang.bold),
                        italic: base_lang.italic,
                        underline: false,
                        strikeout: false,
                    };
                    let first_is_zh = chinese_first;
                    let (first_text, second_text) = if first_is_zh {
                        let zh_t = render_language_lines(
                            &doc.ass,
                            &ev.style_name,
                            &zh_refs,
                            options.mode,
                            &scaled.chinese,
                            base_lang,
                            scaled,
                            distinct_it,
                            !base_is_zh,
                            &mut state,
                        );
                        let en_t = render_language_lines(
                            &doc.ass,
                            &ev.style_name,
                            &en_refs,
                            options.mode,
                            &scaled.english,
                            base_lang,
                            scaled,
                            distinct_it,
                            base_is_zh,
                            &mut state,
                        );
                        (zh_t, en_t)
                    } else {
                        let en_t = render_language_lines(
                            &doc.ass,
                            &ev.style_name,
                            &en_refs,
                            options.mode,
                            &scaled.english,
                            base_lang,
                            scaled,
                            distinct_it,
                            base_is_zh,
                            &mut state,
                        );
                        let zh_t = render_language_lines(
                            &doc.ass,
                            &ev.style_name,
                            &zh_refs,
                            options.mode,
                            &scaled.chinese,
                            base_lang,
                            scaled,
                            distinct_it,
                            !base_is_zh,
                            &mut state,
                        );
                        (en_t, zh_t)
                    };
                    let combined = format!("{first_text}{sep_between_blocks}{second_text}");
                    vec![ev.format_dialogue_line(STYLE_BASE, base_margin_v, &combined)]
                }
                OutputMode::DualStyleEvents => {
                    let mut zh_state = RenderedEmphasisState {
                        bold: BoldValue::Bool(scaled.chinese.bold),
                        italic: scaled.chinese.italic,
                        underline: false,
                        strikeout: false,
                    };
                    let mut en_state = RenderedEmphasisState {
                        bold: BoldValue::Bool(scaled.english.bold),
                        italic: scaled.english.italic,
                        underline: false,
                        strikeout: false,
                    };
                    let zh_t = render_language_lines(
                        &doc.ass,
                        &ev.style_name,
                        &zh_refs,
                        options.mode,
                        &scaled.chinese,
                        &scaled.chinese,
                        scaled,
                        distinct_it,
                        false,
                        &mut zh_state,
                    );
                    let en_t = render_language_lines(
                        &doc.ass,
                        &ev.style_name,
                        &en_refs,
                        options.mode,
                        &scaled.english,
                        &scaled.english,
                        scaled,
                        distinct_it,
                        false,
                        &mut en_state,
                    );
                    let (zh_mv, en_mv) = compute_dual_margin_v(
                        base_margin_v,
                        scaled.layout.line_gap,
                        zh_refs.len(),
                        en_refs.len(),
                        scaled.chinese.size,
                        scaled.english.size,
                        chinese_first,
                    );
                    if chinese_first {
                        vec![
                            ev.format_dialogue_line(STYLE_ZH, zh_mv, &zh_t),
                            ev.format_dialogue_line(STYLE_EN, en_mv, &en_t),
                        ]
                    } else {
                        vec![
                            ev.format_dialogue_line(STYLE_EN, en_mv, &en_t),
                            ev.format_dialogue_line(STYLE_ZH, zh_mv, &zh_t),
                        ]
                    }
                }
            }
        }
        BilingualTopology::SingleLanguage { lang } => {
            if *lang == LanguageTag::Neutral {
                stats.passthrough_events += 1;
                return vec![raw_fallback()];
            }
            stats.transformed_events += 1;
            let is_zh = lang.is_chinese_side() || *lang == LanguageTag::Unknown;
            let target_lang = if is_zh { &scaled.chinese } else { &scaled.english };
            let lines_owned = split_segments_into_lines(&ev.segments);
            let line_refs: Vec<&[InlineSegment]> = lines_owned.iter().map(|v| v.as_slice()).collect();
            let distinct_it = is_distinct_italic_style(&doc.ass, &ev.style_name, dominant_style);

            match output_mode {
                OutputMode::InlineSingleEvent => {
                    let mut state = RenderedEmphasisState {
                        bold: BoldValue::Bool(base_lang.bold),
                        italic: base_lang.italic,
                        underline: false,
                        strikeout: false,
                    };
                    let txt = render_language_lines(
                        &doc.ass,
                        &ev.style_name,
                        &line_refs,
                        options.mode,
                        target_lang,
                        base_lang,
                        scaled,
                        distinct_it,
                        is_zh != base_is_zh,
                        &mut state,
                    );
                    vec![ev.format_dialogue_line(STYLE_BASE, base_margin_v, &txt)]
                }
                OutputMode::DualStyleEvents => {
                    let style_name = if is_zh { STYLE_ZH } else { STYLE_EN };
                    let mut state = RenderedEmphasisState {
                        bold: BoldValue::Bool(target_lang.bold),
                        italic: target_lang.italic,
                        underline: false,
                        strikeout: false,
                    };
                    let txt = render_language_lines(
                        &doc.ass,
                        &ev.style_name,
                        &line_refs,
                        options.mode,
                        target_lang,
                        target_lang,
                        scaled,
                        distinct_it,
                        false,
                        &mut state,
                    );
                    vec![ev.format_dialogue_line(style_name, base_margin_v, &txt)]
                }
            }
        }
        BilingualTopology::NeedsConfirmation { .. } => {
            stats.needs_confirmation_events += 1;
            // If user explicitly provided an order override, attempt bilingual split; otherwise preserve verbatim!
            if let Some(&override_zh_first) = options.order_overrides.get(&ev.id) {
                let phys_lines = split_segments_into_lines(&ev.segments);
                let visible: Vec<String> = phys_lines.iter().map(|l| line_visible_text(l)).collect();
                let tags = classify_event_lines(&visible);
                let zh_refs: Vec<&[InlineSegment]> = phys_lines
                    .iter()
                    .zip(tags.iter())
                    .filter(|(_, t)| t.is_chinese_side())
                    .map(|(l, _)| l.as_slice())
                    .collect();
                let en_refs: Vec<&[InlineSegment]> = phys_lines
                    .iter()
                    .zip(tags.iter())
                    .filter(|(_, t)| t.is_english_side())
                    .map(|(l, _)| l.as_slice())
                    .collect();
                if !zh_refs.is_empty() && !en_refs.is_empty() {
                    stats.transformed_events += 1;
                    let distinct_it =
                        is_distinct_italic_style(&doc.ass, &ev.style_name, dominant_style);
                    let mut state = RenderedEmphasisState {
                        bold: BoldValue::Bool(base_lang.bold),
                        italic: base_lang.italic,
                        underline: false,
                        strikeout: false,
                    };
                    let zh_t = render_language_lines(
                        &doc.ass,
                        &ev.style_name,
                        &zh_refs,
                        options.mode,
                        &scaled.chinese,
                        base_lang,
                        scaled,
                        distinct_it,
                        !base_is_zh,
                        &mut state,
                    );
                    let en_t = render_language_lines(
                        &doc.ass,
                        &ev.style_name,
                        &en_refs,
                        options.mode,
                        &scaled.english,
                        base_lang,
                        scaled,
                        distinct_it,
                        base_is_zh,
                        &mut state,
                    );
                    let combined = if override_zh_first {
                        format!("{zh_t}{sep_between_blocks}{en_t}")
                    } else {
                        format!("{en_t}{sep_between_blocks}{zh_t}")
                    };
                    return vec![ev.format_dialogue_line(STYLE_BASE, base_margin_v, &combined)];
                }
            }
            stats.passthrough_events += 1;
            vec![raw_fallback()]
        }
        BilingualTopology::Protected { .. } => {
            stats.protected_events += 1;
            stats.passthrough_events += 1;
            vec![raw_fallback()]
        }
    }
}

fn compute_dual_margin_v(
    base_margin_v: i32,
    line_gap: f32,
    zh_lines: usize,
    en_lines: usize,
    zh_size: f32,
    en_size: f32,
    chinese_first: bool,
) -> (i32, i32) {
    if chinese_first {
        // English on bottom, Chinese above it.
        let offset = (en_lines.max(1) as f32 * en_size + line_gap.max(0.0)).round() as i32;
        (base_margin_v + offset, base_margin_v)
    } else {
        // Chinese on bottom, English above it.
        let offset = (zh_lines.max(1) as f32 * zh_size + line_gap.max(0.0)).round() as i32;
        (base_margin_v, base_margin_v + offset)
    }
}

/// Convert an entire `SubtitleDocument` using the given `PresetV2` and `ConvertOptions`.
pub fn convert_document(
    doc: &SubtitleDocument,
    preset: &PresetV2,
    options: &ConvertOptions,
) -> ConvertResult {
    let mut diagnostics = doc.diagnostics.clone();
    let scaled = preset.scaled_to(doc.ass.play_res.effective_x, doc.ass.play_res.effective_y);
    let output_mode = options
        .output_mode_override
        .unwrap_or(scaled.layout.output_mode);

    if scaled.layout.background_box.enabled && scaled.layout.line_gap > 0.05
        && output_mode == OutputMode::InlineSingleEvent
    {
        diagnostics.push(Diagnostic::info(
            DiagnosticCode::LineGapSuppressedForBox,
            DiagnosticScope::File,
            "lineGap suppressed in inline background-box mode to avoid rendering a thin empty bar; use dual_style_events if vertical gap is needed.",
        ));
    }

    let selected_styles: HashSet<String> = match &options.selected_styles {
        Some(list) => list.iter().cloned().collect(),
        None => doc.recommended_style_names().into_iter().collect(),
    };
    let dominant_style = find_dominant_style(&doc.ass, &selected_styles);
    let (twinsub_styles, base_is_zh) = build_twinsub_styles(&scaled, output_mode);

    // Precompute merge pairing maps if `merge_dual_events` is enabled.
    let mut merge_partner_for_event: HashMap<usize, usize> = HashMap::new(); // primary_id -> partner_idx
    let mut skip_merged_partner: HashSet<usize> = HashSet::new(); // partner_id
    if options.merge_dual_events {
        let ev_idx_by_id: HashMap<usize, usize> = doc
            .ass
            .events
            .iter()
            .enumerate()
            .map(|(i, e)| (e.id, i))
            .collect();
        for pair in &doc.dual_event_pairs {
            if let (Some(&zi), Some(&ei)) = (
                ev_idx_by_id.get(&pair.zh_event),
                ev_idx_by_id.get(&pair.en_event),
            ) {
                let z_ev = &doc.ass.events[zi];
                let e_ev = &doc.ass.events[ei];
                if selected_styles.contains(&z_ev.style_name)
                    && selected_styles.contains(&e_ev.style_name)
                    && !options.excluded_events.contains(&z_ev.id)
                    && !options.excluded_events.contains(&e_ev.id)
                    && z_ev.protection.is_none()
                    && e_ev.protection.is_none()
                {
                    merge_partner_for_event.insert(pair.zh_event, ei);
                    skip_merged_partner.insert(pair.en_event);
                }
            }
        }
    }

    let eol = doc.ass.line_ending.as_str();
    let mut out_lines: Vec<String> = Vec::new();
    let mut stats = ConvertStats {
        total_events: doc.ass.events.len(),
        ..Default::default()
    };

    for raw in &doc.ass.preamble {
        out_lines.push(raw.raw.clone());
    }

    let mut inserted_twinsub_styles = false;
    for section in &doc.ass.sections {
        out_lines.push(section.header.clone());
        match section.kind {
            AssSectionKind::ScriptInfo => {
                for item in &section.items {
                    if let crate::model::ast::AssSectionItem::Raw(raw) = item {
                        out_lines.push(raw.raw.clone());
                    }
                }
                if !doc.ass.has_play_res_x_line {
                    out_lines.push(format!("PlayResX: {}", doc.ass.play_res.effective_x));
                }
                if !doc.ass.has_play_res_y_line {
                    out_lines.push(format!("PlayResY: {}", doc.ass.play_res.effective_y));
                }
            }
            AssSectionKind::V4PlusStyles | AssSectionKind::V4Styles => {
                for item in &section.items {
                    match item {
                        crate::model::ast::AssSectionItem::Raw(raw) => {
                            out_lines.push(raw.raw.clone());
                        }
                        crate::model::ast::AssSectionItem::Style(style_idx) => {
                            let st = &doc.ass.styles[*style_idx];
                            // Remove only prior TwinSub_* definitions when re-processing.
                            if !is_twinsub_style_name(&st.name) {
                                let line = st
                                    .raw_line
                                    .as_ref()
                                    .map(|r| r.raw.clone())
                                    .unwrap_or_else(|| st.to_ass_line());
                                out_lines.push(line);
                            }
                        }
                        crate::model::ast::AssSectionItem::Event(_) => {}
                    }
                }
                if matches!(section.kind, AssSectionKind::V4PlusStyles) || !inserted_twinsub_styles {
                    for ts in &twinsub_styles {
                        out_lines.push(ts.to_ass_line());
                    }
                    inserted_twinsub_styles = true;
                }
            }
            AssSectionKind::Events => {
                for item in &section.items {
                    match item {
                        crate::model::ast::AssSectionItem::Raw(raw) => {
                            out_lines.push(raw.raw.clone());
                        }
                        crate::model::ast::AssSectionItem::Event(ev_idx) => {
                            let ev = &doc.ass.events[*ev_idx];
                            let partner = merge_partner_for_event
                                .get(&ev.id)
                                .map(|&idx| &doc.ass.events[idx]);
                            let skip = skip_merged_partner.contains(&ev.id);
                            let lines = transform_single_event_lines(
                                doc,
                                *ev_idx,
                                &scaled,
                                output_mode,
                                base_is_zh,
                                dominant_style.as_deref(),
                                &selected_styles,
                                options,
                                partner,
                                skip,
                                &mut stats,
                            );
                            out_lines.extend(lines);
                        }
                        crate::model::ast::AssSectionItem::Style(_) => {}
                    }
                }
            }
            AssSectionKind::Other(_) => {
                for item in &section.items {
                    if let crate::model::ast::AssSectionItem::Raw(raw) = item {
                        out_lines.push(raw.raw.clone());
                    }
                }
            }
        }
    }

    let mut ass_text = out_lines.join(eol);
    ass_text.push_str(eol);

    ConvertResult {
        ass_text,
        diagnostics,
        stats,
    }
}
