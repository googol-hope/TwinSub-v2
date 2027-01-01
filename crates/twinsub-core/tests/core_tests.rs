use std::collections::HashSet;
use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::thread;

use twinsub_core::analyzer::lang::{analyze_event_topology, classify_line};
use twinsub_core::analyzer::style_recommend::style_exclusion_reason;
use twinsub_core::diagnostics::DiagnosticCode;
use twinsub_core::encoding::decode_bytes;
use twinsub_core::model::ast::PlayResInfo;
use twinsub_core::model::color::{
    RgbaColor, ass_alpha_to_opacity, opacity_to_ass_alpha, parse_ass_inline_alpha,
    parse_ass_inline_bgr, parse_ass_style_color,
};
use twinsub_core::model::ir::{BilingualTopology, LanguageTag};
use twinsub_core::model::preset::{OutputMode, builtin_presets, parse_preset_json};
use twinsub_core::model::time::{Centiseconds, parse_srt_time_ms};
use twinsub_core::parser::ass_tags::parse_ass_text;
use twinsub_core::{
    ConvertOptions, MergeRoleHint, TransformMode, atomic_write_non_overwriting,
    build_micro_ass_for_event, convert_document, extract_from_event, extract_from_styles,
    merge_dual_files, parse_subtitle_bytes,
};

#[test]
fn color_and_inverted_alpha_round_trip() {
    let opaque = RgbaColor::from_hex_and_opacity("#FF9200", 1.0).unwrap();
    assert_eq!(opaque.ass_alpha(), 0x00);
    assert_eq!(opaque.to_ass_style_color(), "&H000092FF");
    assert_eq!(opaque.to_ass_inline_bgr(), "&H0092FF&");
    assert_eq!(opaque.to_ass_inline_alpha(), "&H00&");

    let half = RgbaColor::from_hex_and_opacity("#112233", 0.5).unwrap();
    assert_eq!(half.a, 128);
    assert_eq!(half.ass_alpha(), 127);
    assert_eq!(opacity_to_ass_alpha(0.0), 0xFF);
    assert_eq!(opacity_to_ass_alpha(1.0), 0x00);
    assert!((ass_alpha_to_opacity(0x00) - 1.0).abs() < 1e-6);
    assert!((ass_alpha_to_opacity(0xFF) - 0.0).abs() < 1e-6);

    let parsed = parse_ass_style_color("&H800092FF").unwrap();
    assert_eq!((parsed.r, parsed.g, parsed.b), (0xFF, 0x92, 0x00));
    assert_eq!(parsed.ass_alpha(), 0x80);
    assert_eq!(parse_ass_inline_bgr("&H0092FF&"), Some((0x00, 0x92, 0xFF)));
    assert_eq!(parse_ass_inline_alpha("&HAA&"), Some(0xAA));
}

#[test]
fn play_res_fallback_matches_libass_0_17_5() {
    // Both missing -> 384x288
    let p = PlayResInfo::from_raw(None, None);
    assert_eq!((p.effective_x, p.effective_y, p.was_inferred), (384, 288, true));

    // Only Y missing, X == 1280 -> 1024
    let p = PlayResInfo::from_raw(Some(1280), None);
    assert_eq!((p.effective_x, p.effective_y, p.was_inferred), (1280, 1024, true));

    // Only Y missing, X == 1920 -> max(1, (1919) - (1919)/4) = 1919 - 479 = 1440
    let p = PlayResInfo::from_raw(Some(1920), None);
    assert_eq!((p.effective_x, p.effective_y, p.was_inferred), (1920, 1440, true));

    // Only X missing, Y == 1024 -> 1280
    let p = PlayResInfo::from_raw(None, Some(1024));
    assert_eq!((p.effective_x, p.effective_y, p.was_inferred), (1280, 1024, true));

    // Only X missing, Y == 1080 -> 1080 + 1080/3 = 1440
    let p = PlayResInfo::from_raw(None, Some(1080));
    assert_eq!((p.effective_x, p.effective_y, p.was_inferred), (1440, 1080, true));

    // Both present
    let p = PlayResInfo::from_raw(Some(1920), Some(1080));
    assert_eq!((p.effective_x, p.effective_y, p.was_inferred), (1920, 1080, false));
}

