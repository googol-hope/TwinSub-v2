use std::collections::{BTreeSet, HashSet};

use fontdb::Database;

/// System font family index supporting English & localized CJK family names
/// (e.g. `Microsoft YaHei` <-> `微软雅黑`) and hot refresh without app restart.
#[derive(Debug, Clone)]
pub struct SystemFontIndex {
    normalized_families: HashSet<String>,
    display_families: Vec<String>,
}

impl SystemFontIndex {
    pub fn load_system() -> Self {
        let mut db = Database::new();
        db.load_system_fonts();
        Self::from_db(&db)
    }

    pub fn refresh(&mut self) {
        *self = Self::load_system();
    }

    fn from_db(db: &Database) -> Self {
        let mut normalized_families = HashSet::new();
        let mut display_set = BTreeSet::new();

        for face in db.faces() {
            for (name, _) in &face.families {
                let trimmed = name.trim();
                if !trimmed.is_empty() {
                    normalized_families.insert(normalize_font_name(trimmed));
                    display_set.insert(trimmed.to_string());
                }
            }
        }

        // Common localized alias pairs (Windows/macOS/Linux).
        for &(en, zh) in KNOWN_FONT_ALIASES {
            let en_n = normalize_font_name(en);
            let zh_n = normalize_font_name(zh);
            if normalized_families.contains(&en_n) || normalized_families.contains(&zh_n) {
                normalized_families.insert(en_n);
                normalized_families.insert(zh_n);
            }
        }

        Self {
            normalized_families,
            display_families: display_set.into_iter().collect(),
        }
    }

    pub fn has_font(&self, family: &str) -> bool {
        let norm = normalize_font_name(family);
        if norm.is_empty() {
            return true;
        }
        let stripped = norm.strip_prefix('@').unwrap_or(&norm);
        self.normalized_families.contains(stripped)
    }

    pub fn find_missing_fonts(&self, requested: &[String]) -> Vec<String> {
        let mut seen = HashSet::new();
        let mut missing = Vec::new();
        for name in requested {
            let trimmed = name.trim();
            if trimmed.is_empty() {
                continue;
            }
            let key = normalize_font_name(trimmed);
            if seen.insert(key) && !self.has_font(trimmed) {
                missing.push(trimmed.to_string());
            }
        }
        missing
    }

    pub fn list_families(&self) -> &[String] {
        &self.display_families
    }
}

fn normalize_font_name(name: &str) -> String {
    name.trim().to_lowercase()
}

const KNOWN_FONT_ALIASES: &[(&str, &str)] = &[
    ("Microsoft YaHei", "微软雅黑"),
    ("Microsoft YaHei UI", "微软雅黑 UI"),
    ("Microsoft JhengHei", "微軟正黑體"),
    ("SimHei", "黑体"),
    ("SimSun", "宋体"),
    ("NSimSun", "新宋体"),
    ("FangSong", "仿宋"),
    ("KaiTi", "楷体"),
    ("DengXian", "等线"),
    ("PingFang SC", "苹方-简"),
    ("PingFang TC", "苹方-繁"),
    ("Hiragino Sans GB", "冬青黑体简体中文"),
    ("Source Han Sans SC", "思源黑体"),
    ("Source Han Serif SC", "思源宋体"),
    ("Noto Sans CJK SC", "Noto Sans SC"),
    ("Noto Serif CJK SC", "Noto Serif SC"),
];

/// Extract requested font names from `[V4+ Styles]` definitions and inline `\fn` overrides.
pub fn extract_requested_fonts_from_ass(ass_text: &str) -> Vec<String> {
    let mut fonts = Vec::new();
    let mut seen = HashSet::new();
    let mut in_styles = false;
    let mut in_events = false;
    let mut font_col: Option<usize> = Some(1);
    let mut text_col: Option<usize> = Some(9);

    let mut push_unique = |raw: &str| {
        let name = raw.trim().trim_start_matches('@');
        if !name.is_empty() {
            let key = normalize_font_name(name);
            if seen.insert(key) {
                fonts.push(name.to_string());
            }
        }
    };

    for line in ass_text.lines() {
        let t = line.trim();
        if t.starts_with('[') && t.ends_with(']') {
            let lower = t.to_ascii_lowercase();
            in_styles = lower == "[v4+ styles]" || lower == "[v4 styles]";
            in_events = lower == "[events]";
            continue;
        }
        if in_styles {
            if let Some(rest) = strip_prefix_ci(t, "Format:") {
                font_col = rest
                    .split(',')
                    .position(|c| c.trim().eq_ignore_ascii_case("fontname"));
            } else if let Some(rest) = strip_prefix_ci(t, "Style:") {
                if let Some(idx) = font_col {
                    if let Some(f) = rest.split(',').nth(idx) {
                        push_unique(f);
                    }
                }
            }
        } else if in_events {
            if let Some(rest) = strip_prefix_ci(t, "Format:") {
                text_col = rest
                    .split(',')
                    .position(|c| c.trim().eq_ignore_ascii_case("text"));
            } else if let Some(rest) = strip_prefix_ci(t, "Dialogue:") {
                if let Some(idx) = text_col {
                    if let Some(txt) = rest.splitn(idx + 1, ',').nth(idx) {
                        extract_inline_fn_tags(txt, &mut push_unique);
                    }
                }
            }
        }
    }

    fonts
}

fn strip_prefix_ci<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    s.get(..prefix.len())
        .is_some_and(|head| head.eq_ignore_ascii_case(prefix))
        .then(|| &s[prefix.len()..])
}

fn extract_inline_fn_tags(text: &str, mut push: impl FnMut(&str)) {
    let mut rest = text;
    while let Some(open) = rest.find('{') {
        let after = &rest[open + 1..];
        let Some(close) = after.find('}') else {
            break;
        };
        let block = &after[..close];
        let mut cursor = block;
        while let Some(bs) = cursor.find('\\') {
            let tag_body = &cursor[bs + 1..];
            let next_bs = tag_body.find('\\').unwrap_or(tag_body.len());
            let tok = &tag_body[..next_bs];
            if tok.len() > 2 && tok.get(..2).is_some_and(|head| head.eq_ignore_ascii_case("fn")) {
                push(&tok[2..]);
            }
            cursor = &tag_body[next_bs..];
        }
        rest = &after[close + 1..];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extract_requested_fonts_handles_cjk_tags_without_panic() {
        let ass = "\
[Script Info]
ScriptType: v4.00+

[V4+ Styles]
Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding
中文注释: 这行不应该 panic
Style: Default,Microsoft YaHei,46,&H00FFFFFF,&H000000FF,&H00000000,&H80000000,0,0,0,0,100,100,0,0,1,2,1,2,40,40,40,1

[Events]
Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text
注释: 多字节前缀测试
Dialogue: 0,0:00:00.00,0:00:02.00,Default,,0,0,0,,{\\特效}你好{\\fn微软雅黑}世界{\\fnArial}EN{\\风}尾
";
        let fonts = extract_requested_fonts_from_ass(ass);
        assert_eq!(fonts, vec!["Microsoft YaHei", "微软雅黑", "Arial"]);
    }

    #[test]
    fn strip_prefix_ci_handles_multibyte_boundaries() {
        assert_eq!(strip_prefix_ci("特效字幕", "Style:"), None);
        assert_eq!(strip_prefix_ci("风", "fn"), None);
        assert_eq!(strip_prefix_ci("STYLE: Default", "Style:"), Some(" Default"));
    }
}
