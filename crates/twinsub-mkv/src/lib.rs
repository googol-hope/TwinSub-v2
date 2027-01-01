use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use flate2::read::ZlibDecoder;
use matroska_demuxer::{
    ContentCompAlgo, ContentEncoding, ContentEncodingValue, Frame, MatroskaFile, TrackEntry,
    TrackType,
};
use serde::{Deserialize, Serialize};
use thiserror::Error;

const MAX_DECOMPRESSED_PACKET_BYTES: u64 = 4 * 1024 * 1024;
const PROGRESS_BYTE_INTERVAL: u64 = 256 * 1024;
const PROGRESS_CUE_INTERVAL: usize = 64;
const DEFAULT_FALLBACK_DURATION_NS: u128 = 2_000_000_000;

#[derive(Debug, Error)]
pub enum MkvError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("MKV demux error: {0}")]
    Demux(String),

    #[error("Subtitle track #{0} not found")]
    TrackNotFound(u64),

    #[error("Subtitle track #{track} uses unsupported codec '{codec_id}'")]
    UnsupportedTrack { track: u64, codec_id: String },

    #[error("Subtitle track #{0} is encrypted and cannot be extracted")]
    EncryptedTrack(u64),

    #[error("Failed to decompress track data: {0}")]
    DecompressionFailed(String),

    #[error("MKV extraction cancelled")]
    Cancelled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MkvSubtitleCodec {
    Ass,
    Ssa,
    Srt,
    WebVtt,
    BitmapUnsupported,
    OtherUnsupported,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MkvSubtitleTrackInfo {
    pub track_number: u64,
    pub codec_id: String,
    pub codec: MkvSubtitleCodec,
    pub supported: bool,
    pub unsupported_reason: Option<String>,
    pub language: Option<String>,
    pub name: Option<String>,
    pub is_default: bool,
    pub is_forced: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MkvProbeResult {
    pub file_name: String,
    pub file_size_bytes: u64,
    pub duration_ms: Option<u64>,
    pub tracks: Vec<MkvSubtitleTrackInfo>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MkvExtractProgress {
    pub bytes_read: u64,
    pub total_bytes: u64,
    pub cues_extracted: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtractedSubtitleTrack {
    pub info: MkvSubtitleTrackInfo,
    pub suggested_extension: String,
    pub suggested_filename: String,
    pub content: String,
    pub cue_count: usize,
    pub diagnostics: Vec<String>,
}

fn classify_codec(codec_id: &str) -> (MkvSubtitleCodec, bool, Option<String>) {
    let upper = codec_id.trim().to_ascii_uppercase();
    match upper.as_str() {
        "S_TEXT/ASS" => (MkvSubtitleCodec::Ass, true, None),
        "S_TEXT/SSA" => (MkvSubtitleCodec::Ssa, true, None),
        "S_TEXT/UTF8" => (MkvSubtitleCodec::Srt, true, None),
        "S_TEXT/WEBVTT" => (MkvSubtitleCodec::WebVtt, true, None),
        "S_HDMV/PGS" | "S_VOBSUB" | "S_DVBSUB" | "S_HDMV/TEXTST" => (
            MkvSubtitleCodec::BitmapUnsupported,
            false,
            Some("图形字幕轨（需 OCR 识别，TwinSub 不支持直接美化）".to_string()),
        ),
        _ => (
            MkvSubtitleCodec::OtherUnsupported,
            false,
            Some(format!("不支持的字幕编码: {codec_id}")),
        ),
    }
}

fn build_track_info(track: &TrackEntry) -> MkvSubtitleTrackInfo {
    let codec_id = track.codec_id().to_string();
    let (codec, supported, unsupported_reason) = classify_codec(&codec_id);
    let language = track
        .language()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let name = track
        .name()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    MkvSubtitleTrackInfo {
        track_number: track.track_number().get(),
        codec_id,
        codec,
        supported,
        unsupported_reason,
        language,
        name,
        is_default: track.flag_default(),
        is_forced: track.flag_forced(),
    }
}

fn sanitize_filename_segment(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
            out.push(ch);
        }
    }
    out
}

fn suggested_ext(codec: MkvSubtitleCodec) -> &'static str {
    match codec {
        MkvSubtitleCodec::Ass => "ass",
        MkvSubtitleCodec::Ssa => "ssa",
        MkvSubtitleCodec::Srt => "srt",
        MkvSubtitleCodec::WebVtt => "vtt",
        MkvSubtitleCodec::BitmapUnsupported | MkvSubtitleCodec::OtherUnsupported => "sub",
    }
}

fn suggested_filename(video_stem: &str, info: &MkvSubtitleTrackInfo) -> String {
    let ext = suggested_ext(info.codec);
    let lang_tag = info
        .language
        .as_deref()
        .map(sanitize_filename_segment)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| format!("track{}", info.track_number));
    format!("{video_stem}.{lang_tag}.track{}.{ext}", info.track_number)
}

