use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand, ValueEnum};
use rayon::prelude::*;
use serde::Serialize;

use twinsub_core::{
    ConvertOptions, Diagnostic, MergeRoleHint, OutputMode, PresetV2, TransformMode,
    atomic_write_non_overwriting, build_micro_ass_for_event, convert_document, extract_from_event,
    extract_from_styles, find_builtin_preset, merge_dual_files, parse_preset_json,
    parse_subtitle_bytes, parse_subtitle_file, scan_subtitle_files,
};
use twinsub_mkv::{extract_mkv_tracks, probe_mkv_tracks};
use twinsub_render_client::{
    BackdropMode, RenderFrameRequest, RenderWorkerSupervisor, WorkerConfig, encode_rgba_to_png,
};

#[derive(Parser)]
#[command(
    name = "twinsub",
    version,
    about = "TwinSub v2 — lossless bilingual subtitle styler (CLI)"
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Clone, Copy, ValueEnum)]
enum OutputModeArg {
    Inline,
    Dual,
}

impl From<OutputModeArg> for OutputMode {
    fn from(value: OutputModeArg) -> Self {
        match value {
            OutputModeArg::Inline => OutputMode::InlineSingleEvent,
            OutputModeArg::Dual => OutputMode::DualStyleEvents,
        }
    }
}

#[derive(Clone, Copy, ValueEnum)]
enum ZhFirstArg {
    Auto,
    A,
    B,
}

impl From<ZhFirstArg> for MergeRoleHint {
    fn from(value: ZhFirstArg) -> Self {
        match value {
            ZhFirstArg::Auto => MergeRoleHint::Auto,
            ZhFirstArg::A => MergeRoleHint::FirstIsChinese,
            ZhFirstArg::B => MergeRoleHint::SecondIsChinese,
        }
    }
}

#[derive(Clone, Copy, ValueEnum)]
enum BackdropArg {
    Dark,
    Light,
    Transparent,
}

impl From<BackdropArg> for BackdropMode {
    fn from(v: BackdropArg) -> Self {
        match v {
            BackdropArg::Dark => BackdropMode::Dark,
            BackdropArg::Light => BackdropMode::Light,
            BackdropArg::Transparent => BackdropMode::Transparent,
        }
    }
}

