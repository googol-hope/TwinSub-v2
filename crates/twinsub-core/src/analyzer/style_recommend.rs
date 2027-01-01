use std::collections::HashMap;

use crate::model::ast::{AssDocument, EventKind};
use crate::model::ir::{BilingualTopology, StyleRecommendation};

const EXCLUDED_EXACT_TOKENS: &[&str] = &[
    "sign",
    "signs",
    "title",
    "titles",
    "op",
    "ed",
    "opening",
    "ending",
    "lyric",
    "lyrics",
    "karaoke",
    "kfx",
    "fx",
    "effect",
    "effects",
    "note",
    "notes",
    "comment",
    "comments",
    "staff",
    "credit",
    "credits",
    "logo",
    "watermark",
    "screen",
    "banner",
    "eyecatch",
    "insert",
];

const EXCLUDED_CJK_SUBSTRINGS: &[&str] = &[
    "招牌",
    "屏幕",
    "字幕组",
    "歌词",
    "特效",
    "注释",
    "片头",
    "片尾",
    "制作",
    "压制",
    "标题",
];

/// Tokenize style name strictly on non-alphanumeric separators (do NOT split `Subtitle` into `Sub`+`title`).
/// Trailing ASCII digits are stripped per token so `OP1` -> `op`, `ED02` -> `ed`, while `Subtitle` stays `subtitle`.
pub fn tokenize_style_name(name: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut cur = String::new();
    for ch in name.chars() {
        if ch.is_alphanumeric() {
            cur.push(ch);
        } else if !cur.is_empty() {
            tokens.push(std::mem::take(&mut cur));
        }
    }
    if !cur.is_empty() {
        tokens.push(cur);
    }

    tokens
        .into_iter()
        .map(|tok| {
            let lower = tok.to_lowercase();
            let stripped = lower.trim_end_matches(|c: char| c.is_ascii_digit());
            if stripped.is_empty() {
                lower
            } else {
                stripped.to_string()
            }
        })
        .collect()
}

/// Returns exclusion reason if a style name matches sign/lyrics/OP/ED/effect keywords at word boundaries.
pub fn style_exclusion_reason(name: &str) -> Option<String> {
    for &kw in EXCLUDED_CJK_SUBSTRINGS {
        if name.contains(kw) {
            return Some(format!("Matched excluded keyword '{kw}'"));
        }
    }

    let tokens = tokenize_style_name(name);
    for tok in &tokens {
        if EXCLUDED_EXACT_TOKENS.contains(&tok.as_str()) {
            return Some(format!("Matched excluded token '{tok}'"));
        }
    }
    None
}

pub fn recommend_styles(
    doc: &AssDocument,
    event_topologies: &[BilingualTopology],
) -> Vec<StyleRecommendation> {
    #[derive(Default)]
    struct Stats {
        event_count: usize,
        dialogue_count: usize,
        protected_count: usize,
        bilingual_count: usize,
        single_lang_count: usize,
    }

    let mut order: Vec<String> = Vec::new();
    let mut map: HashMap<String, Stats> = HashMap::new();

    for style in &doc.styles {
        if !map.contains_key(&style.name) {
            order.push(style.name.clone());
            map.insert(style.name.clone(), Stats::default());
        }
    }

    for (idx, ev) in doc.events.iter().enumerate() {
        let entry = map.entry(ev.style_name.clone()).or_insert_with(|| {
            order.push(ev.style_name.clone());
            Stats::default()
        });
        entry.event_count += 1;
        if ev.kind == EventKind::Dialogue {
            entry.dialogue_count += 1;
            match &event_topologies[idx] {
                BilingualTopology::Protected { .. } => entry.protected_count += 1,
                BilingualTopology::SingleEventMultiLine { .. }
                | BilingualTopology::DualEventPair { .. }
                | BilingualTopology::DualFilePair { .. } => entry.bilingual_count += 1,
                BilingualTopology::SingleLanguage { .. } => entry.single_lang_count += 1,
                BilingualTopology::NeedsConfirmation { .. } => {}
            }
        }
    }

    let mut recs: Vec<StyleRecommendation> = order
        .into_iter()
        .map(|name| {
            let st = map.remove(&name).unwrap_or_default();
            let active_dialogue = st.dialogue_count.saturating_sub(st.protected_count);
            let bilingual_ratio = if active_dialogue > 0 {
                st.bilingual_count as f32 / active_dialogue as f32
            } else {
                0.0
            };

            let exclude_reason = if st.dialogue_count == 0 {
                Some("No dialogue events".to_string())
            } else if active_dialogue == 0 && st.protected_count > 0 {
                Some("All events are protected effects/signs".to_string())
            } else {
                style_exclusion_reason(&name)
            };

            let recommended = exclude_reason.is_none();
            StyleRecommendation {
                style_name: name,
                event_count: st.event_count,
                dialogue_count: st.dialogue_count,
                protected_count: st.protected_count,
                bilingual_ratio,
                recommended,
                exclude_reason,
            }
        })
        .collect();

    // Fallback: if nothing was recommended but there is at least one active non-protected dialogue style,
    // pick the style with the highest active dialogue count.
    if !recs.iter().any(|r| r.recommended) {
        if let Some(best) = recs
            .iter_mut()
            .filter(|r| r.dialogue_count > r.protected_count)
            .max_by_key(|r| r.dialogue_count - r.protected_count)
        {
            best.recommended = true;
            best.exclude_reason = None;
        }
    }

    recs
}
