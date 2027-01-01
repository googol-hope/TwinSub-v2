use serde::{Deserialize, Serialize};

use crate::diagnostics::CoreError;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RgbaColor {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    /// Intuitive alpha: 0 = fully transparent, 255 = fully opaque.
    /// Converted to ASS inverted alpha via `255 - a`.
    pub a: u8,
}

impl RgbaColor {
    pub const fn new(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    pub fn from_hex_and_opacity(hex: &str, opacity: f32) -> Result<Self, CoreError> {
        let cleaned = hex.trim().trim_start_matches('#');
        let (r, g, b, base_a) = match cleaned.len() {
            3 => {
                let r = u8::from_str_radix(&cleaned[0..1], 16)
                    .map_err(|_| CoreError::InvalidInput(format!("Invalid hex color: {hex}")))?;
                let g = u8::from_str_radix(&cleaned[1..2], 16)
                    .map_err(|_| CoreError::InvalidInput(format!("Invalid hex color: {hex}")))?;
                let b = u8::from_str_radix(&cleaned[2..3], 16)
                    .map_err(|_| CoreError::InvalidInput(format!("Invalid hex color: {hex}")))?;
                (r * 17, g * 17, b * 17, 255)
            }
            6 => {
                let r = u8::from_str_radix(&cleaned[0..2], 16)
                    .map_err(|_| CoreError::InvalidInput(format!("Invalid hex color: {hex}")))?;
                let g = u8::from_str_radix(&cleaned[2..4], 16)
                    .map_err(|_| CoreError::InvalidInput(format!("Invalid hex color: {hex}")))?;
                let b = u8::from_str_radix(&cleaned[4..6], 16)
                    .map_err(|_| CoreError::InvalidInput(format!("Invalid hex color: {hex}")))?;
                (r, g, b, 255)
            }
            8 => {
                let r = u8::from_str_radix(&cleaned[0..2], 16)
                    .map_err(|_| CoreError::InvalidInput(format!("Invalid hex color: {hex}")))?;
                let g = u8::from_str_radix(&cleaned[2..4], 16)
                    .map_err(|_| CoreError::InvalidInput(format!("Invalid hex color: {hex}")))?;
                let b = u8::from_str_radix(&cleaned[4..6], 16)
                    .map_err(|_| CoreError::InvalidInput(format!("Invalid hex color: {hex}")))?;
                let a = u8::from_str_radix(&cleaned[6..8], 16)
                    .map_err(|_| CoreError::InvalidInput(format!("Invalid hex color: {hex}")))?;
                (r, g, b, a)
            }
            _ => {
                return Err(CoreError::InvalidInput(format!(
                    "Invalid hex color length: {hex}"
                )));
            }
        };
        let op = opacity.clamp(0.0, 1.0);
        let a = ((base_a as f32 / 255.0) * op * 255.0).round() as u8;
        Ok(Self { r, g, b, a })
    }

    pub fn from_rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }

    pub fn with_opacity(mut self, opacity: f32) -> Self {
        self.a = (opacity.clamp(0.0, 1.0) * 255.0).round() as u8;
        self
    }

    /// ASS inverted alpha: `0x00` = opaque, `0xFF` = transparent.
    pub fn ass_alpha(&self) -> u8 {
        255 - self.a
    }

    /// Intuitive opacity in `0.0..=1.0` (`1.0` = opaque, `0.0` = transparent).
    pub fn opacity(&self) -> f32 {
        self.a as f32 / 255.0
    }

    pub fn to_rgb(&self) -> (u8, u8, u8) {
        (self.r, self.g, self.b)
    }

    pub fn to_bgr(&self) -> (u8, u8, u8) {
        (self.b, self.g, self.r)
    }