/// Probe Matroska metadata and list subtitle tracks without scanning media Clusters.
pub fn probe_mkv_tracks(path: &Path) -> Result<MkvProbeResult, MkvError> {
    let file = File::open(path)?;
    let file_size_bytes = file.metadata()?.len();
    let reader = BufReader::new(file);
    let mkv = MatroskaFile::open(reader).map_err(|e| MkvError::Demux(e.to_string()))?;

    let info = mkv.info();
    let ts_scale = info.timestamp_scale().get() as f64;
    let duration_ms = info
        .duration()
        .map(|d| ((d * ts_scale) / 1_000_000.0).round().max(0.0) as u64);

    let tracks = mkv
        .tracks()
        .iter()
        .filter(|t| t.track_type() == TrackType::Subtitle)
        .map(build_track_info)
        .collect();

    let file_name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();

    Ok(MkvProbeResult {
        file_name,
        file_size_bytes,
        duration_ms,
        tracks,
    })
}

struct ProgressReader<R> {
    inner: R,
    position: Arc<AtomicU64>,
}

impl<R> ProgressReader<R> {
    fn new(inner: R, position: Arc<AtomicU64>) -> Self {
        Self { inner, position }
    }
}

impl<R: Read> Read for ProgressReader<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.inner.read(buf)?;
        self.position.fetch_add(n as u64, Ordering::Relaxed);
        Ok(n)
    }
}

impl<R: Seek> Seek for ProgressReader<R> {
    fn seek(&mut self, pos: SeekFrom) -> std::io::Result<u64> {
        let new_pos = self.inner.seek(pos)?;
        self.position.store(new_pos, Ordering::Relaxed);
        Ok(new_pos)
    }
}

#[derive(Clone)]
struct EncodingRule {
    order: u64,
    scope: u64,
    is_encrypted: bool,
    compression_algo: Option<ContentCompAlgo>,
    compression_settings: Vec<u8>,
}

fn collect_encoding_rules(encodings: Option<&[ContentEncoding]>) -> Vec<EncodingRule> {
    let Some(encs) = encodings else {
        return Vec::new();
    };
    let mut rules: Vec<EncodingRule> = encs
        .iter()
        .map(|enc: &ContentEncoding| {
            let (is_encrypted, algo, settings) = match enc.encoding() {
                ContentEncodingValue::Compression(comp) => (
                    false,
                    Some(comp.algo()),
                    comp.settings().unwrap_or(&[]).to_vec(),
                ),
                ContentEncodingValue::Encryption(_) => (true, None, Vec::new()),
                ContentEncodingValue::Unknown => (false, None, Vec::new()),
            };
            EncodingRule {
                order: enc.order(),
                scope: enc.scope(),
                is_encrypted,
                compression_algo: algo,
                compression_settings: settings,
            }
        })
        .collect();
    // Reverse order when decoding (highest order was applied last during muxing).
    rules.sort_by(|a, b| b.order.cmp(&a.order));
    rules
}