#[derive(Subcommand)]
enum Commands {
    /// Inspect a subtitle file: encoding, PlayRes, style recommendations, and diagnostics.
    Inspect {
        input: PathBuf,
        #[arg(long)]
        encoding: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Convert a single subtitle file or a directory of subtitles to styled ASS.
    Convert {
        input: PathBuf,
        #[arg(long)]
        preset: String,
        #[arg(long)]
        out: Option<PathBuf>,
        #[arg(long)]
        out_dir: Option<PathBuf>,
        #[arg(long)]
        force: bool,
        #[arg(long, default_value_t = 4)]
        jobs: usize,
        #[arg(long)]
        merge_dual_events: bool,
        #[arg(long, value_enum)]
        output_mode: Option<OutputModeArg>,
        #[arg(long)]
        encoding: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Merge two single-language subtitle files into one styled bilingual ASS file.
    Merge {
        file_a: PathBuf,
        file_b: PathBuf,
        #[arg(long)]
        preset: String,
        #[arg(long)]
        out: PathBuf,
        #[arg(long)]
        force: bool,
        #[arg(long, value_enum, default_value_t = ZhFirstArg::Auto)]
        zh_first: ZhFirstArg,
        #[arg(long, value_enum)]
        output_mode: Option<OutputModeArg>,
        #[arg(long)]
        encoding: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Extract a Preset v2 JSON from a reference ASS file.
    Extract {
        input: PathBuf,
        #[arg(long, conflicts_with_all = ["zh_style", "en_style"])]
        event: Option<usize>,
        #[arg(long, requires = "en_style")]
        zh_style: Option<String>,
        #[arg(long, requires = "zh_style")]
        en_style: Option<String>,
        #[arg(long)]
        name: Option<String>,
        #[arg(long)]
        out: PathBuf,
        #[arg(long)]
        encoding: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Render a static preview PNG via the isolated libass render worker.
    Preview {
        input: PathBuf,
        #[arg(long)]
        preset: String,
        #[arg(long)]
        event: usize,
        #[arg(long)]
        out: PathBuf,
        #[arg(long)]
        width: Option<u32>,
        #[arg(long)]
        height: Option<u32>,
        #[arg(long, value_enum, default_value_t = BackdropArg::Dark)]
        bg: BackdropArg,
        #[arg(long)]
        force: bool,
        #[arg(long)]
        encoding: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Probe or extract embedded subtitle tracks from an MKV file (pure Rust, zero FFmpeg).
    Mkv {
        #[command(subcommand)]
        action: MkvCommands,
    },
}

#[derive(Subcommand)]
enum MkvCommands {
    /// List embedded subtitle tracks inside an MKV file without scanning video data.
    Tracks {
        input: PathBuf,
        #[arg(long)]
        json: bool,
    },
    /// Extract embedded text subtitle tracks (optionally styling them with a preset).
    Extract {
        input: PathBuf,
        #[arg(long)]
        track: Vec<u64>,
        #[arg(long)]
        preset: Option<String>,
        #[arg(long)]
        out_dir: Option<PathBuf>,
        #[arg(long)]
        force: bool,
        #[arg(long)]
        json: bool,
    },
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct InspectReport {
    file: String,
    source_format: twinsub_core::model::ast::SourceFormat,
    encoding_detected: String,
    had_bom: bool,
    play_res: twinsub_core::model::ast::PlayResInfo,
    total_events: usize,
    protected_events: usize,
    needs_confirmation_events: usize,
    dual_event_pairs: usize,
    style_recommendations: Vec<twinsub_core::model::ir::StyleRecommendation>,
    diagnostics: Vec<Diagnostic>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct FileConvertOutcome {
    input: String,
    output: Option<String>,
    ok: bool,
    error: Option<String>,
    stats: Option<twinsub_core::ConvertStats>,
    diagnostics: Vec<Diagnostic>,
}

fn load_preset(spec: &str) -> Result<(PresetV2, Vec<Diagnostic>)> {
    if let Some(builtin) = find_builtin_preset(spec) {
        return Ok((builtin, Vec::new()));
    }
    let path = Path::new(spec);
    if path.exists() {
        let content = fs::read_to_string(path)
            .with_context(|| format!("Failed to read preset file '{}'", path.display()))?;
        let (preset, diags) = parse_preset_json(&content)
            .with_context(|| format!("Failed to parse preset file '{}'", path.display()))?;
        return Ok((preset, diags));
    }
    bail!(
        "Preset '{spec}' not found as a built-in preset ID/name or existing JSON file path."
    );
}

fn default_output_path(input: &Path) -> PathBuf {
    let parent = input.parent().unwrap_or_else(|| Path::new("."));
    let stem = input
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "subtitle".to_string());
    parent.join(format!("{stem}.twinsub.ass"))
}

fn main() -> Result<()> {
    let cli = Cli::parse();

    match cli.command {
        Commands::Inspect {
            input,
            encoding,
            json,
        } => {
            let doc = parse_subtitle_file(&input, encoding.as_deref())
                .with_context(|| format!("Failed to inspect '{}'", input.display()))?;
            let report = InspectReport {
                file: input.display().to_string(),
                source_format: doc.ass.source_format,
                encoding_detected: doc.ass.encoding_detected.clone(),
                had_bom: doc.ass.had_bom,
                play_res: doc.ass.play_res,
                total_events: doc.ass.events.len(),
                protected_events: doc.protected_event_count(),
                needs_confirmation_events: doc.needs_confirmation_count(),
                dual_event_pairs: doc.dual_event_pairs.len(),
                style_recommendations: doc.style_recommendations.clone(),
                diagnostics: doc.diagnostics.clone(),
            };
            if json {
                println!("{}", serde_json::to_string_pretty(&report)?);
            } else {
                println!("File: {}", report.file);
                println!(
                    "Format: {:?} | Encoding: {} (BOM: {}) | PlayRes: {}x{}{}",
                    report.source_format,
                    report.encoding_detected,
                    report.had_bom,
                    report.play_res.effective_x,
                    report.play_res.effective_y,
                    if report.play_res.was_inferred {
                        " (inferred)"
                    } else {
                        ""
                    }
                );
                println!(
                    "Events: {} | Protected: {} | Dual-event pairs: {} | Needs confirmation: {}",
                    report.total_events,
                    report.protected_events,
                    report.dual_event_pairs,
                    report.needs_confirmation_events
                );
                println!("Styles:");
                for sr in &report.style_recommendations {
                    let flag = if sr.recommended { "[REC]" } else { "[SKIP]" };
                    let reason = sr
                        .exclude_reason
                        .as_deref()
                        .map(|r| format!(" ({r})"))
                        .unwrap_or_default();
                    println!(
                        "  {} {} — {} events ({} protected, {:.0}% bilingual){}",
                        flag,
                        sr.style_name,
                        sr.event_count,
                        sr.protected_count,
                        sr.bilingual_ratio * 100.0,
                        reason
                    );
                }
                if !report.diagnostics.is_empty() {
                    println!("Diagnostics ({}):", report.diagnostics.len());
                    for d in &report.diagnostics {
                        println!("  [{:?}/{:?}] {}", d.severity, d.code, d.message);
                    }
                }
            }
        }

        Commands::Convert {
            input,
            preset,
            out,
            out_dir,
            force,
            jobs,
            merge_dual_events,
            output_mode,
            encoding,
            json,
        } => {
            let (preset_v2, preset_diags) = load_preset(&preset)?;
            let options = ConvertOptions {
                mode: if force {
                    TransformMode::Force
                } else {
                    TransformMode::Normal
                },
                selected_styles: None,
                excluded_events: HashSet::new(),
                order_overrides: Default::default(),
                merge_dual_events,
                output_mode_override: output_mode.map(Into::into),
            };

            if input.is_dir() {
                if out.is_some() {
                    bail!("--out cannot be used when input is a directory; use --out-dir instead.");
                }
                let scan = scan_subtitle_files(&input);
                let protected_sources: HashSet<PathBuf> = scan.files.iter().cloned().collect();
                let target_dir = out_dir.unwrap_or_else(|| input.clone());
                let bounded_jobs = jobs.clamp(1, 16);
                let pool = rayon::ThreadPoolBuilder::new()
                    .num_threads(bounded_jobs)
                    .build()?;

                let outcomes: Vec<FileConvertOutcome> = pool.install(|| {
                    scan.files
                        .par_iter()
                        .map(|file| {
                            let rel = file.strip_prefix(&input).unwrap_or(file.as_path());
                            let stem = rel
                                .file_stem()
                                .map(|s| s.to_string_lossy().to_string())
                                .unwrap_or_else(|| "subtitle".to_string());
                            let rel_parent = rel.parent().unwrap_or_else(|| Path::new(""));
                            let target = target_dir.join(rel_parent).join(format!("{stem}.ass"));

                            match parse_subtitle_file(file, encoding.as_deref()) {
                                Ok(doc) => {
                                    let res = convert_document(&doc, &preset_v2, &options);
                                    let mut diags = preset_diags.clone();
                                    diags.extend(res.diagnostics);
                                    match atomic_write_non_overwriting(
                                        &target,
                                        res.ass_text.as_bytes(),
                                        &protected_sources,
                                    ) {
                                        Ok(written) => FileConvertOutcome {
                                            input: file.display().to_string(),
                                            output: Some(written.display().to_string()),
                                            ok: true,
                                            error: None,
                                            stats: Some(res.stats),
                                            diagnostics: diags,
                                        },
                                        Err(e) => FileConvertOutcome {
                                            input: file.display().to_string(),
                                            output: None,
                                            ok: false,
                                            error: Some(e.to_string()),
                                            stats: None,
                                            diagnostics: diags,
                                        },
                                    }
                                }
                                Err(e) => FileConvertOutcome {
                                    input: file.display().to_string(),
                                    output: None,
                                    ok: false,
                                    error: Some(e.to_string()),
                                    stats: None,
                                    diagnostics: Vec::new(),
                                },
                            }
                        })
                        .collect()
                });

                let ok_count = outcomes.iter().filter(|o| o.ok).count();
                let fail_count = outcomes.len() - ok_count;
                if json {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&serde_json::json!({
                            "total": outcomes.len(),
                            "succeeded": ok_count,
                            "failed": fail_count,
                            "scanDiagnostics": scan.diagnostics,
                            "files": outcomes,
                        }))?
                    );
                } else {
                    for o in &outcomes {
                        if o.ok {
                            println!(
                                "OK  {} -> {}",
                                o.input,
                                o.output.as_deref().unwrap_or("")
                            );
                        } else {
                            eprintln!(
                                "ERR {} — {}",
                                o.input,
                                o.error.as_deref().unwrap_or("unknown error")
                            );
                        }
                    }
                    println!("Done: {ok_count} succeeded, {fail_count} failed.");
                }
                if fail_count > 0 {
                    std::process::exit(1);
                }
            } else {
                let doc = parse_subtitle_file(&input, encoding.as_deref())
                    .with_context(|| format!("Failed to parse '{}'", input.display()))?;
                let res = convert_document(&doc, &preset_v2, &options);
                let mut protected_sources = HashSet::new();
                protected_sources.insert(input.clone());
                let target = out.unwrap_or_else(|| {
                    if let Some(dir) = out_dir {
                        let stem = input
                            .file_stem()
                            .map(|s| s.to_string_lossy().to_string())
                            .unwrap_or_else(|| "subtitle".to_string());
                        dir.join(format!("{stem}.ass"))
                    } else {
                        default_output_path(&input)
                    }
                });
                let written = atomic_write_non_overwriting(
                    &target,
                    res.ass_text.as_bytes(),
                    &protected_sources,
                )?;
                let mut diags = preset_diags;
                diags.extend(res.diagnostics);
                let outcome = FileConvertOutcome {
                    input: input.display().to_string(),
                    output: Some(written.display().to_string()),
                    ok: true,
                    error: None,
                    stats: Some(res.stats),
                    diagnostics: diags,
                };
                if json {
                    println!("{}", serde_json::to_string_pretty(&outcome)?);
                } else {
                    let st = outcome.stats.as_ref().unwrap();
                    println!(
                        "Wrote {} ({} transformed, {} protected, {} passthrough)",
                        written.display(),
                        st.transformed_events,
                        st.protected_events,
                        st.passthrough_events
                    );
                }
            }
        }

        Commands::Merge {
            file_a,
            file_b,
            preset,
            out,
            force,
            zh_first,
            output_mode,
            encoding,
            json,
        } => {
            let (preset_v2, mut diags) = load_preset(&preset)?;
            let doc_a = parse_subtitle_file(&file_a, encoding.as_deref())
                .with_context(|| format!("Failed to parse '{}'", file_a.display()))?;
            let doc_b = parse_subtitle_file(&file_b, encoding.as_deref())
                .with_context(|| format!("Failed to parse '{}'", file_b.display()))?;
            let merged = merge_dual_files(&doc_a, &doc_b, zh_first.into());

            let options = ConvertOptions {
                mode: if force {
                    TransformMode::Force
                } else {
                    TransformMode::Normal
                },
                selected_styles: None,
                excluded_events: HashSet::new(),
                order_overrides: Default::default(),
                merge_dual_events: true,
                output_mode_override: output_mode.map(Into::into),
            };
            let res = convert_document(&merged.document, &preset_v2, &options);
            diags.extend(res.diagnostics);

            let mut protected = HashSet::new();
            protected.insert(file_a.clone());
            protected.insert(file_b.clone());
            let written =
                atomic_write_non_overwriting(&out, res.ass_text.as_bytes(), &protected)?;

            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "output": written.display().to_string(),
                        "pairedCount": merged.paired_count,
                        "partialOverlapCount": merged.partial_overlap_count,
                        "unpairedZhCount": merged.unpaired_zh_count,
                        "unpairedEnCount": merged.unpaired_en_count,
                        "stats": res.stats,
                        "diagnostics": diags,
                    }))?
                );
            } else {
                println!(
                    "Merged -> {} (paired: {}, partial-overlap kept separate: {}, unpaired ZH: {}, unpaired EN: {})",
                    written.display(),
                    merged.paired_count,
                    merged.partial_overlap_count,
                    merged.unpaired_zh_count,
                    merged.unpaired_en_count
                );
            }
        }

