use crate::model::ast::InlineSegment;
use crate::model::ir::{BilingualTopology, ConfirmationReason, LanguageTag};

/// Split an event's segments into physical lines separated by `HardBreak` or `SoftBreak`.
pub fn split_segments_into_lines(segments: &[InlineSegment]) -> Vec<Vec<InlineSegment>> {
    let mut lines = vec![Vec::new()];
    for seg in segments {
        match seg {
            InlineSegment::HardBreak | InlineSegment::SoftBreak => {
                lines.push(Vec::new());
            }
            other => {
                lines.last_mut().unwrap().push(other.clone());
            }
        }
    }
    lines
}

/// Extract visible text of a physical line (stripping override blocks).
pub fn line_visible_text(line: &[InlineSegment]) -> String {
    let mut out = String::new();
    for seg in line {
        match seg {
            InlineSegment::Text(s) => out.push_str(s),
            InlineSegment::HardSpace => out.push(' '),
            InlineSegment::HardBreak | InlineSegment::SoftBreak => out.push('\n'),
            InlineSegment::OverrideBlock(_) => {}
        }
    }
    out
}

pub fn is_cjk_scalar(ch: char) -> bool {
    let u = ch as u32;
    matches!(
        u,
        0x3400..=0x4DBF   // CJK Unified Ideographs Extension A
        | 0x4E00..=0x9FFF // CJK Unified Ideographs
        | 0xF900..=0xFAFF // CJK Compatibility Ideographs
        | 0x20000..=0x2A6DF // Extension B
        | 0x2A700..=0x2B73F // Extension C
        | 0x2B740..=0x2B81F // Extension D
        | 0x2B820..=0x2CEAF // Extension E
        | 0x2CEB0..=0x2EBEF // Extension F
        | 0x2F800..=0x2FA1F // CJK Compatibility Ideographs Supplement
        | 0x30000..=0x3134F // Extension G
        | 0x31350..=0x323AF // Extension H/I
    )
}

pub fn is_cjk_punctuation(ch: char) -> bool {
    matches!(
        ch,
        '，' | '。'
            | '、'
            | '；'
            | '：'
            | '？'
            | '！'
            | '“'
            | '”'
            | '‘'
            | '’'
            | '（'
            | '）'
            | '《'
            | '》'
            | '【'
            | '】'
            | '—'
            | '…'
            | '·'
            | '「'
            | '」'
            | '『'
            | '』'
    )
}

