use std::collections::{HashMap, HashSet};

use crate::model::ast::{EventKind, STANDARD_EVENTS_FORMAT, STANDARD_V4PLUS_STYLES_FORMAT};
use crate::model::ir::SubtitleDocument;
use crate::model::preset::PresetV2;
use crate::model::time::Centiseconds;
use crate::transformer::{
    ConvertOptions, ConvertStats, build_twinsub_styles, find_dominant_style,
    transform_single_event_lines,
};

#[derive(Debug, Clone)]
pub struct MicroAssResult {
    pub ass_text: String,
    pub active_event_ids: Vec<usize>,
    pub byte_len: usize,
}

/// Build a compact (< 2KB typical) Micro-ASS document containing ONLY the active events
/// overlapping `timestamp` (1–3 overlapping dialogues), reusing the exact same transformation
/// helpers as full export so preview Dialogue lines are byte-for-byte identical.
pub fn build_micro_ass_at_time(
    doc: &SubtitleDocument,
    timestamp: Centiseconds,
    preset: &PresetV2,
    options: &ConvertOptions,
) -> MicroAssResult {
    let active_indices: Vec<usize> = doc
        .ass
        .events
        .iter()
        .enumerate()
        .filter(|(_, ev)| ev.kind == EventKind::Dialogue && ev.time.contains(timestamp))
        .map(|(idx, _)| idx)
        .collect();

    build_micro_ass_for_indices(doc, &active_indices, preset, options)
}

/// Build a Micro-ASS document centered on a specific `event_id` (includes all events overlapping its midpoint).
pub fn build_micro_ass_for_event(
    doc: &SubtitleDocument,
    event_id: usize,
    preset: &PresetV2,
    options: &ConvertOptions,
) -> Option<MicroAssResult> {
    let ev = doc.ass.find_event(event_id)?;
    let mid = Centiseconds(ev.time.start.0 + ev.time.duration_cs() / 2);
    let mut result = build_micro_ass_at_time(doc, mid, preset, options);
    if !result.active_event_ids.contains(&event_id) {
        if let Some(pos) = doc.ass.events.iter().position(|e| e.id == event_id) {
            result = build_micro_ass_for_indices(doc, &[pos], preset, options);
        }
    }
    Some(result)
}

fn build_micro_ass_for_indices(
    doc: &SubtitleDocument,
    active_indices: &[usize],
    preset: &PresetV2,
    options: &ConvertOptions,
) -> MicroAssResult {
    let scaled = preset.scaled_to(doc.ass.play_res.effective_x, doc.ass.play_res.effective_y);
    let output_mode = options
        .output_mode_override
        .unwrap_or(scaled.layout.output_mode);

    let selected_styles: HashSet<String> = match &options.selected_styles {
        Some(list) => list.iter().cloned().collect(),
        None => doc.recommended_style_names().into_iter().collect(),
    };
    let dominant_style = find_dominant_style(&doc.ass, &selected_styles);
    let (twinsub_styles, base_is_zh) = build_twinsub_styles(&scaled, output_mode);

    let mut merge_partner_for_event: HashMap<usize, usize> = HashMap::new();
    let mut skip_merged_partner: HashSet<usize> = HashSet::new();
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

    let mut needed_orig_styles: HashSet<&str> = HashSet::new();
    let mut stats = ConvertStats::default();
    let mut event_lines: Vec<String> = Vec::new();
    let mut active_event_ids: Vec<usize> = Vec::new();

    for &idx in active_indices {
        let ev = &doc.ass.events[idx];
        active_event_ids.push(ev.id);
        needed_orig_styles.insert(&ev.style_name);
        let partner = merge_partner_for_event
            .get(&ev.id)
            .map(|&p| &doc.ass.events[p]);
        let skip = skip_merged_partner.contains(&ev.id);
        let lines = transform_single_event_lines(
            doc,
            idx,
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
        event_lines.extend(lines);
    }

    let mut out = Vec::new();
    out.push("[Script Info]".to_string());
    out.push("ScriptType: v4.00+".to_string());
    out.push("WrapStyle: 0".to_string());
    out.push("ScaledBorderAndShadow: yes".to_string());
    out.push(format!("PlayResX: {}", doc.ass.play_res.effective_x));
    out.push(format!("PlayResY: {}", doc.ass.play_res.effective_y));
    out.push(String::new());

    out.push("[V4+ Styles]".to_string());
    out.push(STANDARD_V4PLUS_STYLES_FORMAT.to_string());
    for st in &doc.ass.styles {
        if needed_orig_styles.contains(st.name.as_str()) {
            out.push(
                st.raw_line
                    .as_ref()
                    .map(|r| r.raw.clone())
                    .unwrap_or_else(|| st.to_ass_line()),
            );
        }
    }
    for ts in &twinsub_styles {
        out.push(ts.to_ass_line());
    }
    out.push(String::new());

    out.push("[Events]".to_string());
    out.push(STANDARD_EVENTS_FORMAT.to_string());
    out.extend(event_lines);

    let mut ass_text = out.join("\n");
    ass_text.push('\n');
    let byte_len = ass_text.len();

    MicroAssResult {
        ass_text,
        active_event_ids,
        byte_len,
    }
}