        Commands::Extract {
            input,
            event,
            zh_style,
            en_style,
            name,
            out,
            encoding,
            json,
        } => {
            let doc = parse_subtitle_file(&input, encoding.as_deref())
                .with_context(|| format!("Failed to parse '{}'", input.display()))?;
            let extracted = if let Some(ev_id) = event {
                extract_from_event(&doc, ev_id, name.as_deref())?
            } else if let (Some(zh), Some(en)) = (zh_style.as_deref(), en_style.as_deref()) {
                extract_from_styles(&doc, zh, en, name.as_deref())?
            } else {
                bail!("Specify either --event <id> or both --zh-style <name> and --en-style <name>.");
            };

            let preset_json = serde_json::to_string_pretty(&extracted.preset)?;
            let mut protected = HashSet::new();
            protected.insert(input.clone());
            let written =
                atomic_write_non_overwriting(&out, preset_json.as_bytes(), &protected)?;

            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "output": written.display().to_string(),
                        "preset": extracted.preset,
                        "diagnostics": extracted.diagnostics,
                    }))?
                );
            } else {
                println!(
                    "Extracted preset '{}' -> {} (canvas {}x{})",
                    extracted.preset.name,
                    written.display(),
                    extracted.preset.reference_canvas.width,
                    extracted.preset.reference_canvas.height
                );
                for d in &extracted.diagnostics {
                    println!("  [{:?}] {}", d.code, d.message);
                }
            }
        }

        Commands::Preview {
            input,
            preset,
            event,
            out,
            width,
            height,
            bg,
            force,
            encoding,
            json,
        } => {
            let (preset_v2, diags) = load_preset(&preset)?;
            let doc = parse_subtitle_file(&input, encoding.as_deref())
                .with_context(|| format!("Failed to parse '{}'", input.display()))?;
            let ev = doc
                .ass
                .find_event(event)
                .with_context(|| format!("Event #{event} not found in '{}'", input.display()))?;
            let options = ConvertOptions {
                mode: if force {
                    TransformMode::Force
                } else {
                    TransformMode::Normal
                },
                ..Default::default()
            };
            let micro = build_micro_ass_for_event(&doc, event, &preset_v2, &options)
                .with_context(|| format!("Failed building Micro-ASS for event #{event}"))?;
            let target_w = width.unwrap_or(doc.ass.play_res.effective_x);
            let target_h = height.unwrap_or(doc.ass.play_res.effective_y);
            let timestamp_ms = (ev.time.start.to_ms() + ev.time.duration_cs() as u64 * 5) as i64;

            let mut supervisor = RenderWorkerSupervisor::new(WorkerConfig::default())
                .context("Failed to start isolated libass render worker")?;
            let frame = supervisor
                .render_frame(&RenderFrameRequest {
                    width: target_w,
                    height: target_h,
                    timestamp_ms,
                    ass_utf8: micro.ass_text.into_bytes(),
                    refresh_fonts: false,
                    crop_rect: None,
                })
                .context("Render worker failed rendering preview frame")?;
            let png_bytes =
                encode_rgba_to_png(&frame.rgba_premultiplied, frame.width, frame.height, bg.into())?;

            let mut protected = HashSet::new();
            protected.insert(input.clone());
            let written = atomic_write_non_overwriting(&out, &png_bytes, &protected)?;

            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "output": written.display().to_string(),
                        "width": frame.width,
                        "height": frame.height,
                        "dirtyRect": frame.dirty_rect,
                        "renderTimeUs": frame.render_time_us,
                        "microAssBytes": micro.byte_len,
                        "missingFonts": frame.missing_fonts,
                        "warnings": frame.warnings,
                        "diagnostics": diags,
                    }))?
                );
            } else {
                println!(
                    "Preview -> {} ({}x{}, {:.2}ms, Micro-ASS {} bytes)",
                    written.display(),
                    frame.width,
                    frame.height,
                    frame.render_time_us as f64 / 1000.0,
                    micro.byte_len
                );
                if !frame.missing_fonts.is_empty() {
                    println!("  Missing fonts: {}", frame.missing_fonts.join(", "));
                }
            }
        }

        Commands::Mkv { action } => match action {
            MkvCommands::Tracks { input, json } => {
                let probe = probe_mkv_tracks(&input)
                    .with_context(|| format!("Failed to probe MKV '{}'", input.display()))?;
                if json {
                    println!("{}", serde_json::to_string_pretty(&probe)?);
                } else {
                    println!(
                        "MKV: {} ({:.1} MB) — {} subtitle track(s)",
                        probe.file_name,
                        probe.file_size_bytes as f64 / (1024.0 * 1024.0),
                        probe.tracks.len()
                    );
                    for t in &probe.tracks {
                        let status = if t.supported { "OK" } else { "UNSUPPORTED" };
                        let lang = t.language.as_deref().unwrap_or("-");
                        let name = t.name.as_deref().unwrap_or("");
                        println!(
                            "  #{} [{}] {} lang={} {}{}{}",
                            t.track_number,
                            status,
                            t.codec_id,
                            lang,
                            name,
                            if t.is_default { " (default)" } else { "" },
                            if t.is_forced { " (forced)" } else { "" },
                        );
                        if let Some(reason) = &t.unsupported_reason {
                            println!("      Note: {reason}");
                        }
                    }
                }
            }
            MkvCommands::Extract {
                input,
                track,
                preset,
                out_dir,
                force,
                json,
            } => {
                let loaded_preset = if let Some(spec) = preset.as_deref() {
                    Some(load_preset(spec)?.0)
                } else {
                    None
                };
                let extracted = extract_mkv_tracks(&input, &track, None, |_| {})
                    .with_context(|| format!("Failed to extract MKV '{}'", input.display()))?;
                let target_dir = out_dir.unwrap_or_else(|| {
                    input
                        .parent()
                        .unwrap_or_else(|| Path::new("."))
                        .to_path_buf()
                });
                let video_stem = input
                    .file_stem()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_else(|| "video".to_string());
                let protected = HashSet::from([input.clone()]);
                let mut report_items = Vec::with_capacity(extracted.len());

                for item in extracted {
                    let (target, bytes, styled_stats, mut diags) =
                        if let Some(preset_v2) = &loaded_preset {
                            let doc = parse_subtitle_bytes(
                                item.content.as_bytes(),
                                Some(Path::new(&item.suggested_filename)),
                                Some("utf-8"),
                            )?;
                            let opts = ConvertOptions {
                                mode: if force {
                                    TransformMode::Force
                                } else {
                                    TransformMode::Normal
                                },
                                ..Default::default()
                            };
                            let res = convert_document(&doc, preset_v2, &opts);
                            let lang_tag = item
                                .info
                                .language
                                .clone()
                                .filter(|s| !s.trim().is_empty())
                                .unwrap_or_else(|| format!("track{}", item.info.track_number));
                            let out_name = format!("{video_stem}.{lang_tag}.twinsub.ass");
                            (
                                target_dir.join(out_name),
                                res.ass_text.into_bytes(),
                                Some(res.stats),
                                res.diagnostics,
                            )
                        } else {
                            (
                                target_dir.join(&item.suggested_filename),
                                item.content.into_bytes(),
                                None,
                                Vec::new(),
                            )
                        };
                    let written = atomic_write_non_overwriting(&target, &bytes, &protected)?;
                    if !json {
                        println!(
                            "Track #{} ({}) -> {} ({} cues)",
                            item.info.track_number,
                            item.info.codec_id,
                            written.display(),
                            item.cue_count
                        );
                    }
                    report_items.push(serde_json::json!({
                        "trackNumber": item.info.track_number,
                        "codecId": item.info.codec_id,
                        "output": written.display().to_string(),
                        "cueCount": item.cue_count,
                        "stats": styled_stats,
                        "mkvDiagnostics": item.diagnostics,
                        "diagnostics": diags.drain(..).collect::<Vec<_>>(),
                    }));
                }

                if json {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&serde_json::json!({
                            "source": input.display().to_string(),
                            "tracks": report_items,
                        }))?
                    );
                }
            }
        },
    }

    Ok(())
}
