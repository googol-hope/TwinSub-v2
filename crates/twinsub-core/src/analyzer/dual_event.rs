use std::collections::{HashMap, HashSet};

use crate::model::ast::{AssDocument, EventKind};
use crate::model::ir::{
    BilingualTopology, ConfirmationReason, DualEventPairInfo, LanguageTag, StyleRecommendation,
};

pub const DUAL_EVENT_TOLERANCE_CS: u32 = 15; // 150ms
pub const DUAL_EVENT_MIN_OVERLAP_RATIO: f32 = 0.75;

/// Detect same-file dual-event bilingual pairs among selected, non-protected single-language dialogues.
///
/// Sweep-line with strict guards:
/// - Complementary language (`Chinese`/`MixedPreferChinese` paired with `English`/`MixedPreferEnglish`).
/// - Either strong endpoint alignment (`|ds| <= 15cs && |de| <= 15cs`)
///   OR high overlap (`overlap_ratio >= 0.75 && |ds| <= 15cs`).
/// - Ambiguous 1-to-N overlaps are flagged as `NeedsConfirmation` instead of guessed.
pub fn detect_dual_events(
    doc: &AssDocument,
    style_recs: &[StyleRecommendation],
    topologies: &mut [BilingualTopology],
) -> Vec<DualEventPairInfo> {
    let allowed_styles: HashSet<&str> = style_recs
        .iter()
        .filter(|r| r.recommended)
        .map(|r| r.style_name.as_str())
        .collect();

    #[derive(Clone, Copy)]
    struct Candidate {
        idx: usize,
        id: usize,
        is_zh: bool,
    }

    let mut candidates: Vec<Candidate> = Vec::new();
    for (idx, ev) in doc.events.iter().enumerate() {
        if ev.kind != EventKind::Dialogue || ev.protection.is_some() {
            continue;
        }
        if !allowed_styles.contains(ev.style_name.as_str()) {
            continue;
        }
        if let BilingualTopology::SingleLanguage { lang } = topologies[idx] {
            if lang.is_chinese_side() {
                candidates.push(Candidate {
                    idx,
                    id: ev.id,
                    is_zh: true,
                });
            } else if lang.is_english_side() {
                candidates.push(Candidate {
                    idx,
                    id: ev.id,
                    is_zh: false,
                });
            }
        }
    }

    candidates.sort_by_key(|c| (doc.events[c.idx].time.start, doc.events[c.idx].time.end, c.id));

    // Build candidate edges between complementary ZH and EN events.
    let mut adj: HashMap<usize, Vec<(usize, f32, u32)>> = HashMap::new(); // cand_pos -> (other_pos, overlap_ratio, start_diff)

    for i in 0..candidates.len() {
        let a = candidates[i];
        let ta = &doc.events[a.idx].time;
        for j in (i + 1)..candidates.len() {
            let b = candidates[j];
            let tb = &doc.events[b.idx].time;
            // Sweep-line early stop: no further event can start within tolerance.
            if tb.start.0 > ta.end.0.saturating_add(DUAL_EVENT_TOLERANCE_CS)
                && tb.start.0 > ta.start.0.saturating_add(DUAL_EVENT_TOLERANCE_CS)
            {
                break;
            }
            if a.is_zh == b.is_zh {
                continue;
            }

            let ds = ta.start.abs_diff(tb.start);
            let de = ta.end.abs_diff(tb.end);
            let ratio = ta.overlap_ratio(tb);

            let strong_align = ds <= DUAL_EVENT_TOLERANCE_CS && de <= DUAL_EVENT_TOLERANCE_CS;
            let high_overlap = ratio >= DUAL_EVENT_MIN_OVERLAP_RATIO && ds <= DUAL_EVENT_TOLERANCE_CS;

            if strong_align || high_overlap {
                adj.entry(i).or_default().push((j, ratio, ds));
                adj.entry(j).or_default().push((i, ratio, ds));
            }
        }
    }

    let mut matched: HashSet<usize> = HashSet::new();
    let mut ambiguous: HashSet<usize> = HashSet::new();
    let mut pairs: Vec<DualEventPairInfo> = Vec::new();

    // Mark nodes involved in 1-to-N conflicts as ambiguous.
    for (&pos, neighbors) in &adj {
        if neighbors.len() > 1 {
            ambiguous.insert(pos);
            for &(n, _, _) in neighbors {
                ambiguous.insert(n);
            }
        }
    }

    for (&pos, neighbors) in &adj {
        if ambiguous.contains(&pos) || matched.contains(&pos) {
            continue;
        }
        if neighbors.len() == 1 {
            let (other, ratio, _) = neighbors[0];
            if ambiguous.contains(&other) || matched.contains(&other) {
                continue;
            }
            matched.insert(pos);
            matched.insert(other);

            let (zh_cand, en_cand) = if candidates[pos].is_zh {
                (candidates[pos], candidates[other])
            } else {
                (candidates[other], candidates[pos])
            };

            pairs.push(DualEventPairInfo {
                zh_event: zh_cand.id,
                en_event: en_cand.id,
                overlap_ratio: ratio,
            });
            topologies[zh_cand.idx] = BilingualTopology::DualEventPair {
                zh_event: zh_cand.id,
                en_event: en_cand.id,
                overlap_ratio: ratio,
            };
            topologies[en_cand.idx] = BilingualTopology::DualEventPair {
                zh_event: zh_cand.id,
                en_event: en_cand.id,
                overlap_ratio: ratio,
            };
        }
    }

    for pos in ambiguous {
        let idx = candidates[pos].idx;
        if let BilingualTopology::SingleLanguage { lang } = topologies[idx] {
            if lang != LanguageTag::Neutral {
                topologies[idx] = BilingualTopology::NeedsConfirmation {
                    reason: ConfirmationReason::OverlappingDualAmbiguity,
                };
            }
        }
    }

    pairs.sort_by_key(|p| {
        let start = doc
            .find_event(p.zh_event)
            .map(|e| e.time.start)
            .unwrap_or_default();
        (start, p.zh_event)
    });
    pairs
}
