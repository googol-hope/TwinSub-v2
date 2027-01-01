use std::collections::{HashMap, HashSet};

use crate::analyzer::analyze_document;
use crate::diagnostics::{Diagnostic, DiagnosticCode, DiagnosticScope};
use crate::encoding::LineEnding;
use crate::model::ast::{
    AssDocument, AssEvent, AssSection, AssSectionItem, AssSectionKind, AssStyleDef, EventKind,
    PlayResInfo, RawLine, STANDARD_EVENTS_FORMAT, STANDARD_V4PLUS_STYLES_FORMAT, SourceFormat,
};
use crate::model::ir::{BilingualTopology, DualEventPairInfo, LanguageTag, SubtitleDocument};

pub const MERGE_TOLERANCE_CS: u32 = 15; // 150ms
pub const MERGE_MIN_OVERLAP_RATIO: f32 = 0.60;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MergeRoleHint {
    #[default]
    Auto,
    FirstIsChinese,
    SecondIsChinese,
}

#[derive(Debug, Clone)]
pub struct MergedSubtitleResult {
    pub document: SubtitleDocument,
    pub zh_event_ids: HashSet<usize>,
    pub en_event_ids: HashSet<usize>,
    pub paired_count: usize,
    pub partial_overlap_count: usize,
    pub unpaired_zh_count: usize,
    pub unpaired_en_count: usize,
    pub diagnostics: Vec<Diagnostic>,
}

fn dominant_chinese_score(doc: &SubtitleDocument) -> (usize, usize) {
    let mut zh = 0usize;
    let mut en = 0usize;
    for t in &doc.event_topologies {
        if let BilingualTopology::SingleLanguage { lang } = t {
            if lang.is_chinese_side() {
                zh += 1;
            } else if lang.is_english_side() {
                en += 1;
            }
        }
    }
    (zh, en)
}

