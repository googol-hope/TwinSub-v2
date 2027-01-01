use serde::{Deserialize, Serialize};

use crate::diagnostics::Diagnostic;
use crate::model::ast::{AssDocument, ProtectionReason};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LanguageTag {
    Chinese,
    English,
    MixedPreferChinese,
    MixedPreferEnglish,
    Neutral,
    Unknown,
}

impl LanguageTag {
    pub fn is_chinese_side(self) -> bool {
        matches!(self, Self::Chinese | Self::MixedPreferChinese)
    }

    pub fn is_english_side(self) -> bool {
        matches!(self, Self::English | Self::MixedPreferEnglish)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConfirmationReason {
    MultipleLanguageSwitches,
    AmbiguousLanguage,
    OverlappingDualAmbiguity,
    EmptyOrNeutral,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum BilingualTopology {
    SingleEventMultiLine {
        chinese_lines: Vec<usize>,
        english_lines: Vec<usize>,
        source_chinese_first: bool,
    },
    DualEventPair {
        zh_event: usize,
        en_event: usize,
        overlap_ratio: f32,
    },
    DualFilePair {
        zh_event: usize,
        en_event: usize,
        overlap_ratio: f32,
    },
    SingleLanguage {
        lang: LanguageTag,
    },
    Protected {
        reason: ProtectionReason,
    },
    NeedsConfirmation {
        reason: ConfirmationReason,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DualEventPairInfo {
    pub zh_event: usize,
    pub en_event: usize,
    pub overlap_ratio: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StyleRecommendation {
    pub style_name: String,
    pub event_count: usize,
    pub dialogue_count: usize,
    pub protected_count: usize,
    pub bilingual_ratio: f32,
    pub recommended: bool,
    pub exclude_reason: Option<String>,
}

#[derive(Debug, Clone)]
pub struct SubtitleDocument {
    pub ass: AssDocument,
    pub style_recommendations: Vec<StyleRecommendation>,
    pub event_topologies: Vec<BilingualTopology>,
    pub dual_event_pairs: Vec<DualEventPairInfo>,
    pub diagnostics: Vec<Diagnostic>,
}

impl SubtitleDocument {
    pub fn recommended_style_names(&self) -> Vec<String> {
        self.style_recommendations
            .iter()
            .filter(|r| r.recommended)
            .map(|r| r.style_name.clone())
            .collect()
    }

    pub fn needs_confirmation_count(&self) -> usize {
        self.event_topologies
            .iter()
            .filter(|t| matches!(t, BilingualTopology::NeedsConfirmation { .. }))
            .count()
    }

    pub fn protected_event_count(&self) -> usize {
        self.event_topologies
            .iter()
            .filter(|t| matches!(t, BilingualTopology::Protected { .. }))
            .count()
    }
}