#[test]
fn style_recommendation_respects_word_boundaries() {
    // Must NOT exclude Subtitle/Subtitles/Dialogue
    assert_eq!(style_exclusion_reason("Subtitle"), None);
    assert_eq!(style_exclusion_reason("Subtitles"), None);
    assert_eq!(style_exclusion_reason("MainSubtitle"), None);
    assert_eq!(style_exclusion_reason("Dialogue"), None);
    assert_eq!(style_exclusion_reason("Default"), None);

    // Must exclude signs/titles/OP/ED/lyrics/effects
    assert!(style_exclusion_reason("Sign").is_some());
    assert!(style_exclusion_reason("Sign_Top").is_some());
    assert!(style_exclusion_reason("OP").is_some());
    assert!(style_exclusion_reason("OP1").is_some());
    assert!(style_exclusion_reason("ED_JP").is_some());
    assert!(style_exclusion_reason("Title_Card").is_some());
    assert!(style_exclusion_reason("Lyrics").is_some());
    assert!(style_exclusion_reason("特效字幕").is_some());
    assert!(style_exclusion_reason("屏幕招牌").is_some());
}

#[test]
fn language_detection_edge_cases() {
    // CJK Extension B (non-BMP scalar value)
    let (segs, _) = parse_ass_text("𠀀字测试\\NExtB test", 1);
    assert!(matches!(
        analyze_event_topology(&segs),
        BilingualTopology::SingleEventMultiLine {
            source_chinese_first: true,
            ..
        }
    ));

    // Single-word English with Chinese sibling context
    for (zh, en) in [("好的", "Yes."), ("不行", "No!"), ("我", "I"), ("约翰", "John"), ("别", "Don't")] {
        let txt = format!("{zh}\\N{en}");
        let (segs, _) = parse_ass_text(&txt, 2);
        assert!(
            matches!(
                analyze_event_topology(&segs),
                BilingualTopology::SingleEventMultiLine {
                    source_chinese_first: true,
                    ..
                }
            ),
            "Failed pair: {txt}"
        );
    }

    // Standalone single-word Latin stays conservative
    assert_eq!(classify_line("Yes."), LanguageTag::Unknown);

    // Mixed CJK+Latin sentence
    assert_eq!(
        classify_line("AI、GPT 和 API 都很好用"),
        LanguageTag::MixedPreferChinese
    );

    // Interleaved ZH -> EN -> ZH routed to NeedsConfirmation
    let (segs, _) = parse_ass_text("你好\\NHello there\\N世界", 3);
    assert!(matches!(
        analyze_event_topology(&segs),
        BilingualTopology::NeedsConfirmation { .. }
    ));
}

