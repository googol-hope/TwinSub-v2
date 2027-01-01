use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    Info,
    Warning,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiagnosticScope {
    File,
    Style(String),
    Event(usize),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum DiagnosticCode {
    EncodingFallback,
    FileSizeSoftLimitExceeded,
    PlayResInferred,
    LegacyV4Styles,
    DuplicateStyleName,
    MalformedLineSkipped,
    HtmlTagRepaired,
    VttCueSettingsIgnored,
    LiteralBracesPreserved,
    ResidualAssTagPreserved,
    UnclosedOverrideBlock,
    TimeCollapsed,
    ProtectedEventPassthrough,
    NeedsConfirmation,
    DualEventPaired,
    PartialOverlapKeptSeparate,
    UnpairedEvent,
    PresetV1Migrated,
    ReferenceExtractionLimitation,
    DirectoryScanSkipped,
    LineGapSuppressedForBox,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Diagnostic {
    pub severity: Severity,
    pub code: DiagnosticCode,
    pub scope: DiagnosticScope,
    pub message: String,
}

impl Diagnostic {
    pub fn info(code: DiagnosticCode, scope: DiagnosticScope, message: impl Into<String>) -> Self {
        Self {
            severity: Severity::Info,
            code,
            scope,
            message: message.into(),
        }
    }

    pub fn warning(
        code: DiagnosticCode,
        scope: DiagnosticScope,
        message: impl Into<String>,
    ) -> Self {
        Self {
            severity: Severity::Warning,
            code,
            scope,
            message: message.into(),
        }
    }

    pub fn error(code: DiagnosticCode, scope: DiagnosticScope, message: impl Into<String>) -> Self {
        Self {
            severity: Severity::Error,
            code,
            scope,
            message: message.into(),
        }
    }
}

#[derive(Debug, Error)]
pub enum CoreError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("File size {size} bytes exceeds hard limit {limit} bytes")]
    FileTooLarge { size: usize, limit: usize },

    #[error("Invalid or unsupported encoding: {0}")]
    InvalidEncoding(String),

    #[error("Preset parse error: {0}")]
    PresetParse(String),

    #[error("Unsupported subtitle format: {0}")]
    UnsupportedFormat(String),

    #[error("Style not found: {0}")]
    StyleNotFound(String),

    #[error("Event not found: {0}")]
    EventNotFound(usize),

    #[error("Invalid input: {0}")]
    InvalidInput(String),
}
