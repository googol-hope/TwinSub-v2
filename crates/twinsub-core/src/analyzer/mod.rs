pub mod dual_event;
pub mod lang;
pub mod merge;
pub mod style_recommend;

use crate::diagnostics::{Diagnostic, DiagnosticCode, DiagnosticScope};
use crate::model::ast::{AssDocument, EventKind};
use crate::model::ir::{BilingualTopology, SubtitleDocument};

pub fn analyze_document(ass: AssDocument) -> SubtitleDocument {
    let mut diagnostics = ass.diagnostics.clone();

    // Step 1: Analyze each individual event's inline topology.
    let mut event_topologies: Vec<BilingualTopology> = ass
        .events
        .iter()
        .map(|ev| {
            if ev.kind == EventKind::Comment {
                BilingualTopology::SingleLanguage {
                    lang: crate::model::ir::LanguageTag::Neutral,
                }
            } else if let Some(reason) = &ev.protection {
                diagnostics.push(Diagnostic::info(
                    DiagnosticCode::ProtectedEventPassthrough,
                    DiagnosticScope::Event(ev.id),
                    format!("Event protected and will pass through verbatim ({reason:?})."),
                ));
                BilingualTopology::Protected {
                    reason: reason.clone(),
                }
            } else {
                lang::analyze_event_topology(&ev.segments)
            }
        })
        .collect();

    // Step 2: Recommend dialogue styles (word-boundary filtering).
    let style_recommendations = style_recommend::recommend_styles(&ass, &event_topologies);

    // Step 3: Detect same-file dual-event bilingual pairs.
    let dual_event_pairs =
        dual_event::detect_dual_events(&ass, &style_recommendations, &mut event_topologies);

    for pair in &dual_event_pairs {
        diagnostics.push(Diagnostic::info(
            DiagnosticCode::DualEventPaired,
            DiagnosticScope::Event(pair.zh_event),
            format!(
                "Paired dual-event bilingual cues: ZH event #{} + EN event #{} (overlap {:.0}%).",
                pair.zh_event,
                pair.en_event,
                pair.overlap_ratio * 100.0
            ),
        ));
    }

    for (idx, topo) in event_topologies.iter().enumerate() {
        if let BilingualTopology::NeedsConfirmation { reason } = topo {
            diagnostics.push(Diagnostic::warning(
                DiagnosticCode::NeedsConfirmation,
                DiagnosticScope::Event(ass.events[idx].id),
                format!("Event flagged for manual confirmation ({reason:?})."),
            ));
        }
    }

    // Recompute bilingual ratio now that dual-event pairs are identified.
    let style_recommendations = style_recommend::recommend_styles(&ass, &event_topologies);

    SubtitleDocument {
        ass,
        style_recommendations,
        event_topologies,
        dual_event_pairs,
        diagnostics,
    }
}
