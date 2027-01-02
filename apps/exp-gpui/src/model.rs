use std::collections::HashMap;

use twinsub_core::PresetV2;

pub const MAX_UNDO_STEPS: usize = 80;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompareMode {
    Before,
    Split,
    After,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackdropKind {
    Midnight,
    Snow,
    Texture,
    Cinema,
    Custom,
}

impl BackdropKind {
    pub const BUILTINS: [BackdropKind; 4] = [
        BackdropKind::Midnight,
        BackdropKind::Snow,
        BackdropKind::Texture,
        BackdropKind::Cinema,
    ];

    pub fn as_pref_str(self) -> &'static str {
        match self {
            BackdropKind::Midnight => "midnight",
            BackdropKind::Snow => "snow",
            BackdropKind::Texture => "texture",
            BackdropKind::Cinema => "cinema",
            BackdropKind::Custom => "custom",
        }
    }

    pub fn from_pref_str(s: &str) -> Self {
        match s {
            "snow" => BackdropKind::Snow,
            "texture" => BackdropKind::Texture,
            "cinema" => BackdropKind::Cinema,
            "custom" => BackdropKind::Custom,
            _ => BackdropKind::Midnight,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            BackdropKind::Midnight => "深夜暗场",
            BackdropKind::Snow => "雪地高亮",
            BackdropKind::Texture => "高对比纹理",
            BackdropKind::Cinema => "纯黑影院",
            BackdropKind::Custom => "自定义底图",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InspectorTab {
    Chinese,
    English,
    Layout,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReviewFilter {
    NeedsConfirmation,
    Protected,
    Excluded,
    All,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToastKind {
    Info,
    Success,
    Error,
}

#[derive(Debug, Clone)]
pub struct ToastMessage {
    pub id: u64,
    pub kind: ToastKind,
    pub text: String,
}

pub struct UndoStack {
    past: Vec<PresetV2>,
    future: Vec<PresetV2>,
}

impl Default for UndoStack {
    fn default() -> Self {
        Self::new()
    }
}

impl UndoStack {
    pub fn new() -> Self {
        Self {
            past: Vec::new(),
            future: Vec::new(),
        }
    }

    pub fn push(&mut self, prev: PresetV2) {
        self.past.push(prev);
        if self.past.len() > MAX_UNDO_STEPS {
            self.past.remove(0);
        }
        self.future.clear();
    }

    pub fn undo(&mut self, current: &mut PresetV2) -> bool {
        let Some(prev) = self.past.pop() else {
            return false;
        };
        let old = std::mem::replace(current, prev);
        self.future.push(old);
        true
    }

    pub fn redo(&mut self, current: &mut PresetV2) -> bool {
        let Some(next) = self.future.pop() else {
            return false;
        };
        let old = std::mem::replace(current, next);
        self.past.push(old);
        true
    }

    pub fn can_undo(&self) -> bool {
        !self.past.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.future.is_empty()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SliderId {
    ZhSize,
    ZhOpacity,
    ZhOutlineWidth,
    ZhOutlineOpacity,
    ZhShadowDepth,
    ZhShadowOpacity,
    ZhSpacing,
    EnSize,
    EnOpacity,
    EnOutlineWidth,
    EnOutlineOpacity,
    EnShadowDepth,
    EnShadowOpacity,
    EnSpacing,
    MarginBottom,
    MarginHorizontal,
    BoxOpacity,
    BoxPadding,
    LineGap,
}

impl SliderId {
    pub fn range(self) -> (f32, f32) {
        match self {
            SliderId::ZhSize | SliderId::EnSize => (12.0, 140.0),
            SliderId::ZhOpacity
            | SliderId::EnOpacity
            | SliderId::ZhOutlineOpacity
            | SliderId::EnOutlineOpacity
            | SliderId::ZhShadowOpacity
            | SliderId::EnShadowOpacity
            | SliderId::BoxOpacity => (0.0, 100.0),
            SliderId::ZhOutlineWidth | SliderId::EnOutlineWidth => (0.0, 10.0),
            SliderId::ZhShadowDepth | SliderId::EnShadowDepth => (0.0, 10.0),
            SliderId::ZhSpacing | SliderId::EnSpacing => (-4.0, 12.0),
            SliderId::MarginBottom => (0.0, 300.0),
            SliderId::MarginHorizontal => (0.0, 240.0),
            SliderId::BoxPadding => (0.0, 24.0),
            SliderId::LineGap => (0.0, 40.0),
        }
    }

    pub fn step(self) -> f32 {
        match self {
            SliderId::ZhSize
            | SliderId::EnSize
            | SliderId::ZhOpacity
            | SliderId::EnOpacity
            | SliderId::ZhOutlineOpacity
            | SliderId::EnOutlineOpacity
            | SliderId::ZhShadowOpacity
            | SliderId::EnShadowOpacity
            | SliderId::BoxOpacity
            | SliderId::MarginBottom
            | SliderId::MarginHorizontal
            | SliderId::LineGap => 1.0,
            SliderId::BoxPadding => 0.5,
            SliderId::ZhOutlineWidth
            | SliderId::EnOutlineWidth
            | SliderId::ZhShadowDepth
            | SliderId::EnShadowDepth
            | SliderId::ZhSpacing
            | SliderId::EnSpacing => 0.1,
        }
    }

    pub fn suffix(self) -> &'static str {
        match self {
            SliderId::ZhOpacity
            | SliderId::EnOpacity
            | SliderId::ZhOutlineOpacity
            | SliderId::EnOutlineOpacity
            | SliderId::ZhShadowOpacity
            | SliderId::EnShadowOpacity
            | SliderId::BoxOpacity => "%",
            _ => "px",
        }
    }

    pub fn quantize(self, raw: f32) -> f32 {
        let (min_v, max_v) = self.range();
        let step = self.step();
        let snapped = ((raw / step).round()) * step;
        // Clean floating noise for 0.1 steps.
        let clean = if step < 1.0 {
            (snapped * 10.0).round() / 10.0
        } else {
            snapped.round()
        };
        clean.clamp(min_v, max_v)
    }

    pub fn get(self, p: &PresetV2) -> f32 {
        match self {
            SliderId::ZhSize => p.chinese.size,
            SliderId::ZhOpacity => (p.chinese.opacity * 100.0).round(),
            SliderId::ZhOutlineWidth => p.chinese.outline_width,
            SliderId::ZhOutlineOpacity => (p.chinese.outline_opacity * 100.0).round(),
            SliderId::ZhShadowDepth => p.chinese.shadow_depth,
            SliderId::ZhShadowOpacity => (p.chinese.shadow_opacity * 100.0).round(),
            SliderId::ZhSpacing => p.chinese.spacing,
            SliderId::EnSize => p.english.size,
            SliderId::EnOpacity => (p.english.opacity * 100.0).round(),
            SliderId::EnOutlineWidth => p.english.outline_width,
            SliderId::EnOutlineOpacity => (p.english.outline_opacity * 100.0).round(),
            SliderId::EnShadowDepth => p.english.shadow_depth,
            SliderId::EnShadowOpacity => (p.english.shadow_opacity * 100.0).round(),
            SliderId::EnSpacing => p.english.spacing,
            SliderId::MarginBottom => p.layout.margin_bottom,
            SliderId::MarginHorizontal => p.layout.margin_horizontal,
            SliderId::BoxOpacity => (p.layout.background_box.opacity * 100.0).round(),
            SliderId::BoxPadding => p.layout.background_box.padding,
            SliderId::LineGap => p.layout.line_gap,
        }
    }

    pub fn set(self, p: &mut PresetV2, raw: f32) {
        let v = self.quantize(raw);
        match self {
            SliderId::ZhSize => p.chinese.size = v,
            SliderId::ZhOpacity => p.chinese.opacity = (v / 100.0).clamp(0.0, 1.0),
            SliderId::ZhOutlineWidth => p.chinese.outline_width = v,
            SliderId::ZhOutlineOpacity => p.chinese.outline_opacity = (v / 100.0).clamp(0.0, 1.0),
            SliderId::ZhShadowDepth => p.chinese.shadow_depth = v,
            SliderId::ZhShadowOpacity => p.chinese.shadow_opacity = (v / 100.0).clamp(0.0, 1.0),
            SliderId::ZhSpacing => p.chinese.spacing = v,
            SliderId::EnSize => p.english.size = v,
            SliderId::EnOpacity => p.english.opacity = (v / 100.0).clamp(0.0, 1.0),
            SliderId::EnOutlineWidth => p.english.outline_width = v,
            SliderId::EnOutlineOpacity => p.english.outline_opacity = (v / 100.0).clamp(0.0, 1.0),
            SliderId::EnShadowDepth => p.english.shadow_depth = v,
            SliderId::EnShadowOpacity => p.english.shadow_opacity = (v / 100.0).clamp(0.0, 1.0),
            SliderId::EnSpacing => p.english.spacing = v,
            SliderId::MarginBottom => p.layout.margin_bottom = v,
            SliderId::MarginHorizontal => p.layout.margin_horizontal = v,
            SliderId::BoxOpacity => p.layout.background_box.opacity = (v / 100.0).clamp(0.0, 1.0),
            SliderId::BoxPadding => p.layout.background_box.padding = v,
            SliderId::LineGap => p.layout.line_gap = v,
        }
    }

    pub fn format_value(self, p: &PresetV2) -> String {
        let v = self.get(p);
        let suf = self.suffix();
        if self.step() < 1.0 {
            format!("{v:.1} {suf}")
        } else {
            format!("{v:.0} {suf}")
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ColorTarget {
    ZhColor,
    ZhOutlineColor,
    ZhShadowColor,
    EnColor,
    EnOutlineColor,
    EnShadowColor,
    BoxColor,
}

impl ColorTarget {
    pub fn get_hex<'a>(self, p: &'a PresetV2) -> &'a str {
        match self {
            ColorTarget::ZhColor => &p.chinese.color,
            ColorTarget::ZhOutlineColor => &p.chinese.outline_color,
            ColorTarget::ZhShadowColor => &p.chinese.shadow_color,
            ColorTarget::EnColor => &p.english.color,
            ColorTarget::EnOutlineColor => &p.english.outline_color,
            ColorTarget::EnShadowColor => &p.english.shadow_color,
            ColorTarget::BoxColor => &p.layout.background_box.color,
        }
    }

    pub fn set_hex(self, p: &mut PresetV2, hex: String) {
        match self {
            ColorTarget::ZhColor => p.chinese.color = hex,
            ColorTarget::ZhOutlineColor => p.chinese.outline_color = hex,
            ColorTarget::ZhShadowColor => p.chinese.shadow_color = hex,
            ColorTarget::EnColor => p.english.color = hex,
            ColorTarget::EnOutlineColor => p.english.outline_color = hex,
            ColorTarget::EnShadowColor => p.english.shadow_color = hex,
            ColorTarget::BoxColor => p.layout.background_box.color = hex,
        }
    }

    pub fn opacity_slider(self) -> SliderId {
        match self {
            ColorTarget::ZhColor => SliderId::ZhOpacity,
            ColorTarget::ZhOutlineColor => SliderId::ZhOutlineOpacity,
            ColorTarget::ZhShadowColor => SliderId::ZhShadowOpacity,
            ColorTarget::EnColor => SliderId::EnOpacity,
            ColorTarget::EnOutlineColor => SliderId::EnOutlineOpacity,
            ColorTarget::EnShadowColor => SliderId::EnShadowOpacity,
            ColorTarget::BoxColor => SliderId::BoxOpacity,
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            ColorTarget::ZhColor => "zh-color",
            ColorTarget::ZhOutlineColor => "zh-outline",
            ColorTarget::ZhShadowColor => "zh-shadow",
            ColorTarget::EnColor => "en-color",
            ColorTarget::EnOutlineColor => "en-outline",
            ColorTarget::EnShadowColor => "en-shadow",
            ColorTarget::BoxColor => "box-color",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ScrollbarTarget {
    Queue,
    StyleScope,
    RightPanel,
    FontList,
    ReviewRows,
}

#[derive(Clone)]
pub enum DragInteraction {
    Slider {
        id: SliderId,
        start_preset: PresetV2,
    },
    MarginBottom {
        start_y: f32,
        start_margin: f32,
        stage_height: f32,
        start_preset: PresetV2,
    },
    SplitHandle,
    ColorSv {
        target: ColorTarget,
        start_preset: PresetV2,
    },
    ColorHue {
        target: ColorTarget,
        start_preset: PresetV2,
    },
    Scrollbar {
        target: ScrollbarTarget,
        start_y: f32,
        start_offset_y: f32,
        usable_track_h: f32,
        max_scroll: f32,
    },
}

/// Apply temporary missing-font preview overrides without mutating the exported `PresetV2`.
pub fn effective_preview_preset(
    preset: &PresetV2,
    overrides: &HashMap<String, String>,
) -> PresetV2 {
    if overrides.is_empty() {
        return preset.clone();
    }
    let mut out = preset.clone();
    if let Some(rep) = overrides.get(&out.chinese.font) {
        out.chinese.font = rep.clone();
    }
    if let Some(rep) = overrides.get(&out.english.font) {
        out.english.font = rep.clone();
    }
    out
}