#[test]
fn normal_mode_bold_italic_regression_and_force_mode() {
    let ass = "\
[Script Info]
ScriptType: v4.00+
PlayResX: 1920
PlayResY: 1080

[V4+ Styles]
Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding
Style: Default,Arial,40,&H00FFFFFF,&H000000FF,&H00000000,&H80000000,0,0,0,0,100,100,0,0,1,2,1,2,20,20,20,1
Style: BoldMain,Arial,40,&H00FFFFFF,&H000000FF,&H00000000,&H80000000,-1,0,0,0,100,100,0,0,1,2,1,2,20,20,20,1
Style: Narration_Italic,Arial,40,&H00FFFFFF,&H000000FF,&H00000000,&H80000000,0,-1,0,0,100,100,0,0,1,2,1,2,20,20,20,1

[Events]
Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text
Dialogue: 0,0:00:01.00,0:00:03.00,Default,,0,0,0,,普通文本\\NPlain line
Dialogue: 0,0:00:03.00,0:00:05.00,Default,,0,0,0,,这是{\\i1}重点{\\i0}文本\\NThis is {\\i1}key{\\i0} text
Dialogue: 0,0:00:05.00,0:00:07.00,BoldMain,,0,0,0,,主粗体测试\\NBold main test
Dialogue: 0,0:00:07.00,0:00:09.00,Default,,0,0,0,,重置{\\r}之后\\NAfter reset
Dialogue: 0,0:00:09.00,0:00:11.00,Narration_Italic,,0,0,0,,旁白测试\\NNarration test
";

    let doc = parse_subtitle_bytes(ass.as_bytes(), Some(Path::new("test.ass")), None).unwrap();

    // Test 1: Preset with bold=true & italic=true must NOT get wiped by `\b0\i0` on plain line!
    let mut preset_bi = builtin_presets().into_iter().next().unwrap();
    preset_bi.chinese.bold = true;
    preset_bi.chinese.italic = true;
    preset_bi.english.bold = true;
    preset_bi.english.italic = true;

    let res_bi = convert_document(&doc, &preset_bi, &ConvertOptions::default());
    let plain_line = res_bi
        .ass_text
        .lines()
        .find(|l| l.contains("普通文本"))
        .unwrap();
    assert!(!plain_line.contains("\\b0"), "Preset bold was clobbered: {plain_line}");
    assert!(!plain_line.contains("\\i0"), "Preset italic was clobbered: {plain_line}");

    let reset_line = res_bi
        .ass_text
        .lines()
        .find(|l| l.contains("之后"))
        .unwrap();
    assert!(!reset_line.contains("\\b0"), "\\r clobbered preset bold: {reset_line}");
    assert!(!reset_line.contains("\\i0"), "\\r clobbered preset italic: {reset_line}");

    // Test 2: Main dialogue style `BoldMain` (`Bold=-1`) defers to non-bold preset.
    let mut preset_plain = builtin_presets().into_iter().next().unwrap();
    preset_plain.chinese.bold = false;
    preset_plain.chinese.italic = false;
    preset_plain.english.bold = false;
    preset_plain.english.italic = false;

    let res_normal = convert_document(&doc, &preset_plain, &ConvertOptions::default());
    let bold_main_line = res_normal
        .ass_text
        .lines()
        .find(|l| l.contains("主粗体测试"))
        .unwrap();
    assert!(
        !bold_main_line.contains("\\b1"),
        "Main style Bold=-1 should defer to preset.bold=false: {bold_main_line}"
    );

    // Distinct italic narration style preserves italic in Normal mode.
    let narr_normal = res_normal
        .ass_text
        .lines()
        .find(|l| l.contains("旁白测试"))
        .unwrap();
    assert!(
        narr_normal.contains("\\i1"),
        "Narration italic should be preserved in Normal mode: {narr_normal}"
    );

    // Force mode strips inline emphasis and narration italic.
    let res_force = convert_document(
        &doc,
        &preset_plain,
        &ConvertOptions {
            mode: TransformMode::Force,
            ..Default::default()
        },
    );
    let narr_force = res_force
        .ass_text
        .lines()
        .find(|l| l.contains("旁白测试"))
        .unwrap();
    assert!(
        !narr_force.contains("\\i1"),
        "Force mode should strip narration italic: {narr_force}"
    );
    let emph_force = res_force
        .ass_text
        .lines()
        .find(|l| l.contains("重点"))
        .unwrap();
    assert!(
        !emph_force.contains("\\i1"),
        "Force mode should strip inline italic: {emph_force}"
    );
}