pub fn is_latin_letter(ch: char) -> bool {
    ch.is_ascii_alphabetic() || matches!(ch as u32, 0x00C0..=0x00D6 | 0x00D8..=0x00F6 | 0x00F8..=0x024F)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct LineStats {
    cjk: usize,
    cjk_punct: usize,
    latin: usize,
    latin_words: usize,
}

fn measure_text(text: &str) -> LineStats {
    let mut cjk = 0usize;
    let mut cjk_punct = 0usize;
    let mut latin = 0usize;
    let mut latin_words = 0usize;
    let mut in_word = false;

    for ch in text.chars() {
        if is_cjk_scalar(ch) {
            cjk += 1;
            in_word = false;
        } else if is_cjk_punctuation(ch) {
            cjk_punct += 1;
            in_word = false;
        } else if is_latin_letter(ch) {
            latin += 1;
            if !in_word {
                latin_words += 1;
                in_word = true;
            }
        } else if ch == '\'' || ch == '’' {
            // Keep contractions like "Don't" as one word.
        } else {
            in_word = false;
        }
    }

    LineStats {
        cjk,
        cjk_punct,
        latin,
        latin_words,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RawLineClass {
    Neutral,
    Chinese,
    MixedPreferChinese,
    MixedPreferEnglish,
    English,
    SingleWordLatin,
    Unknown,
}

fn classify_single_line_raw(text: &str) -> RawLineClass {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return RawLineClass::Neutral;
    }

    let stats = measure_text(trimmed);
    if stats.cjk == 0 && stats.latin == 0 {
        return RawLineClass::Neutral;
    }

    if stats.cjk > 0 && stats.latin == 0 {
        return RawLineClass::Chinese;
    }

    if stats.cjk > 0 && stats.latin > 0 {
        // Mixed CJK + Latin: e.g. "AI、GPT 和 API 都很好用"
        if stats.cjk >= 2 || (stats.cjk >= 1 && stats.cjk_punct > 0) {
            return RawLineClass::MixedPreferChinese;
        }
        if stats.latin_words >= 3 && stats.cjk == 1 && stats.cjk_punct == 0 {
            return RawLineClass::MixedPreferEnglish;
        }
        return RawLineClass::Unknown;
    }

    // Pure Latin line.
    if stats.latin_words >= 2 {
        RawLineClass::English
    } else {
        // Single-word or single-letter Latin (e.g. "Yes.", "No!", "I", "John", "Don't").
        // Promoted to English when paired with a Chinese line in the same event;
        // stays conservative (`Unknown`) when standalone.
        RawLineClass::SingleWordLatin
    }
}

/// Classify a single standalone line of visible text.
pub fn classify_line(text: &str) -> LanguageTag {
    match classify_single_line_raw(text) {
        RawLineClass::Neutral => LanguageTag::Neutral,
        RawLineClass::Chinese => LanguageTag::Chinese,
        RawLineClass::MixedPreferChinese => LanguageTag::MixedPreferChinese,
        RawLineClass::MixedPreferEnglish => LanguageTag::MixedPreferEnglish,
        RawLineClass::English => LanguageTag::English,
        RawLineClass::SingleWordLatin | RawLineClass::Unknown => LanguageTag::Unknown,
    }
}

/// Classify a single physical line with awareness of sibling lines in the same event.
pub fn classify_event_lines(lines: &[String]) -> Vec<LanguageTag> {
    let raw: Vec<RawLineClass> = lines.iter().map(|s| classify_single_line_raw(s)).collect();
    let has_chinese = raw
        .iter()
        .any(|c| matches!(c, RawLineClass::Chinese | RawLineClass::MixedPreferChinese));

    raw.into_iter()
        .map(|c| match c {
            RawLineClass::Neutral => LanguageTag::Neutral,
            RawLineClass::Chinese => LanguageTag::Chinese,
            RawLineClass::MixedPreferChinese => LanguageTag::MixedPreferChinese,
            RawLineClass::MixedPreferEnglish => LanguageTag::MixedPreferEnglish,
            RawLineClass::English => LanguageTag::English,
            RawLineClass::SingleWordLatin => {
                if has_chinese {
                    LanguageTag::English
                } else {
                    LanguageTag::Unknown
                }
            }
            RawLineClass::Unknown => LanguageTag::Unknown,
        })
        .collect()
}

/// Count visible alphanumeric/CJK characters (for reference extraction weighting).
pub fn count_visible_alnum_chars(text: &str) -> usize {
    text.chars()
        .filter(|&ch| is_cjk_scalar(ch) || ch.is_alphanumeric())
        .count()
}

/// Analyze a single non-protected event's bilingual topology from its inline segments.
pub fn analyze_event_topology(segments: &[InlineSegment]) -> BilingualTopology {
    let phys_lines = split_segments_into_lines(segments);
    let visible_lines: Vec<String> = phys_lines.iter().map(|l| line_visible_text(l)).collect();
    let tags = classify_event_lines(&visible_lines);

    let mut non_neutral: Vec<(usize, LanguageTag)> = Vec::new();
    for (idx, &tag) in tags.iter().enumerate() {
        if tag != LanguageTag::Neutral {
            non_neutral.push((idx, tag));
        }
    }

    if non_neutral.is_empty() {
        return BilingualTopology::SingleLanguage {
            lang: LanguageTag::Neutral,
        };
    }

    let mut chinese_lines = Vec::new();
    let mut english_lines = Vec::new();
    let mut has_unknown = false;

    for &(idx, tag) in &non_neutral {
        if tag.is_chinese_side() {
            chinese_lines.push(idx);
        } else if tag.is_english_side() {
            english_lines.push(idx);
        } else {
            has_unknown = true;
        }
    }

    // If single line or all lines share one side.
    if chinese_lines.is_empty() && english_lines.is_empty() {
        return BilingualTopology::SingleLanguage {
            lang: LanguageTag::Unknown,
        };
    }
    if english_lines.is_empty() && !has_unknown {
        let lang = if tags.iter().any(|t| *t == LanguageTag::MixedPreferChinese) {
            LanguageTag::MixedPreferChinese
        } else {
            LanguageTag::Chinese
        };
        return BilingualTopology::SingleLanguage { lang };
    }
    if chinese_lines.is_empty() && !has_unknown {
        let lang = if tags.iter().any(|t| *t == LanguageTag::MixedPreferEnglish) {
            LanguageTag::MixedPreferEnglish
        } else {
            LanguageTag::English
        };
        return BilingualTopology::SingleLanguage { lang };
    }

    if has_unknown {
        return BilingualTopology::NeedsConfirmation {
            reason: ConfirmationReason::AmbiguousLanguage,
        };
    }

    // Both Chinese and English lines exist: count language side transitions.
    let mut transitions = 0usize;
    let mut prev_is_zh = non_neutral[0].1.is_chinese_side();
    for &(_, tag) in &non_neutral[1..] {
        let cur_is_zh = tag.is_chinese_side();
        if cur_is_zh != prev_is_zh {
            transitions += 1;
            prev_is_zh = cur_is_zh;
        }
    }

    if transitions == 1 {
        let source_chinese_first = non_neutral[0].1.is_chinese_side();
        BilingualTopology::SingleEventMultiLine {
            chinese_lines,
            english_lines,
            source_chinese_first,
        }
    } else {
        // Interleaved e.g. ZH -> EN -> ZH: stay conservative and surface for confirmation.
        BilingualTopology::NeedsConfirmation {
            reason: ConfirmationReason::MultipleLanguageSwitches,
        }
    }
}