fn apply_content_decoding(
    track_number: u64,
    rules: &[EncodingRule],
    scope_bit: u64,
    input: &[u8],
) -> Result<Vec<u8>, MkvError> {
    let mut data = input.to_vec();
    for rule in rules {
        if rule.scope & scope_bit == 0 {
            continue;
        }
        if rule.is_encrypted {
            return Err(MkvError::EncryptedTrack(track_number));
        }
        if let Some(algo) = rule.compression_algo {
            match algo {
                ContentCompAlgo::Zlib => {
                    let decoder = ZlibDecoder::new(&data[..]);
                    let mut out = Vec::new();
                    let read_bytes = decoder
                        .take(MAX_DECOMPRESSED_PACKET_BYTES + 1)
                        .read_to_end(&mut out)
                        .map_err(|e| MkvError::DecompressionFailed(e.to_string()))?;
                    if read_bytes as u64 > MAX_DECOMPRESSED_PACKET_BYTES {
                        return Err(MkvError::DecompressionFailed(format!(
                            "track #{track_number} packet exceeded {} byte decompression cap",
                            MAX_DECOMPRESSED_PACKET_BYTES
                        )));
                    }
                    data = out;
                }
                ContentCompAlgo::Stripping => {
                    if !rule.compression_settings.is_empty() {
                        let mut out =
                            Vec::with_capacity(rule.compression_settings.len() + data.len());
                        out.extend_from_slice(&rule.compression_settings);
                        out.extend_from_slice(&data);
                        data = out;
                    }
                }
                other => {
                    return Err(MkvError::DecompressionFailed(format!(
                        "track #{track_number} uses unsupported compression algorithm {other:?}"
                    )));
                }
            }
        }
    }
    Ok(data)
}

struct TrackAccumulator {
    info: MkvSubtitleTrackInfo,
    encoding_rules: Vec<EncodingRule>,
    codec_private: Vec<u8>,
    default_duration_ns: Option<u128>,
    cues: Vec<RawCue>,
    missing_duration_count: usize,
    seq_counter: usize,
}

struct RawCue {
    seq: usize,
    read_order: i64,
    start_ns: u128,
    end_ns: u128,
    payload: Vec<u8>,
}

fn format_ass_timestamp(ns: u128) -> String {
    let cs_total = (ns.saturating_add(5_000_000)) / 10_000_000;
    let cs = cs_total % 100;
    let sec_total = cs_total / 100;
    let sec = sec_total % 60;
    let min_total = sec_total / 60;
    let min = min_total % 60;
    let hours = min_total / 60;
    format!("{hours}:{min:02}:{sec:02}.{cs:02}")
}

fn format_srt_or_vtt_timestamp(ns: u128, sep: char) -> String {
    let ms_total = (ns.saturating_add(500_000)) / 1_000_000;
    let ms = ms_total % 1000;
    let sec_total = ms_total / 1000;
    let sec = sec_total % 60;
    let min_total = sec_total / 60;
    let min = min_total % 60;
    let hours = min_total / 60;
    format!("{hours:02}:{min:02}:{sec:02}{sep}{ms:03}")
}

fn finalize_ass_track(acc: &mut TrackAccumulator) -> (String, Vec<String>) {
    let mut diagnostics = Vec::new();
    let header_raw = String::from_utf8_lossy(&acc.codec_private)
        .trim_start_matches('\u{FEFF}')
        .replace("\r\n", "\n")
        .replace('\r', "\n");

    let mut content = if header_raw.trim().is_empty() {
        diagnostics.push("Missing CodecPrivate header; synthesized default [Script Info]/[Events].".to_string());
        "[Script Info]\nScriptType: v4.00+\nWrapStyle: 0\n\n[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n".to_string()
    } else {
        let mut h = header_raw.trim_end().to_string();
        h.push('\n');
        let lower = h.to_ascii_lowercase();
        if !lower.contains("[events]") {
            h.push_str("\n[Events]\n");
            h.push_str("Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n");
        } else if let Some(ev_pos) = lower.rfind("[events]") {
            if !lower[ev_pos..].contains("format:") {
                h.push_str("Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n");
            }
        }
        h
    };

    struct ParsedAssLine {
        read_order: i64,
        start_ns: u128,
        seq: usize,
        line: String,
    }

    let mut lines = Vec::with_capacity(acc.cues.len());
    for cue in &acc.cues {
        let raw_text = String::from_utf8_lossy(&cue.payload);
        let trimmed = raw_text.trim_end_matches(['\r', '\n']);
        let parts: Vec<&str> = trimmed.splitn(9, ',').collect();
        let start_s = format_ass_timestamp(cue.start_ns);
        let end_s = format_ass_timestamp(cue.end_ns);
        if parts.len() == 9 {
            let read_order = parts[0].trim().parse::<i64>().unwrap_or(cue.read_order);
            let layer = parts[1];
            let style = parts[2];
            let name = parts[3];
            let ml = parts[4];
            let mr = parts[5];
            let mv = parts[6];
            let effect = parts[7];
            let text = parts[8];
            lines.push(ParsedAssLine {
                read_order,
                start_ns: cue.start_ns,
                seq: cue.seq,
                line: format!("Dialogue: {layer},{start_s},{end_s},{style},{name},{ml},{mr},{mv},{effect},{text}"),
            });
        } else {
            lines.push(ParsedAssLine {
                read_order: cue.read_order,
                start_ns: cue.start_ns,
                seq: cue.seq,
                line: format!("Dialogue: 0,{start_s},{end_s},Default,,0,0,0,,{trimmed}"),
            });
        }
    }

    lines.sort_by_key(|l| (l.read_order, l.start_ns, l.seq));
    for l in lines {
        content.push_str(&l.line);
        content.push('\n');
    }

    if acc.missing_duration_count > 0 {
        diagnostics.push(format!(
            "{} cue(s) lacked BlockDuration; fell back to track DefaultDuration or 2s.",
            acc.missing_duration_count
        ));
    }

    (content, diagnostics)
}

