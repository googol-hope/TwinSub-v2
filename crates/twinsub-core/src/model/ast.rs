use serde::{Deserialize, Serialize};

use crate::diagnostics::Diagnostic;
use crate::encoding::LineEnding;
use crate::model::color::RgbaColor;
use crate::model::time::TimeRange;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceFormat {
    Ass,
    Ssa,
    Srt,
    WebVtt,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayResInfo {
    pub raw_x: Option<u32>,
    pub raw_y: Option<u32>,
    /// Strictly aligned with `libass 0.17.5+` fallback rules.
    pub effective_x: u32,
    pub effective_y: u32,
    pub was_inferred: bool,
}

impl PlayResInfo {
    pub fn from_raw(raw_x: Option<u32>, raw_y: Option<u32>) -> Self {
        let rx = raw_x.filter(|&v| v > 0);
        let ry = raw_y.filter(|&v| v > 0);
        match (rx, ry) {
            (Some(x), Some(y)) => Self {
                raw_x: Some(x),
                raw_y: Some(y),
                effective_x: x,
                effective_y: y,
                was_inferred: false,
            },
            (None, None) => Self {
                raw_x: None,
                raw_y: None,
                effective_x: 384,
                effective_y: 288,
                was_inferred: true,
            },
            (Some(x), None) => {
                let y = if x == 1280 {
                    1024
                } else {
                    ((x - 1) - (x - 1) / 4).max(1)
                };
                Self {
                    raw_x: Some(x),
                    raw_y: None,
                    effective_x: x,
                    effective_y: y,
                    was_inferred: true,
                }
            }
            (None, Some(y)) => {
                let x = if y == 1024 { 1280 } else { y + y / 3 };
                Self {
                    raw_x: None,
                    raw_y: Some(y),
                    effective_x: x,
                    effective_y: y,
                    was_inferred: true,
                }
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawLine {
    pub line_number: usize,
    pub raw: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AssStyleDef {
    pub raw_line: Option<RawLine>,
    pub name: String,
    pub fontname: String,
    pub fontsize: f32,
    pub primary_colour: RgbaColor,
    pub secondary_colour: RgbaColor,
    pub outline_colour: RgbaColor,
    pub back_colour: RgbaColor,
    pub bold: i32,
    pub italic: i32,
    pub underline: i32,
    pub strike_out: i32,
    pub scale_x: f32,
    pub scale_y: f32,
    pub spacing: f32,
    pub angle: f32,
    pub border_style: i32,
    pub outline: f32,
    pub shadow: f32,
    pub alignment: u8,
    pub margin_l: i32,
    pub margin_r: i32,
    pub margin_v: i32,
    pub encoding: i32,
}

impl AssStyleDef {
    pub fn default_style(name: impl Into<String>) -> Self {
        Self {
            raw_line: None,
            name: name.into(),
            fontname: "Microsoft YaHei".to_string(),
            fontsize: 52.0,
            primary_colour: RgbaColor::new(255, 255, 255, 255),
            secondary_colour: RgbaColor::new(255, 0, 0, 255),
            outline_colour: RgbaColor::new(0, 0, 0, 255),
            back_colour: RgbaColor::new(0, 0, 0, 191),
            bold: 0,
            italic: 0,
            underline: 0,
            strike_out: 0,
            scale_x: 100.0,
            scale_y: 100.0,
            spacing: 0.0,
            angle: 0.0,
            border_style: 1,
            outline: 2.0,
            shadow: 1.0,
            alignment: 2,
            margin_l: 72,
            margin_r: 72,
            margin_v: 52,
            encoding: 1,
        }
    }

    pub fn is_bold(&self) -> bool {
        self.bold != 0
    }

    pub fn is_italic(&self) -> bool {
        self.italic != 0
    }

    pub fn is_underline(&self) -> bool {
        self.underline != 0
    }

    pub fn is_strikeout(&self) -> bool {
        self.strike_out != 0
    }

    pub fn to_ass_line(&self) -> String {
        format!(
            "Style: {},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{}",
            self.name,
            self.fontname,
            format_ass_num(self.fontsize),
            self.primary_colour.to_ass_style_color(),
            self.secondary_colour.to_ass_style_color(),
            self.outline_colour.to_ass_style_color(),
            self.back_colour.to_ass_style_color(),
            self.bold,
            self.italic,
            self.underline,
            self.strike_out,
            format_ass_num(self.scale_x),
            format_ass_num(self.scale_y),
            format_ass_num(self.spacing),
            format_ass_num(self.angle),
            self.border_style,
            format_ass_num(self.outline),
            format_ass_num(self.shadow),
            self.alignment,
            self.margin_l,
            self.margin_r,
            self.margin_v,
            self.encoding,
        )
    }
}

pub fn format_ass_num(v: f32) -> String {
    if (v - v.round()).abs() < 0.005 {
        format!("{}", v.round() as i32)
    } else {
        let s = format!("{v:.2}");
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BoldValue {
    Bool(bool),
    Weight(u16),
}

impl BoldValue {
    pub fn is_bold(self) -> bool {
        match self {
            Self::Bool(b) => b,
            Self::Weight(w) => w >= 600,
        }
    }

    pub fn to_ass_tag(self) -> String {
        match self {
            Self::Bool(true) => "\\b1".to_string(),
            Self::Bool(false) => "\\b0".to_string(),
            Self::Weight(w) => format!("\\b{w}"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ColorChannel {
    Primary,
    Secondary,
    Outline,
    Back,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AlphaChannel {
    All,
    Primary,
    Secondary,
    Outline,
    Back,
}

#[derive(Debug, Clone, PartialEq)]
pub enum AssTag {
    Bold(Option<BoldValue>),
    Italic(Option<bool>),
    Underline(Option<bool>),
    Strikeout(Option<bool>),
    FontName(Option<String>),
    FontSize(Option<f32>),
    FontSpacing(Option<f32>),
    Color {
        channel: ColorChannel,
        bgr: Option<(u8, u8, u8)>,
    },
    Alpha {
        channel: AlphaChannel,
        /// Raw ASS alpha (`0x00` opaque .. `0xFF` transparent).
        alpha: Option<u8>,
    },
    Border(Option<f32>),
    Shadow(Option<f32>),
    Alignment(u8),
    Reset(Option<String>),
    Blur(f32),
    BorderEdge(f32),
    ScaleX(f32),
    ScaleY(f32),
    RotateZ(f32),
    Fade(String),
    WrapStyle(u8),
    Comment(String),
    /// Known non-transformable/protected tag (`\t`, `\k*`, `\p>=1`, `\clip`, `\pos`, `\move`, etc.).
    Protected {
        name: String,
        raw: String,
    },
    /// Unknown extension tag (e.g. VSFilterMod) kept verbatim and conservatively protected.
    Opaque(String),
    /// Other known benign tag preserved raw (e.g. `\fax`, `\fay`, `\frx`, `\fry`, `\fe`, `\xbord`, etc.).
    OtherKnown {
        name: String,
        raw: String,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub enum InlineSegment {
    Text(String),
    HardBreak,
    SoftBreak,
    HardSpace,
    OverrideBlock(Vec<AssTag>),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProtectionReason {
    NonEmptyEffect,
    AnimationTag,
    KaraokeTag,
    VectorDrawing,
    VectorClip,
    OpaqueExtensionTag,
    PositionedSign,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EventKind {
    Dialogue,
    Comment,
}

#[derive(Debug, Clone)]
pub struct AssEvent {
    pub id: usize,
    pub raw_line: Option<RawLine>,
    pub kind: EventKind,
    pub layer: i32,
    pub time: TimeRange,
    pub style_name: String,
    pub name: String,
    pub margin_l: i32,
    pub margin_r: i32,
    pub margin_v: i32,
    pub effect: String,
    pub raw_text: String,
    pub segments: Vec<InlineSegment>,
    pub protection: Option<ProtectionReason>,
}

impl AssEvent {
    pub fn visible_text(&self) -> String {
        let mut out = String::new();
        for seg in &self.segments {
            match seg {
                InlineSegment::Text(s) => out.push_str(s),
                InlineSegment::HardBreak | InlineSegment::SoftBreak => out.push('\n'),
                InlineSegment::HardSpace => out.push(' '),
                InlineSegment::OverrideBlock(_) => {}
            }
        }
        out
    }

    pub fn format_dialogue_line(&self, style_name: &str, margin_v: i32, text: &str) -> String {
        format!(
            "Dialogue: {},{},{},{},{},{},{},{},{},{}",
            self.layer,
            self.time.start_str(),
            self.time.end_str(),
            style_name,
            self.name,
            self.margin_l,
            self.margin_r,
            margin_v,
            self.effect,
            text,
        )
    }
}

#[derive(Debug, Clone)]
pub enum AssSectionKind {
    ScriptInfo,
    V4PlusStyles,
    V4Styles,
    Events,
    Other(String),
}

#[derive(Debug, Clone)]
pub enum AssSectionItem {
    Raw(RawLine),
    Style(usize),
    Event(usize),
}

#[derive(Debug, Clone)]
pub struct AssSection {
    pub header: String,
    pub kind: AssSectionKind,
    pub items: Vec<AssSectionItem>,
}

#[derive(Debug, Clone)]
pub struct AssDocument {
    pub source_format: SourceFormat,
    pub encoding_detected: String,
    pub had_bom: bool,
    pub line_ending: LineEnding,
    pub play_res: PlayResInfo,
    pub has_play_res_x_line: bool,
    pub has_play_res_y_line: bool,
    pub is_legacy_v4: bool,
    pub scaled_border_and_shadow: Option<String>,
    pub preamble: Vec<RawLine>,
    pub sections: Vec<AssSection>,
    pub styles: Vec<AssStyleDef>,
    pub events: Vec<AssEvent>,
    pub events_format: Vec<String>,
    pub styles_format: Vec<String>,
    pub diagnostics: Vec<Diagnostic>,
}

impl AssDocument {
    /// Look up effective style definition by name (libass semantics: case-sensitive exact match
    /// preferring last definition when duplicates exist; fallback case-insensitive).
    pub fn find_style(&self, name: &str) -> Option<&AssStyleDef> {
        let trimmed = name.trim();
        self.styles
            .iter()
            .rev()
            .find(|s| s.name == trimmed)
            .or_else(|| {
                self.styles
                    .iter()
                    .rev()
                    .find(|s| s.name.eq_ignore_ascii_case(trimmed))
            })
    }

    pub fn find_event(&self, id: usize) -> Option<&AssEvent> {
        self.events.iter().find(|e| e.id == id)
    }
}

pub const STANDARD_V4PLUS_STYLES_FORMAT: &str = "Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding";
pub const STANDARD_EVENTS_FORMAT: &str =
    "Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text";
