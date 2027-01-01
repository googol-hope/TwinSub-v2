use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};

use twinsub_core::{
    ConvertOptions, build_micro_ass_for_event, builtin_presets, convert_document,
    parse_subtitle_bytes,
};
use twinsub_render_client::{
    BackdropMode, RenderClientError, RenderFrameRequest, RenderWorkerSupervisor, WorkerConfig,
    encode_rgba_to_png,
};

fn kill_process_by_pid(pid: u32) {
    #[cfg(windows)]
    {
        let _ = std::process::Command::new("taskkill")
            .args(["/F", "/PID", &pid.to_string()])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
    }
    #[cfg(unix)]
    unsafe {
        libc::kill(pid as libc::pid_t, libc::SIGKILL);
    }
}

#[test]
fn real_libass_renders_bilingual_and_translucent_box_pixels() {
    let mut sup = RenderWorkerSupervisor::new(WorkerConfig::default()).unwrap();
    let libass_ver = sup.libass_version().unwrap();
    assert!(libass_ver >= 0x00170000, "Unexpected libass version: 0x{libass_ver:x}");

    let ass = "\
[Script Info]
ScriptType: v4.00+
PlayResX: 1920
PlayResY: 1080
ScaledBorderAndShadow: yes

[V4+ Styles]
Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding
Style: Default,Microsoft YaHei,52,&H00FFFFFF,&H000000FF,&H00000000,&H80000000,0,0,0,0,100,100,0,0,1,2.2,1.5,2,72,72,52,1

[Events]
Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text
Dialogue: 0,0:00:00.00,0:00:05.00,Default,,0,0,0,,你好，世界！\\NHello, TwinSub v2!
";
    let doc = parse_subtitle_bytes(ass.as_bytes(), Some(Path::new("box.ass")), None).unwrap();
    let apple = builtin_presets()
        .into_iter()
        .find(|p| p.id == "apple-frosted-box")
        .unwrap();
    let micro = build_micro_ass_for_event(&doc, 1, &apple, &ConvertOptions::default()).unwrap();

    let frame = sup
        .render_frame(&RenderFrameRequest {
            width: 1920,
            height: 1080,
            timestamp_ms: 2000,
            ass_utf8: micro.ass_text.into_bytes(),
            refresh_fonts: false,
            crop_rect: None,
        })
        .unwrap();

    let dirty = frame.dirty_rect.expect("Expected non-empty dirty rect");
    assert!(dirty.width > 50 && dirty.height > 20, "Dirty rect too small: {dirty:?}");

    let mut has_translucent_box = false;
    let mut has_opaque_white_text = false;
    for px in frame.rgba_premultiplied.chunks_exact(4) {
        let [r, g, b, a] = [px[0], px[1], px[2], px[3]];
        if a > 80 && a < 210 && r < 60 && g < 60 && b < 60 {
            has_translucent_box = true;
        }
        if a == 255 && r > 220 && g > 220 && b > 220 {
            has_opaque_white_text = true;
        }
    }
    assert!(has_translucent_box, "Missing translucent dark background box pixels!");
    assert!(has_opaque_white_text, "Missing opaque white text pixels over box!");

    let png = encode_rgba_to_png(
        &frame.rgba_premultiplied,
        frame.width,
        frame.height,
        BackdropMode::Dark,
    )
    .unwrap();
    assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
}

#[test]
fn micro_ass_and_full_ass_render_pixel_exact_parity() {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/comprehensive.ass");
    let raw = fs::read(&fixture).unwrap();
    let doc = parse_subtitle_bytes(&raw, Some(&fixture), None).unwrap();
    let preset = builtin_presets().into_iter().next().unwrap();

    let full = convert_document(&doc, &preset, &ConvertOptions::default());
    let micro = build_micro_ass_for_event(&doc, 2, &preset, &ConvertOptions::default()).unwrap();

    let mut sup = RenderWorkerSupervisor::new(WorkerConfig::default()).unwrap();
    let ts_ms = 2500; // midpoint of event #2 (0:00:01.00 .. 0:00:04.00)

    let f_full = sup
        .render_frame(&RenderFrameRequest {
            width: 1920,
            height: 1080,
            timestamp_ms: ts_ms,
            ass_utf8: full.ass_text.into_bytes(),
            refresh_fonts: false,
            crop_rect: None,
        })
        .unwrap();

    let f_micro = sup
        .render_frame(&RenderFrameRequest {
            width: 1920,
            height: 1080,
            timestamp_ms: ts_ms,
            ass_utf8: micro.ass_text.into_bytes(),
            refresh_fonts: false,
            crop_rect: None,
        })
        .unwrap();

    assert_eq!(f_full.dirty_rect, f_micro.dirty_rect);
    assert_eq!(
        f_full.rgba_premultiplied, f_micro.rgba_premultiplied,
        "Micro-ASS and Full-ASS RGBA buffers diverged!"
    );
}

