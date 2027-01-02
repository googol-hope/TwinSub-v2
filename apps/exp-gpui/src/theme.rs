use gpui::{Rgba, rgb, rgba};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeMode {
    Dark,
    Light,
}

impl ThemeMode {
    pub fn as_pref_str(self) -> &'static str {
        match self {
            ThemeMode::Dark => "dark",
            ThemeMode::Light => "light",
        }
    }

    pub fn from_pref_str(s: &str) -> Self {
        if s.eq_ignore_ascii_case("light") {
            ThemeMode::Light
        } else {
            ThemeMode::Dark
        }
    }

    pub fn toggle(self) -> Self {
        match self {
            ThemeMode::Dark => ThemeMode::Light,
            ThemeMode::Light => ThemeMode::Dark,
        }
    }

    pub fn is_light(self) -> bool {
        self == ThemeMode::Light
    }
}

#[derive(Debug, Clone, Copy)]
pub struct ThemePalette {
    pub is_light: bool,
    pub bg_app: Rgba,
    pub bg_panel: Rgba,
    pub bg_panel_elevated: Rgba,
    pub bg_input: Rgba,
    pub bg_hover: Rgba,
    pub border_subtle: Rgba,
    pub border_strong: Rgba,
    pub text_primary: Rgba,
    pub text_secondary: Rgba,
    pub text_muted: Rgba,
    pub accent: Rgba,
    pub accent_hover: Rgba,
    pub accent_soft: Rgba,
    pub accent_border: Rgba,
    pub accent_fg: Rgba,
    pub success: Rgba,
    pub success_soft: Rgba,
    pub warning: Rgba,
    pub warning_soft: Rgba,
    pub danger: Rgba,
    pub danger_soft: Rgba,
    pub info: Rgba,
    pub info_soft: Rgba,
    pub violet: Rgba,
    pub violet_soft: Rgba,
}

impl ThemePalette {
    pub fn for_mode(mode: ThemeMode) -> Self {
        match mode {
            ThemeMode::Dark => Self {
                is_light: false,
                bg_app: rgb(0x0B0E14),
                bg_panel: rgb(0x121620),
                bg_panel_elevated: rgb(0x171C28),
                bg_input: rgb(0x0E121B),
                bg_hover: rgb(0x1E2536),
                border_subtle: rgb(0x232938),
                border_strong: rgb(0x343D52),
                text_primary: rgb(0xEEF2F8),
                text_secondary: rgb(0xA6B0C3),
                text_muted: rgb(0x6E788E),
                accent: rgb(0xF59E0B),
                accent_hover: rgb(0xFBBF24),
                accent_soft: rgba(0xF59E0B24),
                accent_border: rgba(0xF59E0B66),
                accent_fg: rgb(0x0B0E14),
                success: rgb(0x34D399),
                success_soft: rgba(0x10B98126),
                warning: rgb(0xFBBF24),
                warning_soft: rgba(0xF59E0B24),
                danger: rgb(0xF87171),
                danger_soft: rgba(0xEF444428),
                info: rgb(0x38BDF8),
                info_soft: rgba(0x0EA5E926),
                violet: rgb(0xA78BFA),
                violet_soft: rgba(0x8B5CF626),
            },
            ThemeMode::Light => Self {
                is_light: true,
                bg_app: rgb(0xF1F5F9),
                bg_panel: rgb(0xFFFFFF),
                bg_panel_elevated: rgb(0xF8FAFC),
                bg_input: rgb(0xEEF2F6),
                bg_hover: rgb(0xE2E8F0),
                border_subtle: rgb(0xE2E8F0),
                border_strong: rgb(0xCBD5E1),
                text_primary: rgb(0x0F172A),
                text_secondary: rgb(0x475569),
                text_muted: rgb(0x64748B),
                accent: rgb(0xD97706),
                accent_hover: rgb(0xB45309),
                accent_soft: rgba(0xF59E0B22),
                accent_border: rgba(0xD9770666),
                accent_fg: rgb(0xFFFFFF),
                success: rgb(0x059669),
                success_soft: rgba(0x10B98122),
                warning: rgb(0xB45309),
                warning_soft: rgba(0xF59E0B24),
                danger: rgb(0xDC2626),
                danger_soft: rgba(0xEF444422),
                info: rgb(0x0284C7),
                info_soft: rgba(0x0EA5E922),
                violet: rgb(0x7C3AED),
                violet_soft: rgba(0x8B5CF622),
            },
        }
    }
}

pub const CINEMA_COLOR_SWATCHES: [&str; 10] = [
    "#FFFFFF", "#E8ECF2", "#FFF4D2", "#FFE14D", "#FFB833", "#FF9200", "#7DD3FC", "#000000",
    "#0B0D12", "#1E293B",
];