/// Merge two single-language subtitle documents deterministically by time window overlap.
///
/// - 1-to-1 matches are tagged as `DualFilePair`.
/// - 1-to-N overlaps are kept as separate events (preserving exact original timelines without distortion)
///   with `PARTIAL_OVERLAP_KEPT_SEPARATE` diagnostics.
/// - Unpaired events are preserved verbatim with `UNPAIRED_EVENT` diagnostics.
pub fn merge_dual_files(
    doc_a: &SubtitleDocument,
    doc_b: &SubtitleDocument,
    role_hint: MergeRoleHint,
) -> MergedSubtitleResult {
    let (zh_doc, en_doc) = match role_hint {
        MergeRoleHint::FirstIsChinese => (doc_a, doc_b),
        MergeRoleHint::SecondIsChinese => (doc_b, doc_a),
        MergeRoleHint::Auto => {
            let (zh_a, en_a) = dominant_chinese_score(doc_a);
            let (zh_b, en_b) = dominant_chinese_score(doc_b);
            let score_a = zh_a as isize - en_a as isize;
            let score_b = zh_b as isize - en_b as isize;
            if score_a >= score_b {
                (doc_a, doc_b)
            } else {
                (doc_b, doc_a)
            }
        }
    };

    let mut diagnostics = Vec::new();
    let zh_events: Vec<&AssEvent> = zh_doc
        .ass
        .events
        .iter()
        .filter(|e| e.kind == EventKind::Dialogue)
        .collect();
    let en_events: Vec<&AssEvent> = en_doc
        .ass
        .events
        .iter()
        .filter(|e| e.kind == EventKind::Dialogue)
        .collect();

    // Build overlap candidate list `(zh_idx, en_idx, score, overlap_ratio)`.
    let mut zh_deg: HashMap<usize, usize> = HashMap::new();
    let mut en_deg: HashMap<usize, usize> = HashMap::new();
    let mut edges: Vec<(usize, usize, f32, u32)> = Vec::new();

    for (zi, z) in zh_events.iter().enumerate() {
        for (ei, e) in en_events.iter().enumerate() {
            let ds = z.time.start.abs_diff(e.time.start);
            let de = z.time.end.abs_diff(e.time.end);
            let overlap = z.time.overlap_cs(&e.time);
            let ratio = z.time.overlap_ratio(&e.time);

            let matched = (ds <= MERGE_TOLERANCE_CS && de <= MERGE_TOLERANCE_CS)
                || (overlap > 0 && ratio >= MERGE_MIN_OVERLAP_RATIO);

            if matched {
                edges.push((zi, ei, ratio, ds + de));
                *zh_deg.entry(zi).or_insert(0) += 1;
                *en_deg.entry(ei).or_insert(0) += 1;
            }
        }
    }

    // Deterministic sort: highest overlap ratio first, smallest boundary diff second, then indices.
    edges.sort_by(|a, b| {
        b.2.partial_cmp(&a.2)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.3.cmp(&b.3))
            .then_with(|| a.0.cmp(&b.0))
            .then_with(|| a.1.cmp(&b.1))
    });

    // Identify 1-to-N overlaps strictly: keep them separate instead of distorting timelines.
    let mut partial_zh: HashSet<usize> = HashSet::new();
    let mut partial_en: HashSet<usize> = HashSet::new();
    for (&zi, &deg) in &zh_deg {
        if deg > 1 {
            partial_zh.insert(zi);
        }
    }
    for (&ei, &deg) in &en_deg {
        if deg > 1 {
            partial_en.insert(ei);
        }
    }
    for &(zi, ei, _, _) in &edges {
        if partial_zh.contains(&zi) || partial_en.contains(&ei) {
            partial_zh.insert(zi);
            partial_en.insert(ei);
        }
    }

    let mut matched_zh: HashMap<usize, (usize, f32)> = HashMap::new();
    let mut matched_en: HashMap<usize, (usize, f32)> = HashMap::new();

    for (zi, ei, ratio, _) in edges {
        if partial_zh.contains(&zi) || partial_en.contains(&ei) {
            continue;
        }
        if matched_zh.contains_key(&zi) || matched_en.contains_key(&ei) {
            continue;
        }
        matched_zh.insert(zi, (ei, ratio));
        matched_en.insert(ei, (zi, ratio));
    }

    // Construct merged AssDocument using target resolution (prefer max of both inputs, fallback 1920x1080).
    let res_x = zh_doc
        .ass
        .play_res
        .effective_x
        .max(en_doc.ass.play_res.effective_x)
        .max(384);
    let res_y = zh_doc
        .ass
        .play_res
        .effective_y
        .max(en_doc.ass.play_res.effective_y)
        .max(288);

    let mut events: Vec<AssEvent> = Vec::new();
    let mut zh_event_ids: HashSet<usize> = HashSet::new();
    let mut en_event_ids: HashSet<usize> = HashSet::new();
    let mut dual_file_pairs: Vec<DualEventPairInfo> = Vec::new();
    let mut next_id = 1usize;

    let mut zh_id_map: HashMap<usize, usize> = HashMap::new();
    let mut en_id_map: HashMap<usize, usize> = HashMap::new();

    let mut push_cloned = |src: &AssEvent, style_name: &str, id: usize| {
        let mut ev = src.clone();
        ev.id = id;
        ev.style_name = style_name.to_string();
        ev.raw_line = Some(RawLine {
            line_number: id,
            raw: ev.format_dialogue_line(style_name, ev.margin_v, &ev.raw_text),
        });
        events.push(ev);
    };

    for (zi, z) in zh_events.iter().enumerate() {
        let id = next_id;
        next_id += 1;
        zh_id_map.insert(zi, id);
        zh_event_ids.insert(id);
        push_cloned(z, "ZH", id);
    }

    for (ei, e) in en_events.iter().enumerate() {
        let id = next_id;
        next_id += 1;
        en_id_map.insert(ei, id);
        en_event_ids.insert(id);
        push_cloned(e, "EN", id);
    }

    // Sort events chronologically while preserving deterministic tie-break (ZH before EN).
    events.sort_by_key(|ev| {
        (
            ev.time.start,
            ev.time.end,
            if ev.style_name == "ZH" { 0 } else { 1 },
            ev.id,
        )
    });

    // Re-assign contiguous IDs after sorting for clean human readability.
    let mut remap: HashMap<usize, usize> = HashMap::new();
    let mut new_zh_ids = HashSet::new();
    let mut new_en_ids = HashSet::new();
    for (idx, ev) in events.iter_mut().enumerate() {
        let new_id = idx + 1;
        remap.insert(ev.id, new_id);
        if zh_event_ids.contains(&ev.id) {
            new_zh_ids.insert(new_id);
        } else {
            new_en_ids.insert(new_id);
        }
        ev.id = new_id;
    }

    for (&zi, &(ei, ratio)) in &matched_zh {
        let z_new = remap[&zh_id_map[&zi]];
        let e_new = remap[&en_id_map[&ei]];
        dual_file_pairs.push(DualEventPairInfo {
            zh_event: z_new,
            en_event: e_new,
            overlap_ratio: ratio,
        });
    }
    dual_file_pairs.sort_by_key(|p| p.zh_event);

    let mut unpaired_zh_count = 0usize;
    let mut unpaired_en_count = 0usize;
    let partial_overlap_count = partial_zh.len() + partial_en.len();

    for (zi, _) in zh_events.iter().enumerate() {
        let z_new = remap[&zh_id_map[&zi]];
        if partial_zh.contains(&zi) {
            diagnostics.push(Diagnostic::info(
                DiagnosticCode::PartialOverlapKeptSeparate,
                DiagnosticScope::Event(z_new),
                "1-to-N overlapping cue kept separate to preserve exact original timelines.",
            ));
        } else if !matched_zh.contains_key(&zi) {
            unpaired_zh_count += 1;
            diagnostics.push(Diagnostic::warning(
                DiagnosticCode::UnpairedEvent,
                DiagnosticScope::Event(z_new),
                "Unpaired Chinese-track cue preserved as single-language event.",
            ));
        }
    }

    for (ei, _) in en_events.iter().enumerate() {
        let e_new = remap[&en_id_map[&ei]];
        if partial_en.contains(&ei) {
            diagnostics.push(Diagnostic::info(
                DiagnosticCode::PartialOverlapKeptSeparate,
                DiagnosticScope::Event(e_new),
                "1-to-N overlapping cue kept separate to preserve exact original timelines.",
            ));
        } else if !matched_en.contains_key(&ei) {
            unpaired_en_count += 1;
            diagnostics.push(Diagnostic::warning(
                DiagnosticCode::UnpairedEvent,
                DiagnosticScope::Event(e_new),
                "Unpaired English-track cue preserved as single-language event.",
            ));
        }
    }

    let event_items: Vec<AssSectionItem> = (0..events.len()).map(AssSectionItem::Event).collect();
    let ass = AssDocument {
        source_format: SourceFormat::Ass,
        encoding_detected: "UTF-8".to_string(),
        had_bom: false,
        line_ending: LineEnding::Lf,
        play_res: PlayResInfo::from_raw(Some(res_x), Some(res_y)),
        has_play_res_x_line: true,
        has_play_res_y_line: true,
        is_legacy_v4: false,
        scaled_border_and_shadow: Some("yes".to_string()),
        preamble: Vec::new(),
        sections: vec![
            AssSection {
                header: "[Script Info]".to_string(),
                kind: AssSectionKind::ScriptInfo,
                items: vec![
                    AssSectionItem::Raw(RawLine {
                        line_number: 1,
                        raw: "Title: Merged by TwinSub v2".to_string(),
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
                        raw: format!("PlayResX: {res_x}"),
                    }),
                    AssSectionItem::Raw(RawLine {
                        line_number: 6,
                        raw: format!("PlayResY: {res_y}"),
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
                    AssSectionItem::Style(1),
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
        ],
        styles: vec![
            AssStyleDef::default_style("ZH"),
            AssStyleDef::default_style("EN"),
        ],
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
        diagnostics: Vec::new(),
    };

    let mut analyzed = analyze_document(ass);
    // Explicitly stamp `DualFilePair` topology on matched pairs & track language for unmatched.
    let pair_lookup: HashMap<usize, &DualEventPairInfo> = dual_file_pairs
        .iter()
        .flat_map(|p| [(p.zh_event, p), (p.en_event, p)])
        .collect();
    for (idx, ev) in analyzed.ass.events.iter().enumerate() {
        if let Some(p) = pair_lookup.get(&ev.id) {
            analyzed.event_topologies[idx] = BilingualTopology::DualFilePair {
                zh_event: p.zh_event,
                en_event: p.en_event,
                overlap_ratio: p.overlap_ratio,
            };
        } else if ev.protection.is_none() {
            let lang = if new_zh_ids.contains(&ev.id) {
                LanguageTag::Chinese
            } else {
                LanguageTag::English
            };
            analyzed.event_topologies[idx] = BilingualTopology::SingleLanguage { lang };
        }
    }
    analyzed.dual_event_pairs = dual_file_pairs.clone();
    analyzed.diagnostics.extend(diagnostics.clone());

    MergedSubtitleResult {
        document: analyzed,
        zh_event_ids: new_zh_ids,
        en_event_ids: new_en_ids,
        paired_count: dual_file_pairs.len(),
        partial_overlap_count,
        unpaired_zh_count,
        unpaired_en_count,
        diagnostics,
    }
}