#[test]
fn lossless_protection_and_micro_ass_parity() {
    let fixture_path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/comprehensive.ass");
    let raw_bytes = fs::read(&fixture_path).unwrap();
    let raw_text = String::from_utf8(raw_bytes.clone()).unwrap();
    let doc = parse_subtitle_bytes(&raw_bytes, Some(&fixture_path), None).unwrap();

    // Subtitle MUST be recommended, while Sign_Top/OP1/Title_Card/Lyrics_ED excluded.
    let recs: std::collections::HashMap<_, _> = doc
        .style_recommendations
        .iter()
        .map(|r| (r.style_name.as_str(), r.recommended))
        .collect();
    assert_eq!(recs.get("Subtitle"), Some(&true));
    assert_eq!(recs.get("Sign_Top"), Some(&false));
    assert_eq!(recs.get("OP1"), Some(&false));
    assert_eq!(recs.get("Title_Card"), Some(&false));
    assert_eq!(recs.get("Lyrics_ED"), Some(&false));

    let preset = builtin_presets().into_iter().next().unwrap();
    let res = convert_document(&doc, &preset, &ConvertOptions::default());

    // Every protected/comment/unselected line MUST be byte-identical to source.
    for needle in [
        "Comment: 0,0:00:00.00,0:00:01.00,Subtitle,,0,0,0,,Keep this comment byte-identical",
        "\\t(0,500,\\fscx120)",
        "\\kf50",
        "\\p1",
        "\\clip(m 0 0 l 50 0 50 50)",
        "\\pos(960,200)",
        "Scroll up;200;100;5",
        "\\unknownext1",
        "Sign_Top",
        "第一句中文\\NMiddle English\\N第二句中文",
    ] {
        let orig_line = raw_text.lines().find(|l| l.contains(needle)).unwrap();
        assert!(
            res.ass_text.lines().any(|l| l == orig_line),
            "Protected/comment line modified! Expected verbatim: {orig_line}"
        );
    }

    // Micro-ASS must be < 2KB and match full export dialogue line byte-for-byte.
    let micro = build_micro_ass_for_event(&doc, 2, &preset, &ConvertOptions::default()).unwrap();
    assert!(
        micro.byte_len < 2048,
        "Micro-ASS too large: {} bytes",
        micro.byte_len
    );
    let micro_dialogue = micro
        .ass_text
        .lines()
        .find(|l| l.starts_with("Dialogue:"))
        .unwrap();
    let full_dialogue = res
        .ass_text
        .lines()
        .find(|l| l.contains("你好，世界！"))
        .unwrap();
    assert_eq!(micro_dialogue, full_dialogue);
}

#[test]
fn background_box_uses_border_style_3() {
    let ass = "\
[Script Info]
ScriptType: v4.00+
PlayResX: 1920
PlayResY: 1080

[V4+ Styles]
Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding
Style: Default,Microsoft YaHei,50,&H00FFFFFF,&H000000FF,&H00000000,&H80000000,0,0,0,0,100,100,0,0,1,2,1,2,60,60,40,1

[Events]
Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text
Dialogue: 0,0:00:01.00,0:00:03.00,Default,,0,0,0,,你好\\NHello
";
    let doc = parse_subtitle_bytes(ass.as_bytes(), Some(Path::new("box.ass")), None).unwrap();
    let apple = builtin_presets()
        .into_iter()
        .find(|p| p.id == "apple-frosted-box")
        .unwrap();
    let res = convert_document(&doc, &apple, &ConvertOptions::default());
    let style_line = res
        .ass_text
        .lines()
        .find(|l| l.starts_with("Style: TwinSub_Base,"))
        .unwrap();
    let cols: Vec<&str> = style_line.split(',').collect();
    assert_eq!(cols[15], "3", "Expected BorderStyle=3 for background box");
    // Primary color must remain opaque white (&H00FFFFFF) while OutlineColour carries translucent box alpha!
    assert_eq!(cols[3], "&H00FFFFFF");
    assert_ne!(&cols[5][..4], "&H00", "Box background should be semi-transparent");
}