pub fn parse_hex_rgb(hex: &str) -> Option<(u8, u8, u8)> {
    let s = hex.trim().strip_prefix('#').unwrap_or(hex.trim());
    if s.len() != 6 || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let r = u8::from_str_radix(&s[0..2], 16).ok()?;
    let g = u8::from_str_radix(&s[2..4], 16).ok()?;
    let b = u8::from_str_radix(&s[4..6], 16).ok()?;
    Some((r, g, b))
}

pub fn rgb_to_hex(r: u8, g: u8, b: u8) -> String {
    format!("#{r:02X}{g:02X}{b:02X}")
}

pub fn hex_to_rgb(hex: &str) -> Rgba {
    let (r, g, b) = parse_hex_rgb(hex).unwrap_or((255, 255, 255));
    let val = ((r as u32) << 16) | ((g as u32) << 8) | (b as u32);
    rgb(val)
}

pub fn hex_with_opacity(hex: &str, opacity: f32) -> Rgba {
    let (r, g, b) = parse_hex_rgb(hex).unwrap_or((0, 0, 0));
    let a = (opacity.clamp(0.0, 1.0) * 255.0).round() as u32;
    let val = ((r as u32) << 24) | ((g as u32) << 16) | ((b as u32) << 8) | a;
    rgba(val)
}

pub fn is_dark_hex(hex: &str) -> bool {
    let (r, g, b) = parse_hex_rgb(hex).unwrap_or((255, 255, 255));
    let luma = 0.299 * (r as f32) + 0.587 * (g as f32) + 0.114 * (b as f32);
    luma < 140.0
}

pub fn rgb_to_hsv(r: u8, g: u8, b: u8) -> (f32, f32, f32) {
    let rf = r as f32 / 255.0;
    let gf = g as f32 / 255.0;
    let bf = b as f32 / 255.0;
    let max = rf.max(gf).max(bf);
    let min = rf.min(gf).min(bf);
    let delta = max - min;

    let h = if delta < 1e-5 {
        0.0
    } else if (max - rf).abs() < 1e-5 {
        60.0 * (((gf - bf) / delta).rem_euclid(6.0))
    } else if (max - gf).abs() < 1e-5 {
        60.0 * (((bf - rf) / delta) + 2.0)
    } else {
        60.0 * (((rf - gf) / delta) + 4.0)
    };
    let s = if max < 1e-5 { 0.0 } else { delta / max };
    (h.rem_euclid(360.0), s.clamp(0.0, 1.0), max.clamp(0.0, 1.0))
}

pub fn hsv_to_rgb(h: f32, s: f32, v: f32) -> (u8, u8, u8) {
    let h = h.rem_euclid(360.0);
    let s = s.clamp(0.0, 1.0);
    let v = v.clamp(0.0, 1.0);
    let c = v * s;
    let x = c * (1.0 - (((h / 60.0).rem_euclid(2.0)) - 1.0).abs());
    let m = v - c;
    let (rp, gp, bp) = match h as u32 {
        0..=59 => (c, x, 0.0),
        60..=119 => (x, c, 0.0),
        120..=179 => (0.0, c, x),
        180..=239 => (0.0, x, c),
        240..=299 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    (
        ((rp + m) * 255.0).round().clamp(0.0, 255.0) as u8,
        ((gp + m) * 255.0).round().clamp(0.0, 255.0) as u8,
        ((bp + m) * 255.0).round().clamp(0.0, 255.0) as u8,
    )
}

/// Exact parity with `apps/desktop/src/lib/fontGroups.ts`.
pub fn is_likely_cjk_font(name: &str) -> bool {
    if name.chars().any(|c| ('\u{4E00}'..='\u{9FFF}').contains(&c)) {
        return true;
    }
    let lower = name.to_ascii_lowercase();
    const KEYWORDS: &[&str] = &[
        "yahei",
        "simhei",
        "simsun",
        "kaiti",
        "fangsong",
        "dengxian",
        "jhenghei",
        "mingliu",
        "pingfang",
        "hiragino",
        "source han",
        "noto sans sc",
        "noto serif sc",
        "noto sans tc",
        "noto sans cjk",
        "noto serif cjk",
        "heiti",
        "songti",
        "lxgw",
        "harmonyos",
        "alibaba",
        "mi sans",
        "misans",
        "sarasa",
        "wenquanyi",
        "wqy",
        "yu gothic",
        "meiryo",
        "malgun",
        "cjk",
    ];
    KEYWORDS.iter().any(|kw| lower.contains(kw))
}

pub fn pick_fallback_font(missing: &str, system_fonts: &[String]) -> String {
    let preferred: &[&str] = if is_likely_cjk_font(missing) {
        &[
            "Microsoft YaHei",
            "PingFang SC",
            "Noto Sans CJK SC",
            "SimHei",
        ]
    } else {
        &["Arial", "Inter", "Helvetica Neue", "Segoe UI"]
    };
    for p in preferred {
        if let Some(hit) = system_fonts.iter().find(|f| f.eq_ignore_ascii_case(p)) {
            return hit.clone();
        }
    }
    system_fonts
        .first()
        .cloned()
        .unwrap_or_else(|| "Arial".to_string())
}