#[test]
fn micro_ass_1080p_render_latency_benchmark() {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/comprehensive.ass");
    let raw = fs::read(&fixture).unwrap();
    let doc = parse_subtitle_bytes(&raw, Some(&fixture), None).unwrap();
    let preset = builtin_presets().into_iter().next().unwrap();
    let micro = build_micro_ass_for_event(&doc, 2, &preset, &ConvertOptions::default()).unwrap();
    let ass_bytes = micro.ass_text.into_bytes();

    let mut sup = RenderWorkerSupervisor::new(WorkerConfig::default()).unwrap();
    // Warm up font cache and track parsing.
    for _ in 0..3 {
        let _ = sup
            .render_frame(&RenderFrameRequest {
                width: 1920,
                height: 1080,
                timestamp_ms: 2500,
                ass_utf8: ass_bytes.clone(),
                refresh_fonts: false,
                crop_rect: None,
            })
            .unwrap();
    }

    let mut total_us = 0u64;
    let iters = 20u64;
    for i in 0..iters {
        let frame = sup
            .render_frame(&RenderFrameRequest {
                width: 1920,
                height: 1080,
                timestamp_ms: 2000 + (i as i64 * 10),
                ass_utf8: ass_bytes.clone(),
                refresh_fonts: false,
                crop_rect: None,
            })
            .unwrap();
        total_us += frame.render_time_us;
    }
    let avg_us = total_us / iters;
    println!("1080p Micro-ASS avg worker render time: {avg_us} us ({:.2} ms/frame)", avg_us as f64 / 1000.0);

    #[cfg(not(debug_assertions))]
    assert!(
        avg_us < 5_000,
        "Expected release 1080p Micro-ASS render < 5ms/frame, got {avg_us} us"
    );
    #[cfg(debug_assertions)]
    assert!(
        avg_us < 50_000,
        "Debug 1080p Micro-ASS render unexpectedly slow: {avg_us} us"
    );
}

#[test]
fn crash_isolation_and_fast_auto_recovery() {
    let mut sup = RenderWorkerSupervisor::new(WorkerConfig::default()).unwrap();
    let pid_before = sup.worker_pid().expect("Worker should be running");

    let ass = "\
[Script Info]
ScriptType: v4.00+
PlayResX: 1280
PlayResY: 720

[V4+ Styles]
Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding
Style: Default,Arial,44,&H00FFFFFF,&H000000FF,&H00000000,&H80000000,0,0,0,0,100,100,0,0,1,2,1,2,40,40,40,1

[Events]
Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text
Dialogue: 0,0:00:00.00,0:00:05.00,Default,,0,0,0,,Recovery test
";

    // Render once cleanly before kill.
    let f1 = sup
        .render_frame(&RenderFrameRequest {
            width: 1280,
            height: 720,
            timestamp_ms: 1000,
            ass_utf8: ass.as_bytes().to_vec(),
            refresh_fonts: false,
            crop_rect: None,
        })
        .unwrap();
    assert!(!f1.recovered_from_crash);

    // Forcibly kill worker process mid-session.
    kill_process_by_pid(pid_before);
    std::thread::sleep(Duration::from_millis(80));

    let t0 = Instant::now();
    let f2 = sup
        .render_frame(&RenderFrameRequest {
            width: 1280,
            height: 720,
            timestamp_ms: 1000,
            ass_utf8: ass.as_bytes().to_vec(),
            refresh_fonts: false,
            crop_rect: None,
        })
        .unwrap();
    let recover_ms = t0.elapsed();
    let pid_after = sup.worker_pid().expect("New worker should be running");

    assert_ne!(pid_before, pid_after, "Expected a new worker PID after crash");
    assert!(
        recover_ms < Duration::from_millis(1000),
        "Recovery took too long: {recover_ms:?}"
    );
    assert!(f2.dirty_rect.is_some());
    assert_eq!(f1.rgba_premultiplied, f2.rgba_premultiplied);
}

#[test]
fn watchdog_timeout_and_circuit_breaker() {
    let mut sup = RenderWorkerSupervisor::new(WorkerConfig {
        watchdog_timeout: Duration::from_millis(250),
        allow_test_hooks: true,
        ..Default::default()
    })
    .unwrap();

    // First timeout triggers watchdog kill.
    let r1 = sup.simulate_hang_for_test(1200);
    assert!(matches!(r1, Err(RenderClientError::Timeout(_))), "Got: {r1:?}");

    // Second timeout.
    let r2 = sup.simulate_hang_for_test(1200);
    assert!(matches!(r2, Err(RenderClientError::Timeout(_))), "Got: {r2:?}");

    // Third timeout opens circuit breaker.
    let r3 = sup.simulate_hang_for_test(1200);
    assert!(
        matches!(r3, Err(RenderClientError::CircuitBreakerOpen)),
        "Expected CircuitBreakerOpen on 3rd rapid failure, got: {r3:?}"
    );
}

