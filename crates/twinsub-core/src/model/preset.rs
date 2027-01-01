use serde::{Deserialize, Serialize};

use crate::diagnostics::{CoreError, Diagnostic, DiagnosticCode, DiagnosticScope};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReferenceCanvas {
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutputMode {
    #[default]
    InlineSingleEvent,
    DualStyleEvents,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackgroundBoxConfig {
    pub enabled: bool,
    pub color: String,
    pub opacity: f32,
    pub padding: f32,
}

impl Default for BackgroundBoxConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            color: "#000000".to_string(),
            opacity: 0.65,
            padding: 6.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LayoutConfig {
    pub chinese_first: bool,
    pub alignment: u8,
    pub margin_bottom: f32,
    pub margin_horizontal: f32,
    #[serde(default)]
    pub line_gap: f32,
    #[serde(default)]
    pub output_mode: OutputMode,
    #[serde(default)]
    pub background_box: BackgroundBoxConfig,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LanguageStyle {
    pub font: String,
    pub size: f32,
    pub color: String,
    #[serde(default = "default_opacity")]
    pub opacity: f32,
    pub outline_color: String,
    #[serde(default = "default_opacity")]
    pub outline_opacity: f32,
    pub outline_width: f32,
    #[serde(default = "default_black")]
    pub shadow_color: String,
    #[serde(default = "default_shadow_opacity")]
    pub shadow_opacity: f32,
    pub shadow_depth: f32,
    #[serde(default)]
    pub spacing: f32,
    #[serde(default)]
    pub bold: bool,
    #[serde(default)]
    pub italic: bool,
}

fn default_opacity() -> f32 {
    1.0
}
fn default_black() -> String {
    "#000000".to_string()
}
fn default_shadow_opacity() -> f32 {
    0.75
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PresetV2 {
    pub version: u32,
    pub id: String,
    pub name: String,
    pub reference_canvas: ReferenceCanvas,
    pub layout: LayoutConfig,
    pub chinese: LanguageStyle,
    pub english: LanguageStyle,
}

impl PresetV2 {
    /// Scale dimensions from `reference_canvas` to target `(target_w, target_h)`.
    /// Vertical metrics scale by `target_h / ref_h`; horizontal margin scales by `target_w / ref_w`.
    pub fn scaled_to(&self, target_w: u32, target_h: u32) -> Self {
        let ref_w = self.reference_canvas.width.max(1) as f32;
        let ref_h = self.reference_canvas.height.max(1) as f32;
        let scale_x = target_w.max(1) as f32 / ref_w;
        let scale_y = target_h.max(1) as f32 / ref_h;

        let mut out = self.clone();
        out.reference_canvas = ReferenceCanvas {
            width: target_w,
            height: target_h,
        };

        out.layout.margin_bottom *= scale_y;
        out.layout.margin_horizontal *= scale_x;
        out.layout.line_gap *= scale_y;
        out.layout.background_box.padding *= scale_y;

        scale_lang(&mut out.chinese, scale_y);
        scale_lang(&mut out.english, scale_y);
        out
    }
}

fn scale_lang(lang: &mut LanguageStyle, scale_y: f32) {
    lang.size *= scale_y;
    lang.outline_width *= scale_y;
    lang.shadow_depth *= scale_y;
    lang.spacing *= scale_y;
}

/// Exact TwinSub v1 preset schema (matches `FLUX.zh-en.json` PascalCase plus camelCase aliases).
#[derive(Debug, Clone, Deserialize)]
struct PresetV1 {
    #[serde(alias = "Version", alias = "version")]
    _version: Option<u32>,
    #[serde(alias = "Name", alias = "name")]
    name: String,
    #[serde(alias = "ReferenceWidth", alias = "referenceWidth", default = "default_ref_w")]
    reference_width: u32,
    #[serde(alias = "ReferenceHeight", alias = "referenceHeight", default = "default_ref_h")]
    reference_height: u32,
    #[serde(alias = "Alignment", alias = "alignment", default = "default_alignment")]
    alignment: u8,
    #[serde(alias = "BackgroundBox", alias = "backgroundBox", default)]
    background_box: bool,
    #[serde(alias = "ChineseFirst", alias = "chineseFirst", default = "default_true")]
    chinese_first: bool,
    #[serde(alias = "MarginBottom", alias = "marginBottom", default)]
    margin_bottom: f32,
    #[serde(alias = "MarginHorizontal", alias = "marginHorizontal", default)]
    margin_horizontal: f32,
    #[serde(alias = "Chinese", alias = "chinese")]
    chinese: LanguageStyleV1,
    #[serde(alias = "English", alias = "english")]
    english: LanguageStyleV1,
}

#[derive(Debug, Clone, Deserialize)]
struct LanguageStyleV1 {
    #[serde(alias = "Font", alias = "font")]
    font: String,
    #[serde(alias = "Size", alias = "size")]
    size: f32,
    #[serde(alias = "Color", alias = "color")]
    color: String,
    #[serde(alias = "OutlineColor", alias = "outlineColor", default = "default_black")]
    outline_color: String,
    #[serde(alias = "Outline", alias = "outline", alias = "outlineWidth", default)]
    outline: f32,
    #[serde(alias = "Shadow", alias = "shadow", alias = "shadowDepth", default)]
    shadow: f32,
    #[serde(alias = "Spacing", alias = "spacing", default)]
    spacing: f32,
    #[serde(alias = "Bold", alias = "bold", default)]
    bold: bool,
    #[serde(alias = "Italic", alias = "italic", default)]
    italic: bool,
    #[serde(alias = "Transparency", alias = "transparency", alias = "alpha")]
    transparency: Option<f32>,
    #[serde(alias = "Opacity", alias = "opacity")]
    opacity: Option<f32>,
}

fn default_ref_w() -> u32 {
    1920
}
fn default_ref_h() -> u32 {
    1080
}
fn default_alignment() -> u8 {
    2
}
fn default_true() -> bool {
    true
}

fn convert_v1_transparency_to_opacity(v1: &LanguageStyleV1) -> f32 {
    if let Some(op) = v1.opacity {
        return op.clamp(0.0, 1.0);
    }
    let Some(t) = v1.transparency else {
        return 1.0;
    };
    if t <= 0.0 {
        1.0
    } else if t < 1.0 {
        (1.0 - t).clamp(0.0, 1.0)
    } else {
        (1.0 - t / 255.0).clamp(0.0, 1.0)
    }
}

fn slugify_id(name: &str) -> String {
    let mut slug = String::new();
    let mut last_dash = false;
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
            last_dash = false;
        } else if !last_dash && !slug.is_empty() {
            slug.push('-');
            last_dash = true;
        }
    }
    let trimmed = slug.trim_matches('-').to_string();
    if trimmed.is_empty() {
        "migrated-v1-preset".to_string()
    } else {
        trimmed
    }
}

fn migrate_lang_v1(v1: LanguageStyleV1) -> LanguageStyle {
    let opacity = convert_v1_transparency_to_opacity(&v1);
    LanguageStyle {
        font: v1.font,
        size: v1.size,
        color: v1.color,
        opacity,
        outline_color: v1.outline_color,
        outline_opacity: 1.0,
        outline_width: v1.outline,
        shadow_color: "#000000".to_string(),
        shadow_opacity: 0.75,
        shadow_depth: v1.shadow,
        spacing: v1.spacing,
        bold: v1.bold,
        italic: v1.italic,
    }
}

/// Parse Preset JSON supporting both v2 (native) and v1 (migrated with diagnostic).
pub fn parse_preset_json(input: &str) -> Result<(PresetV2, Vec<Diagnostic>), CoreError> {
    let trimmed = input.trim_start_matches('\u{FEFF}').trim();
    let value: serde_json::Value =
        serde_json::from_str(trimmed).map_err(|e| CoreError::PresetParse(e.to_string()))?;

    let version = value
        .get("version")
        .or_else(|| value.get("Version"))
        .and_then(|v| v.as_u64())
        .unwrap_or(1) as u32;

    match version {
        2 => {
            let preset: PresetV2 = serde_json::from_value(value)
                .map_err(|e| CoreError::PresetParse(format!("Invalid Preset v2: {e}")))?;
            Ok((preset, Vec::new()))
        }
        1 => {
            let v1: PresetV1 = serde_json::from_value(value)
                .map_err(|e| CoreError::PresetParse(format!("Invalid Preset v1: {e}")))?;
            let box_padding = if v1.background_box {
                v1.chinese.outline.max(4.0)
            } else {
                6.0
            };
            let id = slugify_id(&v1.name);
            let preset = PresetV2 {
                version: 2,
                id,
                name: v1.name.clone(),
                reference_canvas: ReferenceCanvas {
                    width: v1.reference_width,
                    height: v1.reference_height,
                },
                layout: LayoutConfig {
                    chinese_first: v1.chinese_first,
                    alignment: v1.alignment,
                    margin_bottom: v1.margin_bottom,
                    margin_horizontal: v1.margin_horizontal,
                    line_gap: 0.0,
                    output_mode: OutputMode::InlineSingleEvent,
                    background_box: BackgroundBoxConfig {
                        enabled: v1.background_box,
                        color: "#000000".to_string(),
                        opacity: 0.65,
                        padding: box_padding,
                    },
                },
                chinese: migrate_lang_v1(v1.chinese),
                english: migrate_lang_v1(v1.english),
            };
            let diag = Diagnostic::info(
                DiagnosticCode::PresetV1Migrated,
                DiagnosticScope::File,
                format!(
                    "Preset '{}' was migrated from v1 schema to Preset v2.",
                    v1.name
                ),
            );
            Ok((preset, vec![diag]))
        }
        other => Err(CoreError::PresetParse(format!(
            "Unsupported preset version: {other}"
        ))),
    }
}

pub fn builtin_presets() -> Vec<PresetV2> {
    vec![
        // 1. Netflix 影院白
        PresetV2 {
            version: 2,
            id: "netflix-cinema".to_string(),
            name: "Netflix 影院白".to_string(),
            reference_canvas: ReferenceCanvas {
                width: 1920,
                height: 1080,
            },
            layout: LayoutConfig {
                chinese_first: true,
                alignment: 2,
                margin_bottom: 52.0,
                margin_horizontal: 72.0,
                line_gap: 0.0,
                output_mode: OutputMode::InlineSingleEvent,
                background_box: BackgroundBoxConfig::default(),
            },
            chinese: LanguageStyle {
                font: "Microsoft YaHei".to_string(),
                size: 52.0,
                color: "#FFFFFF".to_string(),
                opacity: 1.0,
                outline_color: "#000000".to_string(),
                outline_opacity: 1.0,
                outline_width: 2.2,
                shadow_color: "#000000".to_string(),
                shadow_opacity: 0.75,
                shadow_depth: 1.5,
                spacing: 0.5,
                bold: false,
                italic: false,
            },
            english: LanguageStyle {
                font: "Inter".to_string(),
                size: 32.0,
                color: "#E8ECF2".to_string(),
                opacity: 0.95,
                outline_color: "#000000".to_string(),
                outline_opacity: 1.0,
                outline_width: 1.8,
                shadow_color: "#000000".to_string(),
                shadow_opacity: 0.75,
                shadow_depth: 1.2,
                spacing: 0.2,
                bold: false,
                italic: false,
            },
        },
        // 2. 流媒体黄英
        PresetV2 {
            version: 2,
            id: "streaming-yellow-en".to_string(),
            name: "流媒体黄英".to_string(),
            reference_canvas: ReferenceCanvas {
                width: 1920,
                height: 1080,
            },
            layout: LayoutConfig {
                chinese_first: true,
                alignment: 2,
                margin_bottom: 50.0,
                margin_horizontal: 72.0,
                line_gap: 0.0,
                output_mode: OutputMode::InlineSingleEvent,
                background_box: BackgroundBoxConfig::default(),
            },
            chinese: LanguageStyle {
                font: "Microsoft YaHei".to_string(),
                size: 54.0,
                color: "#FFFFFF".to_string(),
                opacity: 1.0,
                outline_color: "#000000".to_string(),
                outline_opacity: 1.0,
                outline_width: 2.4,
                shadow_color: "#000000".to_string(),
                shadow_opacity: 0.8,
                shadow_depth: 1.5,
                spacing: 0.5,
                bold: true,
                italic: false,
            },
            english: LanguageStyle {
                font: "Arial".to_string(),
                size: 32.0,
                color: "#FFB833".to_string(),
                opacity: 1.0,
                outline_color: "#000000".to_string(),
                outline_opacity: 1.0,
                outline_width: 1.8,
                shadow_color: "#000000".to_string(),
                shadow_opacity: 0.8,
                shadow_depth: 1.2,
                spacing: 0.2,
                bold: false,
                italic: true,
            },
        },
        // 3. Apple 磨砂卡片
        PresetV2 {
            version: 2,
            id: "apple-frosted-box".to_string(),
            name: "Apple 磨砂卡片".to_string(),
            reference_canvas: ReferenceCanvas {
                width: 1920,
                height: 1080,
            },
            layout: LayoutConfig {
                chinese_first: true,
                alignment: 2,
                margin_bottom: 54.0,
                margin_horizontal: 80.0,
                line_gap: 0.0,
                output_mode: OutputMode::InlineSingleEvent,
                background_box: BackgroundBoxConfig {
                    enabled: true,
                    color: "#0B0D12".to_string(),
                    opacity: 0.62,
                    padding: 8.0,
                },
            },
            chinese: LanguageStyle {
                font: "Microsoft YaHei".to_string(),
                size: 50.0,
                color: "#FFFFFF".to_string(),
                opacity: 1.0,
                outline_color: "#000000".to_string(),
                outline_opacity: 0.0,
                outline_width: 0.0,
                shadow_color: "#000000".to_string(),
                shadow_opacity: 0.35,
                shadow_depth: 1.0,
                spacing: 0.4,
                bold: false,
                italic: false,
            },
            english: LanguageStyle {
                font: "SF Pro Display".to_string(),
                size: 31.0,
                color: "#F0F2F5".to_string(),
                opacity: 0.94,
                outline_color: "#000000".to_string(),
                outline_opacity: 0.0,
                outline_width: 0.0,
                shadow_color: "#000000".to_string(),
                shadow_opacity: 0.35,
                shadow_depth: 1.0,
                spacing: 0.2,
                bold: false,
                italic: false,
            },
        },
        // 4. 港片复古黄
        PresetV2 {
            version: 2,
            id: "hk-retro-yellow".to_string(),
            name: "港片复古黄".to_string(),
            reference_canvas: ReferenceCanvas {
                width: 1920,
                height: 1080,
            },
            layout: LayoutConfig {
                chinese_first: true,
                alignment: 2,
                margin_bottom: 48.0,
                margin_horizontal: 72.0,
                line_gap: 0.0,
                output_mode: OutputMode::InlineSingleEvent,
                background_box: BackgroundBoxConfig::default(),
            },
            chinese: LanguageStyle {
                font: "Noto Sans SC".to_string(),
                size: 54.0,
                color: "#FFE14D".to_string(),
                opacity: 1.0,
                outline_color: "#000000".to_string(),
                outline_opacity: 1.0,
                outline_width: 2.8,
                shadow_color: "#000000".to_string(),
                shadow_opacity: 0.85,
                shadow_depth: 2.0,
                spacing: 1.0,
                bold: true,
                italic: false,
            },
            english: LanguageStyle {
                font: "Helvetica Neue".to_string(),
                size: 31.0,
                color: "#FFF4BA".to_string(),
                opacity: 0.95,
                outline_color: "#000000".to_string(),
                outline_opacity: 1.0,
                outline_width: 2.0,
                shadow_color: "#000000".to_string(),
                shadow_opacity: 0.8,
                shadow_depth: 1.5,
                spacing: 0.4,
                bold: false,
                italic: false,
            },
        },
        // 5. 极简柔影无描边
        PresetV2 {
            version: 2,
            id: "minimal-soft-shadow".to_string(),
            name: "极简柔影无描边".to_string(),
            reference_canvas: ReferenceCanvas {
                width: 1920,
                height: 1080,
            },
            layout: LayoutConfig {
                chinese_first: true,
                alignment: 2,
                margin_bottom: 56.0,
                margin_horizontal: 84.0,
                line_gap: 0.0,
                output_mode: OutputMode::InlineSingleEvent,
                background_box: BackgroundBoxConfig::default(),
            },
            chinese: LanguageStyle {
                font: "Source Han Sans SC".to_string(),
                size: 50.0,
                color: "#F8F9FA".to_string(),
                opacity: 0.98,
                outline_color: "#000000".to_string(),
                outline_opacity: 0.45,
                outline_width: 0.8,
                shadow_color: "#000000".to_string(),
                shadow_opacity: 0.85,
                shadow_depth: 2.4,
                spacing: 0.8,
                bold: false,
                italic: false,
            },
            english: LanguageStyle {
                font: "Inter".to_string(),
                size: 30.0,
                color: "#DDE2E8".to_string(),
                opacity: 0.92,
                outline_color: "#000000".to_string(),
                outline_opacity: 0.4,
                outline_width: 0.6,
                shadow_color: "#000000".to_string(),
                shadow_opacity: 0.85,
                shadow_depth: 2.0,
                spacing: 0.3,
                bold: false,
                italic: false,
            },
        },
        // 6. 紧凑小屏
        PresetV2 {
            version: 2,
            id: "compact-small-screen".to_string(),
            name: "紧凑小屏".to_string(),
            reference_canvas: ReferenceCanvas {
                width: 1920,
                height: 1080,
            },
            layout: LayoutConfig {
                chinese_first: true,
                alignment: 2,
                margin_bottom: 34.0,
                margin_horizontal: 48.0,
                line_gap: 0.0,
                output_mode: OutputMode::InlineSingleEvent,
                background_box: BackgroundBoxConfig::default(),
            },
            chinese: LanguageStyle {
                font: "Microsoft YaHei".to_string(),
                size: 58.0,
                color: "#FFFFFF".to_string(),
                opacity: 1.0,
                outline_color: "#000000".to_string(),
                outline_opacity: 1.0,
                outline_width: 2.6,
                shadow_color: "#000000".to_string(),
                shadow_opacity: 0.8,
                shadow_depth: 1.6,
                spacing: 0.2,
                bold: true,
                italic: false,
            },
            english: LanguageStyle {
                font: "Arial".to_string(),
                size: 35.0,
                color: "#E6EAF0".to_string(),
                opacity: 0.95,
                outline_color: "#000000".to_string(),
                outline_opacity: 1.0,
                outline_width: 2.0,
                shadow_color: "#000000".to_string(),
                shadow_opacity: 0.8,
                shadow_depth: 1.2,
                spacing: 0.1,
                bold: false,
                italic: false,
            },
        },
        // 7. 纪录片清晰
        PresetV2 {
            version: 2,
            id: "documentary-crisp".to_string(),
            name: "纪录片清晰".to_string(),
            reference_canvas: ReferenceCanvas {
                width: 1920,
                height: 1080,
            },
            layout: LayoutConfig {
                chinese_first: true,
                alignment: 2,
                margin_bottom: 50.0,
                margin_horizontal: 76.0,
                line_gap: 0.0,
                output_mode: OutputMode::InlineSingleEvent,
                background_box: BackgroundBoxConfig::default(),
            },
            chinese: LanguageStyle {
                font: "Microsoft YaHei".to_string(),
                size: 48.0,
                color: "#FFFFFF".to_string(),
                opacity: 1.0,
                outline_color: "#111318".to_string(),
                outline_opacity: 0.95,
                outline_width: 2.0,
                shadow_color: "#000000".to_string(),
                shadow_opacity: 0.7,
                shadow_depth: 1.4,
                spacing: 1.2,
                bold: false,
                italic: false,
            },
            english: LanguageStyle {
                font: "Roboto".to_string(),
                size: 30.0,
                color: "#D8E1EC".to_string(),
                opacity: 0.96,
                outline_color: "#111318".to_string(),
                outline_opacity: 0.95,
                outline_width: 1.6,
                shadow_color: "#000000".to_string(),
                shadow_opacity: 0.7,
                shadow_depth: 1.1,
                spacing: 0.4,
                bold: false,
                italic: false,
            },
        },
        // 8. 高对比护眼
        PresetV2 {
            version: 2,
            id: "high-contrast-care".to_string(),
            name: "高对比护眼".to_string(),
            reference_canvas: ReferenceCanvas {
                width: 1920,
                height: 1080,
            },
            layout: LayoutConfig {
                chinese_first: true,
                alignment: 2,
                margin_bottom: 52.0,
                margin_horizontal: 72.0,
                line_gap: 0.0,
                output_mode: OutputMode::InlineSingleEvent,
                background_box: BackgroundBoxConfig {
                    enabled: true,
                    color: "#000000".to_string(),
                    opacity: 0.78,
                    padding: 8.0,
                },
            },
            chinese: LanguageStyle {
                font: "Microsoft YaHei".to_string(),
                size: 54.0,
                color: "#FFF4D2".to_string(),
                opacity: 1.0,
                outline_color: "#000000".to_string(),
                outline_opacity: 0.0,
                outline_width: 0.0,
                shadow_color: "#000000".to_string(),
                shadow_opacity: 0.5,
                shadow_depth: 1.0,
                spacing: 0.8,
                bold: true,
                italic: false,
            },
            english: LanguageStyle {
                font: "Arial".to_string(),
                size: 34.0,
                color: "#E8E2C8".to_string(),
                opacity: 0.98,
                outline_color: "#000000".to_string(),
                outline_opacity: 0.0,
                outline_width: 0.0,
                shadow_color: "#000000".to_string(),
                shadow_opacity: 0.5,
                shadow_depth: 1.0,
                spacing: 0.3,
                bold: false,
                italic: false,
            },
        },
    ]
}

pub fn find_builtin_preset(query: &str) -> Option<PresetV2> {
    let q = query.trim().to_ascii_lowercase();
    builtin_presets().into_iter().find(|p| {
        p.id.eq_ignore_ascii_case(&q)
            || p.id.strip_suffix("-v2").is_some_and(|s| s.eq_ignore_ascii_case(&q))
            || p.name.to_lowercase() == q
            || (q == "netflix-cinema-v2" && p.id == "netflix-cinema")
    })
}
