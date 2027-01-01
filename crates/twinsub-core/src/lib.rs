pub mod analyzer;
pub mod diagnostics;
pub mod encoding;
pub mod extractor;
pub mod io;
pub mod model;
pub mod parser;
pub mod transformer;

pub use analyzer::analyze_document;
pub use analyzer::merge::{MergeRoleHint, MergedSubtitleResult, merge_dual_files};
pub use diagnostics::{CoreError, Diagnostic, DiagnosticCode, DiagnosticScope, Severity};
pub use extractor::reference::{
    ReferenceExtractionResult, extract_from_event, extract_from_styles,
};
pub use io::atomic::atomic_write_non_overwriting;
pub use io::{
    DirectoryScanResult, ScanOptions, ScanProgress, scan_subtitle_files,
    scan_subtitle_files_with_options,
};
pub use model::ir::SubtitleDocument;
pub use model::preset::{
    BackgroundBoxConfig, LanguageStyle, LayoutConfig, OutputMode, PresetV2, ReferenceCanvas,
    builtin_presets, find_builtin_preset, parse_preset_json,
};
pub use parser::{check_file_size_limit, parse_subtitle_bytes, parse_subtitle_file};
pub use transformer::micro_ass::{
    MicroAssResult, build_micro_ass_at_time, build_micro_ass_for_event,
};
pub use transformer::{ConvertOptions, ConvertResult, ConvertStats, TransformMode, convert_document};
