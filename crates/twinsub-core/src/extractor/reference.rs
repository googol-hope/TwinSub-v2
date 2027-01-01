use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use crate::analyzer::lang::{
    classify_event_lines, count_visible_alnum_chars, line_visible_text, split_segments_into_lines,
};
use crate::diagnostics::{CoreError, Diagnostic, DiagnosticCode, DiagnosticScope};
use crate::model::ast::{
    AlphaChannel, AssStyleDef, AssTag, ColorChannel, InlineSegment,
};
use crate::model::color::{ass_alpha_to_opacity, bgr_to_hex};
use crate::model::ir::SubtitleDocument;
use crate::model::preset::{
    BackgroundBoxConfig, LanguageStyle, LayoutConfig, OutputMode, PresetV2, ReferenceCanvas,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReferenceExtractionResult {
    pub preset: PresetV2,
    pub diagnostics: Vec<Diagnostic>,
}

#[derive(Debug, Clone, PartialEq)]
struct ResolvedStyleState {
    font: String,
    size_bits: u32,
    primary_bgr: (u8, u8, u8),
    primary_alpha: u8,
    outline_bgr: (u8, u8, u8),
    outline_alpha: u8,
    outline_width_bits: u32,
    shadow_bgr: (u8, u8, u8),
    shadow_alpha: u8,
    shadow_depth_bits: u32,
    spacing_bits: u32,
    bold: bool,
    italic: bool,
    border_style: i32,
}

impl ResolvedStyleState {
    fn from_style(style: &AssStyleDef) -> Self {
        Self {
            font: style.fontname.clone(),
            size_bits: style.fontsize.to_bits(),
            primary_bgr: style.primary_colour.to_bgr(),
            primary_alpha: style.primary_colour.ass_alpha(),
            outline_bgr: style.outline_colour.to_bgr(),
            outline_alpha: style.outline_colour.ass_alpha(),
            outline_width_bits: style.outline.to_bits(),
            shadow_bgr: style.back_colour.to_bgr(),
            shadow_alpha: style.back_colour.ass_alpha(),
            shadow_depth_bits: style.shadow.to_bits(),
            spacing_bits: style.spacing.to_bits(),
            bold: style.is_bold(),
            italic: style.is_italic(),
            border_style: style.border_style,
        }
    }

    fn apply_tag(&mut self, tag: &AssTag, base_style: &AssStyleDef, doc: &SubtitleDocument) {
        match tag {
            AssTag::FontName(opt) => {
                self.font = opt.clone().unwrap_or_else(|| base_style.fontname.clone());
            }
            AssTag::FontSize(opt) => {
                self.size_bits = opt.unwrap_or(base_style.fontsize).to_bits();
            }
            AssTag::FontSpacing(opt) => {
                self.spacing_bits = opt.unwrap_or(base_style.spacing).to_bits();
            }
            AssTag::Bold(opt) => {
                self.bold = opt.map(|b| b.is_bold()).unwrap_or_else(|| base_style.is_bold());
            }
            AssTag::Italic(opt) => {
                self.italic = opt.unwrap_or_else(|| base_style.is_italic());
            }
            AssTag::Color { channel, bgr } => match channel {
                ColorChannel::Primary => {
                    self.primary_bgr = bgr.unwrap_or_else(|| base_style.primary_colour.to_bgr());
                }
                ColorChannel::Outline => {
                    self.outline_bgr = bgr.unwrap_or_else(|| base_style.outline_colour.to_bgr());
                }
                ColorChannel::Back => {
                    self.shadow_bgr = bgr.unwrap_or_else(|| base_style.back_colour.to_bgr());
                }
                ColorChannel::Secondary => {}
            },
            AssTag::Alpha { channel, alpha } => match channel {
                AlphaChannel::All => {
                    let a = alpha.unwrap_or_else(|| base_style.primary_colour.ass_alpha());
                    self.primary_alpha = a;
                    self.outline_alpha = a;
                    self.shadow_alpha = a;
                }
                AlphaChannel::Primary => {
                    self.primary_alpha =
                        alpha.unwrap_or_else(|| base_style.primary_colour.ass_alpha());
                }
                AlphaChannel::Outline => {
                    self.outline_alpha =
                        alpha.unwrap_or_else(|| base_style.outline_colour.ass_alpha());
                }
                AlphaChannel::Back => {
                    self.shadow_alpha = alpha.unwrap_or_else(|| base_style.back_colour.ass_alpha());
                }
                AlphaChannel::Secondary => {}
            },
            AssTag::Border(opt) => {
                self.outline_width_bits = opt.unwrap_or(base_style.outline).to_bits();
            }
            AssTag::Shadow(opt) => {
                self.shadow_depth_bits = opt.unwrap_or(base_style.shadow).to_bits();
            }
            AssTag::Reset(style_opt) => {
                let target = style_opt
                    .as_deref()
                    .and_then(|n| doc.ass.find_style(n))
                    .unwrap_or(base_style);
                *self = Self::from_style(target);
            }
            _ => {}
        }
    }

    fn to_language_style(&self) -> LanguageStyle {
        LanguageStyle {
            font: self.font.clone(),
            size: f32::from_bits(self.size_bits),
            color: bgr_to_hex(self.primary_bgr),
            opacity: ass_alpha_to_opacity(self.primary_alpha),
            outline_color: bgr_to_hex(self.outline_bgr),
            outline_opacity: ass_alpha_to_opacity(self.outline_alpha),
            outline_width: f32::from_bits(self.outline_width_bits),
            shadow_color: bgr_to_hex(self.shadow_bgr),
            shadow_opacity: ass_alpha_to_opacity(self.shadow_alpha),
            shadow_depth: f32::from_bits(self.shadow_depth_bits),
            spacing: f32::from_bits(self.spacing_bits),
            bold: self.bold,
            italic: self.italic,
        }
    }
}

fn lang_style_from_def(style: &AssStyleDef) -> LanguageStyle {
    LanguageStyle {
        font: style.fontname.clone(),
        size: style.fontsize,
        color: style.primary_colour.to_hex(),
        opacity: style.primary_colour.opacity(),
        outline_color: style.outline_colour.to_hex(),
        outline_opacity: style.outline_colour.opacity(),
        outline_width: style.outline,
        shadow_color: style.back_colour.to_hex(),
        shadow_opacity: style.back_colour.opacity(),
        shadow_depth: style.shadow,
        spacing: style.spacing,
        bold: style.is_bold(),
        italic: style.is_italic(),
    }
}

fn push_weighted_bucket(
    buckets: &mut Vec<(ResolvedStyleState, usize)>,
    state: &ResolvedStyleState,
    weight: usize,
) {
    if weight == 0 {
        return;
    }
    if let Some((_, total)) = buckets.iter_mut().find(|(s, _)| s == state) {
        *total += weight;
    } else {
        buckets.push((state.clone(), weight));
    }
}

fn best_bucket(buckets: &[(ResolvedStyleState, usize)]) -> Option<&ResolvedStyleState> {
    // Pick highest visible alphanumeric/CJK character weight; tie -> earliest appearance.
    let mut best_idx = 0usize;
    let mut best_weight = 0usize;
    for (idx, (_, w)) in buckets.iter().enumerate() {
        if *w > best_weight {
            best_weight = *w;
            best_idx = idx;
        }
    }
    buckets.get(best_idx).filter(|_| best_weight > 0).map(|(s, _)| s)
}

/// Primary reference extraction entry: extract a `PresetV2` from a bilingual dialogue event,
/// weighting each language's effective static parameters (after `Style + inline tags + \r`)
/// by visible alphanumeric/CJK character count.
pub fn extract_from_event(
    doc: &SubtitleDocument,
    event_id: usize,
    name_override: Option<&str>,
) -> Result<ReferenceExtractionResult, CoreError> {
    let ev = doc
        .ass
        .find_event(event_id)
        .ok_or(CoreError::EventNotFound(event_id))?;
    let base_style = doc
        .ass
        .find_style(&ev.style_name)
        .cloned()
        .unwrap_or_else(|| AssStyleDef::default_style("Default"));

    let mut diagnostics = Vec::new();
    let mut limitations: HashSet<&'static str> = HashSet::new();

    if ev.margin_l != 0 && ev.margin_r != 0 && ev.margin_l != ev.margin_r {
        limitations.insert("asymmetric horizontal margins (MarginL != MarginR)");
    } else if base_style.margin_l != base_style.margin_r {
        limitations.insert("asymmetric style horizontal margins (MarginL != MarginR)");
    }

    let phys_lines = split_segments_into_lines(&ev.segments);
    let visible_lines: Vec<String> = phys_lines.iter().map(|l| line_visible_text(l)).collect();
    let lang_tags = classify_event_lines(&visible_lines);

    let mut state = ResolvedStyleState::from_style(&base_style);
    let mut zh_buckets: Vec<(ResolvedStyleState, usize)> = Vec::new();
    let mut en_buckets: Vec<(ResolvedStyleState, usize)> = Vec::new();
    let mut alignment = base_style.alignment;
    let mut first_lang_seen: Option<bool> = None; // true = zh

    for (line_idx, segs) in phys_lines.iter().enumerate() {
        let lang = lang_tags[line_idx];
        for seg in segs {
            match seg {
                InlineSegment::OverrideBlock(tags) => {
                    for tag in tags {
                        match tag {
                            AssTag::Alignment(an) => alignment = *an,
                            AssTag::Blur(_) => {
                                limitations.insert("\\blur (soft blur)");
                            }
                            AssTag::BorderEdge(_) => {
                                limitations.insert("\\be (border edge blur)");
                            }
                            AssTag::ScaleX(v) if (*v - 100.0).abs() > 0.5 => {
                                limitations.insert("\\fscx (horizontal scale)");
                            }
                            AssTag::ScaleY(v) if (*v - 100.0).abs() > 0.5 => {
                                limitations.insert("\\fscy (vertical scale)");
                            }
                            AssTag::RotateZ(v) if v.abs() > 0.5 => {
                                limitations.insert("\\frz (rotation)");
                            }
                            AssTag::Fade(_) => {
                                limitations.insert("\\fad/\\fade (opacity animation)");
                            }
                            AssTag::Protected { name, .. } => match name.as_str() {
                                "t" => {
                                    limitations.insert("\\t (animated transform)");
                                }
                                "pos" | "move" | "org" => {
                                    limitations.insert("\\pos/\\move (explicit positioning)");
                                }
                                "clip" | "iclip" => {
                                    limitations.insert("\\clip/\\iclip (masking)");
                                }
                                "k" | "K" | "kf" | "ko" | "kt" => {
                                    limitations.insert("karaoke tags (\\k/\\kf/\\ko/\\kt)");
                                }
                                _ => {
                                    limitations.insert("protected vector/effect tags");
                                }
                            },
                            AssTag::Opaque(_) => {
                                limitations.insert("unknown extension tags");
                            }
                            _ => {}
                        }
                        state.apply_tag(tag, &base_style, doc);
                    }
                }
                InlineSegment::Text(text) => {
                    let weight = count_visible_alnum_chars(text);
                    if weight > 0 {
                        if lang.is_chinese_side() {
                            if first_lang_seen.is_none() {
                                first_lang_seen = Some(true);
                            }
                            push_weighted_bucket(&mut zh_buckets, &state, weight);
                        } else if lang.is_english_side() {
                            if first_lang_seen.is_none() {
                                first_lang_seen = Some(false);
                            }
                            push_weighted_bucket(&mut en_buckets, &state, weight);
                        }
                    }
                }
                _ => {}
            }
        }
    }

    if zh_buckets.len() > 1 {
        limitations.insert("multiple inline style/color variations within Chinese line(s)");
    }
    if en_buckets.len() > 1 {
        limitations.insert("multiple inline style/color variations within English line(s)");
    }

    let zh_resolved = best_bucket(&zh_buckets)
        .cloned()
        .unwrap_or_else(|| ResolvedStyleState::from_style(&base_style));
    let en_resolved = best_bucket(&en_buckets)
        .cloned()
        .unwrap_or_else(|| ResolvedStyleState::from_style(&base_style));

    if zh_buckets.is_empty() || en_buckets.is_empty() {
        limitations.insert("event did not contain both Chinese and English lines; missing side fell back to event style");
    }

    let box_enabled = zh_resolved.border_style == 3 || en_resolved.border_style == 3;
    let bg_box = if box_enabled {
        let src = if zh_resolved.border_style == 3 {
            &zh_resolved
        } else {
            &en_resolved
        };
        BackgroundBoxConfig {
            enabled: true,
            color: bgr_to_hex(src.outline_bgr),
            opacity: ass_alpha_to_opacity(src.outline_alpha),
            padding: f32::from_bits(src.outline_width_bits),
        }
    } else {
        BackgroundBoxConfig::default()
    };

    let margin_v = if ev.margin_v > 0 {
        ev.margin_v as f32
    } else {
        base_style.margin_v as f32
    };
    let margin_h = if ev.margin_l > 0 || ev.margin_r > 0 {
        ((ev.margin_l + ev.margin_r) as f32 / 2.0).max(0.0)
    } else {
        ((base_style.margin_l + base_style.margin_r) as f32 / 2.0).max(0.0)
    };

    let name = name_override
        .map(String::from)
        .unwrap_or_else(|| format!("Extracted from event #{event_id}"));
    let preset = PresetV2 {
        version: 2,
        id: format!("extracted-event-{event_id}"),
        name,
        reference_canvas: ReferenceCanvas {
            width: doc.ass.play_res.effective_x,
            height: doc.ass.play_res.effective_y,
        },
        layout: LayoutConfig {
            chinese_first: first_lang_seen.unwrap_or(true),
            alignment: alignment.clamp(1, 9),
            margin_bottom: margin_v,
            margin_horizontal: margin_h,
            line_gap: 0.0,
            output_mode: OutputMode::InlineSingleEvent,
            background_box: bg_box,
        },
        chinese: zh_resolved.to_language_style(),
        english: en_resolved.to_language_style(),
    };

    let mut sorted_lims: Vec<&'static str> = limitations.into_iter().collect();
    sorted_lims.sort();
    for lim in sorted_lims {
        diagnostics.push(Diagnostic::info(
            DiagnosticCode::ReferenceExtractionLimitation,
            DiagnosticScope::Event(event_id),
            format!("Not fully expressible in Preset v2: {lim}."),
        ));
    }

    Ok(ReferenceExtractionResult {
        preset,
        diagnostics,
    })
}

/// Secondary reference extraction entry: extract a `PresetV2` directly from two named ASS styles.
pub fn extract_from_styles(
    doc: &SubtitleDocument,
    zh_style_name: &str,
    en_style_name: &str,
    name_override: Option<&str>,
) -> Result<ReferenceExtractionResult, CoreError> {
    let zh = doc
        .ass
        .find_style(zh_style_name)
        .ok_or_else(|| CoreError::StyleNotFound(zh_style_name.to_string()))?;
    let en = doc
        .ass
        .find_style(en_style_name)
        .ok_or_else(|| CoreError::StyleNotFound(en_style_name.to_string()))?;

    let mut diagnostics = Vec::new();
    if zh.margin_l != zh.margin_r || en.margin_l != en.margin_r {
        diagnostics.push(Diagnostic::info(
            DiagnosticCode::ReferenceExtractionLimitation,
            DiagnosticScope::File,
            "Asymmetric MarginL/MarginR averaged into marginHorizontal.",
        ));
    }

    let box_enabled = zh.border_style == 3 || en.border_style == 3;
    let bg_box = if box_enabled {
        let src = if zh.border_style == 3 { zh } else { en };
        BackgroundBoxConfig {
            enabled: true,
            color: src.outline_colour.to_hex(),
            opacity: src.outline_colour.opacity(),
            padding: src.outline,
        }
    } else {
        BackgroundBoxConfig::default()
    };

    let name = name_override
        .map(String::from)
        .unwrap_or_else(|| format!("Extracted ({zh_style_name} / {en_style_name})"));

    let preset = PresetV2 {
        version: 2,
        id: "extracted-styles".to_string(),
        name,
        reference_canvas: ReferenceCanvas {
            width: doc.ass.play_res.effective_x,
            height: doc.ass.play_res.effective_y,
        },
        layout: LayoutConfig {
            chinese_first: true,
            alignment: zh.alignment.clamp(1, 9),
            margin_bottom: zh.margin_v.max(en.margin_v) as f32,
            margin_horizontal: ((zh.margin_l + zh.margin_r) as f32 / 2.0).max(0.0),
            line_gap: 0.0,
            output_mode: OutputMode::InlineSingleEvent,
            background_box: bg_box,
        },
        chinese: lang_style_from_def(zh),
        english: lang_style_from_def(en),
    };

    Ok(ReferenceExtractionResult {
        preset,
        diagnostics,
    })
}