#[test]
fn generation_guard_and_missing_font_detection() {
    let mut sup = RenderWorkerSupervisor::new(WorkerConfig::default()).unwrap();
    let mut gens = Vec::new();
    for _ in 0..20 {
        gens.push(sup.reserve_generation());
    }
    let latest = *gens.last().unwrap();

    let ass = "\
[Script Info]
ScriptType: v4.00+
PlayResX: 640
PlayResY: 360

[V4+ Styles]
Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding
Style: Default,TwinSub_NonExistent_Font_XYZ,32,&H00FFFFFF,&H000000FF,&H00000000,&H80000000,0,0,0,0,100,100,0,0,1,2,1,2,20,20,20,1

[Events]
Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text
Dialogue: 0,0:00:00.00,0:00:05.00,Default,,0,0,0,,Missing font test
";
    let req = RenderFrameRequest {
        width: 640,
        height: 360,
        timestamp_ms: 1000,
        ass_utf8: ass.as_bytes().to_vec(),
        refresh_fonts: false,
        crop_rect: None,
    };

    // Stale generations must be dropped immediately.
    for &old in &gens[..19] {
        let res = sup.render_frame_for_generation(old, &req);
        assert!(matches!(res, Err(RenderClientError::Superseded(g)) if g == old));
    }

    // Latest generation succeeds and reports the missing font cleanly.
    let frame = sup.render_frame_for_generation(latest, &req).unwrap();
    assert!(
        frame
            .missing_fonts
            .iter()
            .any(|f| f == "TwinSub_NonExistent_Font_XYZ"),
        "Expected missing font warning, got: {:?}",
        frame.missing_fonts
    );

    // Hot refresh succeeds without restart.
    sup.refresh_font_index();
    assert!(!sup.font_index().list_families().is_empty());
}

#[test]
#[ignore = "Requires local copyrighted testsubs/ directory (never committed to repo)"]
fn local_testsubs_micro_ass_vs_full_ass_pixel_exact_parity() {
    use twinsub_core::model::ir::BilingualTopology;
    use twinsub_core::parse_preset_json;

    let testsubs_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testsubs");
    if !testsubs_dir.is_dir() {
        return;
    }
    let mut files: Vec<_> = fs::read_dir(&testsubs_dir)
        .unwrap()
        .filter_map(|e| e.ok().map(|x| x.path()))
        .filter(|p| {
            p.is_file()
                && p.extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| e.eq_ignore_ascii_case("ass"))
        })
        .collect();
    files.sort();
    assert!(!files.is_empty(), "No .ass files found in testsubs/");

    let flux_raw = fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../FLUX.zh-en.json"),
    )
    .unwrap();
    let (flux_preset, _) = parse_preset_json(&flux_raw).unwrap();
    let apple_preset = builtin_presets()
        .into_iter()
        .find(|p| p.id == "apple-frosted-box")
        .unwrap();

    let mut sup = RenderWorkerSupervisor::new(WorkerConfig::default()).unwrap();

    for (idx, path) in files.iter().enumerate() {
        let raw = fs::read(path).unwrap();
        let doc = parse_subtitle_bytes(&raw, Some(path), None).unwrap();
        let width = doc.ass.play_res.effective_x;
        let height = doc.ass.play_res.effective_y;

        let ev_idx = doc
            .event_topologies
            .iter()
            .position(|t| matches!(t, BilingualTopology::SingleEventMultiLine { .. }))
            .unwrap_or(0);
        let ev = &doc.ass.events[ev_idx];
        let ts_ms = (ev.time.start.to_ms() + ev.time.duration_cs() as u64 * 5) as i64;

        for (preset_label, preset) in [("flux-v1", &flux_preset), ("apple-box", &apple_preset)] {
            let full = convert_document(&doc, preset, &ConvertOptions::default());
            let micro =
                build_micro_ass_for_event(&doc, ev.id, preset, &ConvertOptions::default()).unwrap();

            let f_full = sup
                .render_frame(&RenderFrameRequest {
                    width,
                    height,
                    timestamp_ms: ts_ms,
                    ass_utf8: full.ass_text.into_bytes(),
                    refresh_fonts: false,
                    crop_rect: None,
                })
                .unwrap();

            let f_micro = sup
                .render_frame(&RenderFrameRequest {
                    width,
                    height,
                    timestamp_ms: ts_ms,
                    ass_utf8: micro.ass_text.clone().into_bytes(),
                    refresh_fonts: false,
                    crop_rect: None,
                })
                .unwrap();

            assert_eq!(
                f_full.dirty_rect, f_micro.dirty_rect,
                "sample-{:02} ({preset_label}) dirty rect mismatch",
                idx + 1
            );
            assert_eq!(
                f_full.rgba_premultiplied, f_micro.rgba_premultiplied,
                "sample-{:02} ({preset_label}) pixel mismatch",
                idx + 1
            );

            // Measure warm steady-state Micro-ASS render time (avoiding cold font init spike).
            let f_warm = sup
                .render_frame(&RenderFrameRequest {
                    width,
                    height,
                    timestamp_ms: ts_ms + 10,
                    ass_utf8: micro.ass_text.into_bytes(),
                    refresh_fonts: false,
                    crop_rect: None,
                })
                .unwrap();
            #[cfg(not(debug_assertions))]
            assert!(
                f_warm.render_time_us < 5_000,
                "sample-{:02} ({preset_label}) warm Micro-ASS render exceeded 5ms: {} us",
                idx + 1,
                f_warm.render_time_us
            );
            println!(
                "sample-{:02} ({preset_label}, {width}x{height}): EXACT PIXEL PARITY | micro_warm={} us | full={} us",
                idx + 1,
                f_warm.render_time_us,
                f_full.render_time_us
            );
        }
    }
}