#[test]
fn dirty_srt_and_ass_recovery_zero_panics() {
    let fixture_path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/dirty.srt");
    let raw = fs::read(&fixture_path).unwrap();
    let doc = parse_subtitle_bytes(&raw, Some(&fixture_path), None).unwrap();
    assert_eq!(doc.ass.events.len(), 3);
    assert!(
        doc.diagnostics
            .iter()
            .any(|d| d.code == DiagnosticCode::VttCueSettingsIgnored)
    );
    assert!(
        doc.diagnostics
            .iter()
            .any(|d| d.code == DiagnosticCode::HtmlTagRepaired)
    );
    assert!(
        doc.diagnostics
            .iter()
            .any(|d| d.code == DiagnosticCode::LiteralBracesPreserved)
    );
    assert!(
        doc.diagnostics
            .iter()
            .any(|d| d.code == DiagnosticCode::ResidualAssTagPreserved)
    );
    assert!(
        doc.diagnostics
            .iter()
            .any(|d| d.code == DiagnosticCode::TimeCollapsed)
    );
    // Rounding check: 4ms -> 0cs, 5ms -> 1cs
    assert_eq!(Centiseconds::from_ms_rounded(parse_srt_time_ms("00:00:01,004").unwrap()).0, 100);
    assert_eq!(Centiseconds::from_ms_rounded(parse_srt_time_ms("00:00:01.005").unwrap()).0, 101);

    // Dirty ASS: legacy [V4 Styles], duplicate style, reordered Format, unclosed '{'
    let dirty_ass = "\
[Script Info]
Title: Legacy Dirty

[V4 Styles]
Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, TertiaryColour, BackColour, Bold, Italic, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, AlphaLevel, Encoding
Style: Dup,Arial,20,16777215,0,0,0,0,0,1,1,1,2,10,10,10,0,1
Style: Dup,SimHei,30,16777215,0,0,0,-1,0,1,2,1,2,10,10,10,0,1

[Events]
Format: Start, End, Style, Layer, Text
Dialogue: 0:00:01.00,0:00:03.00,Dup,0,{unclosed brace 中文\\NEnglish";
    let doc_ass = parse_subtitle_bytes(dirty_ass.as_bytes(), Some(Path::new("dirty.ssa")), None).unwrap();
    assert!(doc_ass.ass.is_legacy_v4);
    assert_eq!(doc_ass.ass.find_style("Dup").unwrap().fontname, "SimHei");
    assert!(doc_ass.ass.play_res.was_inferred);
    assert_eq!((doc_ass.ass.play_res.effective_x, doc_ass.ass.play_res.effective_y), (384, 288));
    assert!(
        doc_ass
            .diagnostics
            .iter()
            .any(|d| d.code == DiagnosticCode::DuplicateStyleName)
    );
    assert!(
        doc_ass
            .diagnostics
            .iter()
            .any(|d| d.code == DiagnosticCode::LegacyV4Styles)
    );
    assert!(
        doc_ass
            .diagnostics
            .iter()
            .any(|d| d.code == DiagnosticCode::UnclosedOverrideBlock)
    );
}

#[test]
fn multi_encoding_decoding() {
    let sample = "1\n00:00:01,000 --> 00:00:03,000\n你好世界\nHello world\n";

    // UTF-8 BOM
    let mut utf8_bom = vec![0xEF, 0xBB, 0xBF];
    utf8_bom.extend_from_slice(sample.as_bytes());
    let d = decode_bytes(&utf8_bom, None).unwrap();
    assert!(d.had_bom);
    assert_eq!(d.encoding_name, "UTF-8");
    assert!(d.text.contains("你好世界"));

    // UTF-16 LE BOM
    let mut utf16_le = vec![0xFF, 0xFE];
    for unit in sample.encode_utf16() {
        utf16_le.extend_from_slice(&unit.to_le_bytes());
    }
    let d = decode_bytes(&utf16_le, None).unwrap();
    assert_eq!(d.encoding_name, "UTF-16LE");
    assert!(d.text.contains("你好世界"));

    // UTF-16 BE BOM
    let mut utf16_be = vec![0xFE, 0xFF];
    for unit in sample.encode_utf16() {
        utf16_be.extend_from_slice(&unit.to_be_bytes());
    }
    let d = decode_bytes(&utf16_be, None).unwrap();
    assert_eq!(d.encoding_name, "UTF-16BE");
    assert!(d.text.contains("你好世界"));

    // GB18030
    let (gb_bytes, _, _) = encoding_rs::GB18030.encode(
        "1\n00:00:01,000 --> 00:00:03,000\n欢迎来到北京，今天天气非常好，我们一起去看电影吧！\nWelcome to Beijing!\n",
    );
    let d = decode_bytes(&gb_bytes, None).unwrap();
    assert!(d.text.contains("欢迎来到北京"), "GB18030 decode failed: {} ({})", d.text, d.encoding_name);
    assert!(
        d.diagnostics
            .iter()
            .any(|diag| diag.code == DiagnosticCode::EncodingFallback)
    );

    // Big5 explicit override
    let (big5_bytes, _, _) = encoding_rs::BIG5.encode("繁體中文字幕測試");
    let d = decode_bytes(&big5_bytes, Some("big5")).unwrap();
    assert!(d.text.contains("繁體中文字幕測試"));

    // Shift-JIS explicit override
    let (sjis_bytes, _, _) = encoding_rs::SHIFT_JIS.encode("日本語テスト");
    let d = decode_bytes(&sjis_bytes, Some("shift_jis")).unwrap();
    assert!(d.text.contains("日本語テスト"));
}

#[test]
fn same_file_dual_event_and_dual_file_merge() {
    // Same-file dual events (1 exact pair, 1 within 150ms, 1 grazing non-match)
    let ass = "\
[Script Info]
ScriptType: v4.00+
PlayResX: 1920
PlayResY: 1080

[V4+ Styles]
Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding
Style: ZH,Microsoft YaHei,50,&H00FFFFFF,&H000000FF,&H00000000,&H80000000,0,0,0,0,100,100,0,0,1,2,1,2,60,60,40,1
Style: EN,Arial,34,&H00FFFFFF,&H000000FF,&H00000000,&H80000000,0,0,0,0,100,100,0,0,1,2,1,2,60,60,40,1

[Events]
Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text
Dialogue: 0,0:00:01.00,0:00:03.00,ZH,,0,0,0,,第一句中文
Dialogue: 0,0:00:01.00,0:00:03.00,EN,,0,0,0,,First English line
Dialogue: 0,0:00:05.00,0:00:07.00,ZH,,0,0,0,,容差内中文
Dialogue: 0,0:00:05.12,0:00:07.10,EN,,0,0,0,,Within tolerance line
Dialogue: 0,0:00:10.00,0:00:12.00,ZH,,0,0,0,,擦边不配对
Dialogue: 0,0:00:11.95,0:00:14.00,EN,,0,0,0,,Grazing line should not pair
";
    let doc = parse_subtitle_bytes(ass.as_bytes(), Some(Path::new("dual.ass")), None).unwrap();
    assert_eq!(doc.dual_event_pairs.len(), 2);

    // Default preserves dual-event structure
    let preset = builtin_presets().into_iter().next().unwrap();
    let res_sep = convert_document(
        &doc,
        &preset,
        &ConvertOptions {
            output_mode_override: Some(OutputMode::DualStyleEvents),
            ..Default::default()
        },
    );
    assert!(res_sep.ass_text.contains("Style: TwinSub_ZH,"));
    assert!(res_sep.ass_text.contains("Style: TwinSub_EN,"));

    // Opt-in merge combines pairs into single events
    let res_merged = convert_document(
        &doc,
        &preset,
        &ConvertOptions {
            merge_dual_events: true,
            ..Default::default()
        },
    );
    assert!(res_merged.ass_text.contains("第一句中文\\N"));
    assert!(res_merged.ass_text.contains("First English line"));

    // Dual-file merge: 1-to-1 pair, 1-to-N kept separate, 1 unpaired EN
    let zh_srt = "\
1
00:00:01,000 --> 00:00:03,000
你好

2
00:00:05,000 --> 00:00:09,000
一句很长的中文横跨两句英文
";
    let en_srt = "\
1
00:00:01,050 --> 00:00:03,050
Hello there

2
00:00:05,000 --> 00:00:07,000
First short English

3
00:00:07,100 --> 00:00:09,000
Second short English

4
00:00:15,000 --> 00:00:17,000
Orphan English cue
";
    let zh_doc = parse_subtitle_bytes(zh_srt.as_bytes(), Some(Path::new("m.zh.srt")), None).unwrap();
    let en_doc = parse_subtitle_bytes(en_srt.as_bytes(), Some(Path::new("m.en.srt")), None).unwrap();
    let merged = merge_dual_files(&zh_doc, &en_doc, MergeRoleHint::Auto);
    assert_eq!(merged.paired_count, 1);
    assert_eq!(merged.partial_overlap_count, 3);
    assert_eq!(merged.unpaired_en_count, 1);
    assert!(
        merged
            .diagnostics
            .iter()
            .any(|d| d.code == DiagnosticCode::PartialOverlapKeptSeparate)
    );
    assert!(
        merged
            .diagnostics
            .iter()
            .any(|d| d.code == DiagnosticCode::UnpairedEvent)
    );
}

#[test]
fn flux_v1_preset_migration_and_reference_extraction() {
    let flux_path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../FLUX.zh-en.json");
    let raw = fs::read_to_string(&flux_path).unwrap();
    let (preset, diags) = parse_preset_json(&raw).unwrap();

    assert_eq!(preset.version, 2);
    assert_eq!(preset.reference_canvas.width, 1920);
    assert_eq!(preset.reference_canvas.height, 1080);
    assert!(preset.layout.chinese_first);
    assert_eq!(preset.chinese.color, "#FFFFFF");
    assert_eq!(preset.english.color, "#FF9200");
    assert!(preset.english.italic);
    assert!((preset.chinese.opacity - 1.0).abs() < 1e-5);
    assert!(
        diags
            .iter()
            .any(|d| d.code == DiagnosticCode::PresetV1Migrated)
    );

    // Cross-canvas scaling: 1920x1080 -> 3840x2160 doubles metrics.
    let scaled = preset.scaled_to(3840, 2160);
    assert!((scaled.chinese.size - preset.chinese.size * 2.0).abs() < 1e-4);
    assert!((scaled.layout.margin_horizontal - preset.layout.margin_horizontal * 2.0).abs() < 1e-4);

    // Reference extraction from event with weighted char selection + limitation diagnostics.
    let ref_ass = "\
[Script Info]
ScriptType: v4.00+
PlayResX: 1280
PlayResY: 720

[V4+ Styles]
Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding
Style: ZH,Microsoft YaHei,42,&H00FFFFFF,&H000000FF,&H00000000,&H80000000,0,0,0,0,100,100,0,0,1,2,1,2,40,80,30,1
Style: EN,Arial,28,&H0000B8FF,&H000000FF,&H00000000,&H80000000,0,-1,0,0,100,100,0,0,1,1.5,1,2,40,80,30,1

[Events]
Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text
Dialogue: 0,0:00:01.00,0:00:04.00,ZH,,0,0,0,,{\\blur1.5\\c&H0000FF&}红{\\c&HFFFFFF&}这是一段很长的白色中文字幕\\N{\\rEN}This is a long English reference line
";
    let doc = parse_subtitle_bytes(ref_ass.as_bytes(), Some(Path::new("ref.ass")), None).unwrap();
    let ex_ev = extract_from_event(&doc, 1, Some("RefEvent")).unwrap();
    assert_eq!(ex_ev.preset.chinese.color, "#FFFFFF", "Weighted majority should pick white over 1 red char");
    assert_eq!(ex_ev.preset.english.color, "#FFB800", "\\rEN should resolve EN style color");
    assert!(ex_ev.preset.english.italic);
    assert_eq!(ex_ev.preset.reference_canvas.width, 1280);
    assert!(
        ex_ev
            .diagnostics
            .iter()
            .any(|d| d.code == DiagnosticCode::ReferenceExtractionLimitation)
    );

    let ex_st = extract_from_styles(&doc, "ZH", "EN", Some("RefStyles")).unwrap();
    assert_eq!(ex_st.preset.chinese.font, "Microsoft YaHei");
    assert_eq!(ex_st.preset.english.font, "Arial");
}

#[test]
fn concurrent_16_thread_atomic_write_non_overwriting() {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("out.ass");
    let source = dir.path().join("src.ass");
    fs::write(&source, b"PROTECTED_SOURCE").unwrap();

    let protected = Arc::new(HashSet::from([source.clone()]));
    let handles: Vec<_> = (0..16)
        .map(|i| {
            let t = target.clone();
            let p = Arc::clone(&protected);
            thread::spawn(move || {
                let payload = format!("THREAD_{i:02}_CONTENT");
                atomic_write_non_overwriting(&t, payload.as_bytes(), &p).unwrap()
            })
        })
        .collect();

    let mut paths = HashSet::new();
    for h in handles {
        let written = h.join().unwrap();
        assert!(paths.insert(written.clone()), "Duplicate target path: {}", written.display());
    }
    assert_eq!(paths.len(), 16);
    assert_eq!(fs::read_to_string(&source).unwrap(), "PROTECTED_SOURCE");

    // Ensure zero leftover `.tmp` files.
    for entry in fs::read_dir(dir.path()).unwrap() {
        let name = entry.unwrap().file_name().to_string_lossy().to_string();
        assert!(!name.ends_with(".tmp"), "Leftover temp file found: {name}");
    }
}

#[test]
fn file_size_precheck_and_cancellable_mkv_scan() {
    use std::sync::atomic::AtomicBool;
    use twinsub_core::{ScanOptions, check_file_size_limit, scan_subtitle_files_with_options};

    // Pre-read size guard rejects > HARD_FILE_SIZE_LIMIT (64 MiB) and allows exact boundary.
    let hard = 64 * 1024 * 1024u64;
    assert!(check_file_size_limit(hard).is_ok());
    assert!(check_file_size_limit(hard + 1).is_err());

    let dir = tempfile::tempdir().unwrap();
    let sub_dir = dir.path().join("Season 1");
    fs::create_dir_all(&sub_dir).unwrap();
    fs::write(sub_dir.join("ep01.ass"), b"[Script Info]\n").unwrap();
    fs::write(sub_dir.join("ep01.mkv"), b"fake").unwrap();
    fs::write(sub_dir.join("notes.txt"), b"ignore").unwrap();

    let mut progress_hits = 0usize;
    let res = scan_subtitle_files_with_options(
        dir.path(),
        ScanOptions { include_mkv: true },
        None,
        |_p| {
            progress_hits += 1;
        },
    );
    assert!(!res.cancelled);
    assert_eq!(res.files.len(), 1);
    assert_eq!(res.mkv_files.len(), 1);
    assert!(progress_hits >= 1);

    let res_no_mkv = scan_subtitle_files_with_options(
        dir.path(),
        ScanOptions { include_mkv: false },
        None,
        |_| {},
    );
    assert_eq!(res_no_mkv.files.len(), 1);
    assert!(res_no_mkv.mkv_files.is_empty());

    let cancel = AtomicBool::new(true);
    let res_cancelled = scan_subtitle_files_with_options(
        dir.path(),
        ScanOptions { include_mkv: true },
        Some(&cancel),
        |_| {},
    );
    assert!(res_cancelled.cancelled);
    assert!(res_cancelled.files.is_empty());
}

#[test]
fn cjk_override_tags_and_preamble_never_panic_on_utf8_boundaries() {
    let ass = "\
中文注释行不应引发切片越界
[Script Info]
ScriptType: v4.00+
PlayResX: 1920
PlayResY: 1080

[V4+ Styles]
Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding
Style: 中文字幕,微软雅黑,50,&H00FFFFFF,&H000000FF,&H00000000,&H80000000,0,0,0,0,100,100,0,0,1,2,1,2,60,60,40,1

[Events]
Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text
Dialogue: 0,0:00:01.00,0:00:04.00,中文字幕,,0,0,0,,{\\fn微软雅黑}第一行\\N{\\fn文泉驿微米黑}Second line
Dialogue: 0,0:00:05.00,0:00:08.00,中文字幕,,0,0,0,,{\\r中文字幕}重置测试\\NReset test
Dialogue: 0,0:00:09.00,0:00:12.00,中文字幕,,0,0,0,,{\\特效}保护测试\\NProtected test
";
    let doc = parse_subtitle_bytes(ass.as_bytes(), Some(Path::new("cjk_tags.ass")), None).unwrap();
    assert_eq!(doc.ass.events.len(), 3);
    let preset = builtin_presets().into_iter().next().unwrap();
    let res = convert_document(&doc, &preset, &ConvertOptions::default());
    assert!(res.ass_text.contains("第一行"));
    assert!(res.ass_text.contains("{\\特效}保护测试"));
}