fn finalize_srt_track(acc: &mut TrackAccumulator) -> (String, Vec<String>) {
    let mut diagnostics = Vec::new();
    acc.cues.sort_by_key(|c| (c.start_ns, c.seq));
    let mut out = String::new();
    for (idx, cue) in acc.cues.iter().enumerate() {
        let start_s = format_srt_or_vtt_timestamp(cue.start_ns, ',');
        let end_s = format_srt_or_vtt_timestamp(cue.end_ns, ',');
        let text = String::from_utf8_lossy(&cue.payload)
            .trim_end_matches(['\r', '\n'])
            .replace("\r\n", "\n");
        out.push_str(&format!("{}\n{start_s} --> {end_s}\n{text}\n\n", idx + 1));
    }
    if acc.missing_duration_count > 0 {
        diagnostics.push(format!(
            "{} cue(s) lacked BlockDuration; fell back to track DefaultDuration or 2s.",
            acc.missing_duration_count
        ));
    }
    (out, diagnostics)
}

fn finalize_vtt_track(acc: &mut TrackAccumulator) -> (String, Vec<String>) {
    let mut diagnostics = Vec::new();
    acc.cues.sort_by_key(|c| (c.start_ns, c.seq));
    let mut out = String::from("WEBVTT\n\n");
    for cue in &acc.cues {
        let start_s = format_srt_or_vtt_timestamp(cue.start_ns, '.');
        let end_s = format_srt_or_vtt_timestamp(cue.end_ns, '.');
        let text = String::from_utf8_lossy(&cue.payload)
            .trim_end_matches(['\r', '\n'])
            .replace("\r\n", "\n");
        out.push_str(&format!("{start_s} --> {end_s}\n{text}\n\n"));
    }
    if acc.missing_duration_count > 0 {
        diagnostics.push(format!(
            "{} cue(s) lacked BlockDuration; fell back to track DefaultDuration or 2s.",
            acc.missing_duration_count
        ));
    }
    (out, diagnostics)
}