#[test]
fn dirty_straight_rgba_matches_full_frame_unpremultiplied_pixels() {
    let mut sup = RenderWorkerSupervisor::new(WorkerConfig {
        initial_slot_pixels: 1280 * 720,
        ..Default::default()
    })
    .unwrap();

    let cases = [
        (
            "384x288 PlayRes rendered at 960x720 (apple-frosted-box)",
            "\
[Script Info]
ScriptType: v4.00+
PlayResX: 384
PlayResY: 288
ScaledBorderAndShadow: no

[V4+ Styles]
Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding
Style: Default,Microsoft YaHei,18,&H00FFFFFF,&H000000FF,&H00000000,&H80000000,0,0,0,0,100,100,0,0,1,2,1,2,5,5,10,1

[Events]
Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text
Dialogue: 0,0:00:00.00,0:00:05.00,Default,,0,0,0,,有些光穿越一万年\\NSome light travels far
",
            960u32,
            720u32,
            "apple-frosted-box",
        ),
        (
            "1920x1080 rendered at 1280x720 (netflix-cinema)",
            "\
[Script Info]
ScriptType: v4.00+
PlayResX: 1920
PlayResY: 1080
ScaledBorderAndShadow: yes

[V4+ Styles]
Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding
Style: Default,Microsoft YaHei,52,&H00FFFFFF,&H000000FF,&H00000000,&H80000000,0,0,0,0,100,100,0,0,1,2.2,1.5,2,72,72,52,1

[Events]
Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text
Dialogue: 0,0:00:00.00,0:00:05.00,Default,,0,0,0,,你好，世界！\\NHello, TwinSub v2!
",
            1280u32,
            720u32,
            "netflix-cinema",
        ),
    ];

    let presets = builtin_presets();
    for (label, ass, w, h, preset_id) in cases {
        let doc = parse_subtitle_bytes(ass.as_bytes(), Some(Path::new("dirty.ass")), None).unwrap();
        let preset = presets.iter().find(|p| p.id == preset_id).unwrap();
        let micro = build_micro_ass_for_event(&doc, 1, preset, &ConvertOptions::default()).unwrap();
        let req = RenderFrameRequest {
            width: w,
            height: h,
            timestamp_ms: 2000,
            ass_utf8: micro.ass_text.into_bytes(),
            refresh_fonts: false,
            crop_rect: None,
        };

        let full = sup.render_frame(&req).unwrap();
        let generation = sup.reserve_generation();
        let dirty_frame = sup.render_frame_dirty_straight_rgba(generation, &req).unwrap();

        assert_eq!(full.dirty_rect, dirty_frame.dirty_rect, "{label}: dirty_rect mismatch");
        let rect = dirty_frame.dirty_rect.expect("expected non-empty dirty rect");
        let mut expected = Vec::with_capacity(rect.width as usize * rect.height as usize * 4);
        let stride = full.width as usize * 4;
        for dy in 0..rect.height as usize {
            let start = (rect.y as usize + dy) * stride + rect.x as usize * 4;
            let end = start + rect.width as usize * 4;
            for px in full.rgba_premultiplied[start..end].chunks_exact(4) {
                expected.extend_from_slice(&twinsub_render_client::unpremultiply_rgba_pixel(
                    px[0], px[1], px[2], px[3],
                ));
            }
        }
        assert_eq!(
            dirty_frame.dirty_straight_rgba, expected,
            "{label}: dirty straight RGBA mismatch"
        );
    }
}