    pub fn to_hex(&self) -> String {
        format!("#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
    }

    /// Format for `[V4+ Styles]`: `&HAABBGGRR`
    pub fn to_ass_style_color(&self) -> String {
        format!(
            "&H{:02X}{:02X}{:02X}{:02X}",
            self.ass_alpha(),
            self.b,
            self.g,
            self.r
        )
    }

    /// Format for inline `\c` / `\1c` / `\3c` / `\4c`: `&HBBGGRR&`
    pub fn to_ass_inline_bgr(&self) -> String {
        format!("&H{:02X}{:02X}{:02X}&", self.b, self.g, self.r)
    }

    /// Format for inline `\alpha` / `\1a` / `\3a` / `\4a`: `&HAA&`
    pub fn to_ass_inline_alpha(&self) -> String {
        format!("&H{:02X}&", self.ass_alpha())
    }
}

pub fn format_ass_inline_bgr(bgr: (u8, u8, u8)) -> String {
    format!("&H{:02X}{:02X}{:02X}&", bgr.0, bgr.1, bgr.2)
}

pub fn format_ass_inline_alpha(ass_alpha: u8) -> String {
    format!("&H{:02X}&", ass_alpha)
}

pub fn bgr_to_hex(bgr: (u8, u8, u8)) -> String {
    format!("#{:02X}{:02X}{:02X}", bgr.2, bgr.1, bgr.0)
}

pub fn opacity_to_ass_alpha(opacity: f32) -> u8 {
    let a = (opacity.clamp(0.0, 1.0) * 255.0).round() as u8;
    255 - a
}

pub fn ass_alpha_to_opacity(ass_alpha: u8) -> f32 {
    (255 - ass_alpha) as f32 / 255.0
}

fn strip_ass_hex_prefix(s: &str) -> &str {
    let mut t = s.trim();
    if let Some(rest) = t.strip_prefix("&H").or_else(|| t.strip_prefix("&h")) {
        t = rest;
    } else if let Some(rest) = t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) {
        t = rest;
    } else if let Some(rest) = t.strip_prefix('&') {
        t = rest;
    }
    t.trim_end_matches('&')
}

/// Parse ASS style color `&HAABBGGRR` or `&HBBGGRR` (also handles decimal fallback used by old SSA files).
pub fn parse_ass_style_color(s: &str) -> Option<RgbaColor> {
    let trimmed = s.trim();
    if trimmed.is_empty() {
        return None;
    }
    let val = if trimmed.starts_with('&') || trimmed.starts_with("0x") || trimmed.starts_with("0X") {
        let hex = strip_ass_hex_prefix(trimmed);
        if hex.is_empty() {
            return Some(RgbaColor::new(0, 0, 0, 255));
        }
        let hex_trimmed = if hex.len() > 8 {
            &hex[hex.len() - 8..]
        } else {
            hex
        };
        u32::from_str_radix(hex_trimmed, 16).ok()?
    } else if let Ok(dec) = trimmed.parse::<i64>() {
        dec as u32
    } else {
        // Fallback: try raw hex digits
        u32::from_str_radix(trimmed.trim_end_matches('&'), 16).ok()?
    };

    let ass_alpha = ((val >> 24) & 0xFF) as u8;
    let b = ((val >> 16) & 0xFF) as u8;
    let g = ((val >> 8) & 0xFF) as u8;
    let r = (val & 0xFF) as u8;
    Some(RgbaColor {
        r,
        g,
        b,
        a: 255 - ass_alpha,
    })
}

/// Parse ASS inline color `&HBBGGRR&` returning `(b, g, r)`.
pub fn parse_ass_inline_bgr(s: &str) -> Option<(u8, u8, u8)> {
    let hex = strip_ass_hex_prefix(s);
    if hex.is_empty() {
        return None;
    }
    let hex_trimmed = if hex.len() > 6 {
        &hex[hex.len() - 6..]
    } else {
        hex
    };
    let val = u32::from_str_radix(hex_trimmed, 16).ok()?;
    let b = ((val >> 16) & 0xFF) as u8;
    let g = ((val >> 8) & 0xFF) as u8;
    let r = (val & 0xFF) as u8;
    Some((b, g, r))
}

/// Parse ASS inline alpha `&HAA&` returning raw ASS alpha (`00` opaque .. `FF` transparent).
pub fn parse_ass_inline_alpha(s: &str) -> Option<u8> {
    let hex = strip_ass_hex_prefix(s);
    if hex.is_empty() {
        return None;
    }
    let hex_trimmed = if hex.len() > 2 {
        &hex[hex.len() - 2..]
    } else {
        hex
    };
    u8::from_str_radix(hex_trimmed, 16).ok()
}