/// Extract one or more subtitle tracks in a single sequential pass through the MKV container.
/// If `track_numbers` is empty, all supported text subtitle tracks are extracted.
pub fn extract_mkv_tracks<F>(
    path: &Path,
    track_numbers: &[u64],
    cancel: Option<&AtomicBool>,
    mut on_progress: F,
) -> Result<Vec<ExtractedSubtitleTrack>, MkvError>
where
    F: FnMut(MkvExtractProgress),
{
    let file = File::open(path)?;
    let total_bytes = file.metadata()?.len();
    let position = Arc::new(AtomicU64::new(0));
    let progress_reader = ProgressReader::new(BufReader::new(file), Arc::clone(&position));
    let mut mkv =
        MatroskaFile::open(progress_reader).map_err(|e| MkvError::Demux(e.to_string()))?;

    let timestamp_scale = mkv.info().timestamp_scale().get() as u128;

    let mut available: HashMap<u64, &TrackEntry> = HashMap::new();
    for track in mkv.tracks() {
        if track.track_type() == TrackType::Subtitle {
            available.insert(track.track_number().get(), track);
        }
    }

    let selected_numbers: Vec<u64> = if track_numbers.is_empty() {
        let mut nums: Vec<u64> = available
            .iter()
            .filter(|(_, t)| classify_codec(t.codec_id()).1)
            .map(|(n, _)| *n)
            .collect();
        nums.sort();
        nums
    } else {
        let mut seen = HashSet::new();
        let mut nums = Vec::with_capacity(track_numbers.len());
        for &n in track_numbers {
            if !seen.insert(n) {
                continue;
            }
            let Some(track) = available.get(&n) else {
                return Err(MkvError::TrackNotFound(n));
            };
            let (_, supported, _) = classify_codec(track.codec_id());
            if !supported {
                return Err(MkvError::UnsupportedTrack {
                    track: n,
                    codec_id: track.codec_id().to_string(),
                });
            }
            nums.push(n);
        }
        nums
    };

    let mut accumulators: HashMap<u64, TrackAccumulator> = HashMap::new();
    for &track_num in &selected_numbers {
        let track = available[&track_num];
        let info = build_track_info(track);
        let encoding_rules = collect_encoding_rules(track.content_encodings());
        let raw_private = track.codec_private().unwrap_or(&[]);
        let codec_private = if raw_private.is_empty() {
            Vec::new()
        } else {
            apply_content_decoding(track_num, &encoding_rules, 2, raw_private)?
        };
        let default_duration_ns = track.default_duration().map(|d| d.get() as u128);
        accumulators.insert(
            track_num,
            TrackAccumulator {
                info,
                encoding_rules,
                codec_private,
                default_duration_ns,
                cues: Vec::new(),
                missing_duration_count: 0,
                seq_counter: 0,
            },
        );
    }

    let mut frame = Frame::default();
    let mut last_reported_bytes = 0u64;
    let mut cues_extracted = 0usize;
    let mut last_reported_cues = 0usize;

    loop {
        if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
            return Err(MkvError::Cancelled);
        }

        let has_next = mkv
            .next_frame(&mut frame)
            .map_err(|e| MkvError::Demux(e.to_string()))?;
        if !has_next {
            break;
        }

        if let Some(acc) = accumulators.get_mut(&frame.track) {
            let decoded = apply_content_decoding(
                acc.info.track_number,
                &acc.encoding_rules,
                1,
                &frame.data,
            )?;
            let start_ns = (frame.timestamp as u128).saturating_mul(timestamp_scale);
            let duration_ns = if let Some(d) = frame.duration {
                (d as u128).saturating_mul(timestamp_scale)
            } else if let Some(def) = acc.default_duration_ns {
                acc.missing_duration_count += 1;
                def
            } else {
                acc.missing_duration_count += 1;
                DEFAULT_FALLBACK_DURATION_NS
            };
            let seq = acc.seq_counter;
            acc.seq_counter += 1;
            acc.cues.push(RawCue {
                seq,
                read_order: seq as i64,
                start_ns,
                end_ns: start_ns.saturating_add(duration_ns),
                payload: decoded,
            });
            cues_extracted += 1;
        }

        let current_bytes = position.load(Ordering::Relaxed).min(total_bytes);
        if current_bytes.saturating_sub(last_reported_bytes) >= PROGRESS_BYTE_INTERVAL
            || cues_extracted.saturating_sub(last_reported_cues) >= PROGRESS_CUE_INTERVAL
        {
            last_reported_bytes = current_bytes;
            last_reported_cues = cues_extracted;
            on_progress(MkvExtractProgress {
                bytes_read: current_bytes,
                total_bytes,
                cues_extracted,
            });
        }
    }

    on_progress(MkvExtractProgress {
        bytes_read: total_bytes,
        total_bytes,
        cues_extracted,
    });

    let video_stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "video".to_string());

    let mut results = Vec::with_capacity(selected_numbers.len());
    for track_num in selected_numbers {
        let mut acc = accumulators.remove(&track_num).expect("selected track present");
        let (content, diagnostics) = match acc.info.codec {
            MkvSubtitleCodec::Ass | MkvSubtitleCodec::Ssa => finalize_ass_track(&mut acc),
            MkvSubtitleCodec::Srt => finalize_srt_track(&mut acc),
            MkvSubtitleCodec::WebVtt => finalize_vtt_track(&mut acc),
            MkvSubtitleCodec::BitmapUnsupported | MkvSubtitleCodec::OtherUnsupported => {
                continue;
            }
        };
        let ext = suggested_ext(acc.info.codec).to_string();
        let fname = suggested_filename(&video_stem, &acc.info);
        results.push(ExtractedSubtitleTrack {
            cue_count: acc.cues.len(),
            info: acc.info,
            suggested_extension: ext,
            suggested_filename: fname,
            content,
            diagnostics,
        });
    }

    Ok(results)
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::Compression;
    use flate2::write::ZlibEncoder;
    use std::io::Write;
    use std::sync::atomic::AtomicBool;

    fn ebml_vint_size(len: usize) -> Vec<u8> {
        if len < 0x7F {
            vec![0x80 | (len as u8)]
        } else if len < 0x3FFF {
            let v = 0x4000 | (len as u16);
            v.to_be_bytes().to_vec()
        } else {
            let v = 0x20_0000 | (len as u32);
            let b = v.to_be_bytes();
            vec![b[1], b[2], b[3]]
        }
    }

    fn ebml_elem(id: &[u8], payload: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(id.len() + 4 + payload.len());
        out.extend_from_slice(id);
        out.extend_from_slice(&ebml_vint_size(payload.len()));
        out.extend_from_slice(payload);
        out
    }

    fn ebml_uint(id: &[u8], val: u64) -> Vec<u8> {
        let bytes = val.to_be_bytes();
        let first_nz = bytes.iter().position(|&b| b != 0).unwrap_or(7);
        ebml_elem(id, &bytes[first_nz..])
    }

    fn make_block_group(track_num: u8, rel_ts: i16, duration_units: u64, payload: &[u8]) -> Vec<u8> {
        let mut block = Vec::with_capacity(4 + payload.len());
        block.push(0x80 | track_num);
        block.extend_from_slice(&rel_ts.to_be_bytes());
        block.push(0x00); // flags: no lacing
        block.extend_from_slice(payload);

        let mut bg = Vec::new();
        bg.extend_from_slice(&ebml_elem(&[0xA1], &block)); // Block
        bg.extend_from_slice(&ebml_uint(&[0x9B], duration_units)); // BlockDuration
        ebml_elem(&[0xA0], &bg) // BlockGroup
    }

    /// Build a minimal valid Matroska file with:
    /// - Track 1: S_TEXT/ASS (out-of-order ReadOrder 2 then 1)
    /// - Track 2: S_TEXT/UTF8 (zlib compressed blocks)
    /// - Track 3: S_HDMV/PGS (unsupported bitmap track)
    fn build_synthetic_mkv() -> Vec<u8> {
        // EBML Header
        let mut ebml_hdr = Vec::new();
        ebml_hdr.extend_from_slice(&ebml_uint(&[0x42, 0x86], 1)); // EBMLVersion
        ebml_hdr.extend_from_slice(&ebml_uint(&[0x42, 0xF7], 1)); // EBMLReadVersion
        ebml_hdr.extend_from_slice(&ebml_uint(&[0x42, 0xF2], 4)); // EBMLMaxIDLength
        ebml_hdr.extend_from_slice(&ebml_uint(&[0x42, 0xF3], 8)); // EBMLMaxSizeLength
        ebml_hdr.extend_from_slice(&ebml_elem(&[0x42, 0x82], b"matroska")); // DocType
        ebml_hdr.extend_from_slice(&ebml_uint(&[0x42, 0x87], 4)); // DocTypeVersion
        ebml_hdr.extend_from_slice(&ebml_uint(&[0x42, 0x85], 2)); // DocTypeReadVersion
        let header = ebml_elem(&[0x1A, 0x45, 0xDF, 0xA3], &ebml_hdr);

        // Segment Info (TimestampScale = 1_000_000 ns = 1 ms)
        let mut info = Vec::new();
        info.extend_from_slice(&ebml_uint(&[0x2A, 0xD7, 0xB1], 1_000_000));
        info.extend_from_slice(&ebml_elem(&[0x44, 0x89], &5000.0f64.to_be_bytes())); // Duration
        info.extend_from_slice(&ebml_elem(&[0x4D, 0x80], b"twinsub-test")); // MuxingApp
        info.extend_from_slice(&ebml_elem(&[0x57, 0x41], b"twinsub-test")); // WritingApp
        let info_elem = ebml_elem(&[0x15, 0x49, 0xA9, 0x66], &info);

        // Track 1: S_TEXT/ASS
        let ass_header = b"[Script Info]\nScriptType: v4.00+\nPlayResX: 1920\nPlayResY: 1080\n\n[V4+ Styles]\nFormat: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\nStyle: Default,Microsoft YaHei,48,&H00FFFFFF,&H000000FF,&H00000000,&H80000000,0,0,0,0,100,100,0,0,1,2,1,2,20,20,30,1\n\n[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n";
        let mut t1 = Vec::new();
        t1.extend_from_slice(&ebml_uint(&[0xD7], 1)); // TrackNumber
        t1.extend_from_slice(&ebml_uint(&[0x73, 0xC5], 1)); // TrackUID
        t1.extend_from_slice(&ebml_uint(&[0x83], 0x11)); // TrackType = Subtitle
        t1.extend_from_slice(&ebml_uint(&[0x88], 1)); // FlagDefault
        t1.extend_from_slice(&ebml_elem(&[0x86], b"S_TEXT/ASS")); // CodecID
        t1.extend_from_slice(&ebml_elem(&[0x22, 0xB5, 0x9C], b"chi")); // Language
        t1.extend_from_slice(&ebml_elem(&[0x53, 0x6E], b"Bilingual ASS")); // Name
        t1.extend_from_slice(&ebml_elem(&[0x63, 0xA2], ass_header)); // CodecPrivate
        let t1_elem = ebml_elem(&[0xAE], &t1);

        // Track 2: S_TEXT/UTF8 with zlib compression (algo 0, scope 1)
        let mut comp = Vec::new();
        comp.extend_from_slice(&ebml_uint(&[0x42, 0x54], 0)); // Zlib
        let mut enc = Vec::new();
        enc.extend_from_slice(&ebml_uint(&[0x50, 0x31], 0)); // Order
        enc.extend_from_slice(&ebml_uint(&[0x50, 0x32], 1)); // Scope = frame
        enc.extend_from_slice(&ebml_uint(&[0x50, 0x33], 0)); // Type = compression
        enc.extend_from_slice(&ebml_elem(&[0x50, 0x34], &comp));
        let encs = ebml_elem(&[0x6D, 0x80], &ebml_elem(&[0x62, 0x40], &enc));

        let mut t2 = Vec::new();
        t2.extend_from_slice(&ebml_uint(&[0xD7], 2));
        t2.extend_from_slice(&ebml_uint(&[0x73, 0xC5], 2));
        t2.extend_from_slice(&ebml_uint(&[0x83], 0x11));
        t2.extend_from_slice(&ebml_elem(&[0x86], b"S_TEXT/UTF8"));
        t2.extend_from_slice(&ebml_elem(&[0x22, 0xB5, 0x9C], b"eng"));
        t2.extend_from_slice(&ebml_elem(&[0x53, 0x6E], b"English SRT (zlib)"));
        t2.extend_from_slice(&encs);
        let t2_elem = ebml_elem(&[0xAE], &t2);

        // Track 3: S_HDMV/PGS (unsupported bitmap)
        let mut t3 = Vec::new();
        t3.extend_from_slice(&ebml_uint(&[0xD7], 3));
        t3.extend_from_slice(&ebml_uint(&[0x73, 0xC5], 3));
        t3.extend_from_slice(&ebml_uint(&[0x83], 0x11));
        t3.extend_from_slice(&ebml_elem(&[0x86], b"S_HDMV/PGS"));
        t3.extend_from_slice(&ebml_elem(&[0x22, 0xB5, 0x9C], b"jpn"));
        let t3_elem = ebml_elem(&[0xAE], &t3);

        let mut tracks_payload = Vec::new();
        tracks_payload.extend_from_slice(&t1_elem);
        tracks_payload.extend_from_slice(&t2_elem);
        tracks_payload.extend_from_slice(&t3_elem);
        let tracks_elem = ebml_elem(&[0x16, 0x54, 0xAE, 0x6B], &tracks_payload);

        // Cluster with out-of-order ASS ReadOrder and zlib-compressed SRT
        let mut srt_zlib = Vec::new();
        {
            let mut z = ZlibEncoder::new(&mut srt_zlib, Compression::default());
            z.write_all(b"Hello from zlib MKV!").unwrap();
            z.finish().unwrap();
        }
        let mut cluster = Vec::new();
        cluster.extend_from_slice(&ebml_uint(&[0xE7], 1000)); // Cluster Timestamp = 1000 ms
        cluster.extend_from_slice(&make_block_group(
            1,
            2000,
            1500,
            "2,0,Default,,0,0,0,,第二句\\NSecond line".as_bytes(),
        ));
        cluster.extend_from_slice(&make_block_group(
            1,
            0,
            1500,
            "1,0,Default,,0,0,0,,第一句\\NFirst line".as_bytes(),
        ));
        cluster.extend_from_slice(&make_block_group(2, 500, 1200, &srt_zlib));
        let cluster_elem = ebml_elem(&[0x1F, 0x43, 0xB6, 0x75], &cluster);

        let mut seg_payload = Vec::new();
        seg_payload.extend_from_slice(&info_elem);
        seg_payload.extend_from_slice(&tracks_elem);
        seg_payload.extend_from_slice(&cluster_elem);
        let segment = ebml_elem(&[0x18, 0x53, 0x80, 0x67], &seg_payload);

        let mut mkv = Vec::new();
        mkv.extend_from_slice(&header);
        mkv.extend_from_slice(&segment);
        mkv
    }

    #[test]
    fn probe_extract_roundtrip_and_cancel() {
        let dir = tempfile::tempdir().unwrap();
        let mkv_path = dir.path().join("sample.mkv");
        std::fs::write(&mkv_path, build_synthetic_mkv()).unwrap();

        let probe = probe_mkv_tracks(&mkv_path).unwrap();
        assert_eq!(probe.tracks.len(), 3);
        assert!(probe.tracks[0].supported);
        assert_eq!(probe.tracks[0].codec, MkvSubtitleCodec::Ass);
        assert!(probe.tracks[1].supported);
        assert_eq!(probe.tracks[1].codec, MkvSubtitleCodec::Srt);
        assert!(!probe.tracks[2].supported);
        assert_eq!(probe.tracks[2].codec, MkvSubtitleCodec::BitmapUnsupported);

        let mut progress_calls = 0usize;
        let extracted = extract_mkv_tracks(&mkv_path, &[1, 2], None, |_p| {
            progress_calls += 1;
        })
        .unwrap();
        assert_eq!(extracted.len(), 2);
        assert!(progress_calls >= 1);

        // Track 1: ASS cues sorted by ReadOrder (1 before 2) and parse cleanly via twinsub-core
        let ass = &extracted[0];
        assert_eq!(ass.cue_count, 2);
        let pos1 = ass.content.find("第一句").unwrap();
        let pos2 = ass.content.find("第二句").unwrap();
        assert!(pos1 < pos2, "ASS cues must be sorted by ReadOrder");
        let ass_doc = twinsub_core::parse_subtitle_bytes(ass.content.as_bytes(), None, None).unwrap();
        assert_eq!(ass_doc.ass.events.len(), 2);

        // Track 2: zlib-compressed SRT decompressed cleanly and parsed via twinsub-core
        let srt = &extracted[1];
        assert_eq!(srt.cue_count, 1);
        assert!(srt.content.contains("Hello from zlib MKV!"));
        let srt_doc = twinsub_core::parse_subtitle_bytes(srt.content.as_bytes(), None, None).unwrap();
        assert_eq!(srt_doc.ass.events.len(), 1);

        // Cancellation stops extraction immediately
        let cancel = AtomicBool::new(true);
        let res = extract_mkv_tracks(&mkv_path, &[1], Some(&cancel), |_| {});
        assert!(matches!(res, Err(MkvError::Cancelled)));
    }
}
