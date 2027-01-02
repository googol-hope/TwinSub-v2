//! Pure-Rust shared application service layer for TwinSub v2 desktop frontends (Tauri & GPUI).
//!
//! Strictly zero UI-framework and zero native `libass`/`twinsub-render-worker` dependencies.

pub mod batch_export;
pub mod presets_store;
pub mod services;
pub mod state;

pub use batch_export::{
    BatchExportReportDto, BatchExportRequest, BatchFileOutcomeDto, BatchFileStatus, BatchJobItem,
    BatchJobPayload, BatchOutputMode, BatchProgressEventDto, run_batch_export_job,
};
pub use presets_store::{
    AppPreferences, PresetStore, StoredPresetEntry, decode_share_code, encode_share_code,
};
pub use services::{
    BatchStartResponse, ClassifiedPathsDto, DualMergeCommitRequest, DualMergePreviewDto,
    DualMergeRequest, ExportResultDto, ExtractMkvResponse, ImportPresetResponse,
    InitWorkspaceResponse, MergePairSampleDto, MergeRoleHintDto, MergeSourceSpec,
    OpenFilesResponse, PreviewRenderRequest, ReferenceAssInspectDto, ReferenceEventCandidateDto,
    ReferenceExtractMode, ReferenceExtractRequest, ReferenceStyleInfoDto, RenderedPreviewFrame,
    ScanFolderResponse, add_extracted_mkv_tracks, build_dual_merge_preview,
    build_raw_before_micro_ass, build_reference_inspect_dto, classify_dropped_paths,
    commit_dual_file_merge, decode_preset_share_code, export_preset_file, export_single_ass,
    extract_preset_from_reference, fit_aspect_into_box, init_workspace, inspect_reference_ass,
    load_reference_doc, open_subtitle_files, preview_dual_file_merge, refresh_system_fonts,
    render_preview_frame_dirty, select_and_load_file,
};
pub use state::{
    AppState, CancellationSlot, DEFAULT_MAX_CACHED_DISK_DOCS, DEMO_SUBTITLE_ASS, EventSummaryDto,
    FileSummaryDto, LoadedSubtitleEntry, PreviewFrameMeta, QueueSource, WorkspaceState,
    pack_binary_dirty_preview_frame, pack_binary_preview_frame,
};

#[cfg(test)]
mod tests {
    use std::collections::{HashMap, HashSet};
    use std::sync::Arc;
    use std::sync::atomic::AtomicBool;

    use twinsub_core::{
        MergeRoleHint, TransformMode, builtin_presets, extract_from_event, extract_from_styles,
        parse_subtitle_bytes,
    };
    use twinsub_render_client::Rect;

    use super::*;

    #[test]
    fn uuid_preset_store_crud_v1_import_and_share_code() {
        let dir = tempfile::tempdir().unwrap();
        let store = PresetStore::from_root(dir.path());
        let preset = builtin_presets().into_iter().next().unwrap();

        let saved = store.save_user_preset(None, preset.clone()).unwrap();
        assert!(uuid::Uuid::parse_str(&saved.storage_id).is_ok());

        let list = store.list_user_presets();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].storage_id, saved.storage_id);

        let code = encode_share_code(&preset).unwrap();
        assert!(code.starts_with("TWINSUB2:"));
        let decoded_json = decode_share_code(&code).unwrap();
        let (roundtrip, _) = store.import_preset_text(&decoded_json).unwrap();
        assert_eq!(roundtrip.id, preset.id);

        let flux_path =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../FLUX.zh-en.json");
        let flux_raw = std::fs::read_to_string(&flux_path).unwrap();
        let (migrated, diags) = store.import_preset_text(&flux_raw).unwrap();
        assert_eq!(migrated.version, 2);
        assert!(!diags.is_empty());

        store.delete_user_preset(&saved.storage_id).unwrap();
        assert!(store.list_user_presets().is_empty());
    }

    #[test]
    fn binary_preview_frame_packs_dirty_rect_and_unpremultiplies() {
        let mut premul = vec![0u8; 4 * 2 * 4];
        let idx = (1 * 4 + 1) * 4;
        premul[idx..idx + 4].copy_from_slice(&[128, 128, 128, 128]);

        let meta = PreviewFrameMeta {
            generation: 7,
            variant: "after".into(),
            canvas_width: 4,
            canvas_height: 2,
            dirty_x: 1,
            dirty_y: 1,
            dirty_width: 1,
            dirty_height: 1,
            active_count: 1,
            render_time_us: 310,
            micro_ass_bytes: 512,
            missing_fonts: vec![],
            warnings: vec![],
            recovered_from_crash: false,
        };
        let packed = pack_binary_preview_frame(
            &meta,
            &premul,
            4,
            Some(Rect {
                x: 1,
                y: 1,
                width: 1,
                height: 1,
            }),
        )
        .unwrap();

        let meta_len = u32::from_le_bytes(packed[0..4].try_into().unwrap()) as usize;
        let parsed_meta: PreviewFrameMeta =
            serde_json::from_slice(&packed[4..4 + meta_len]).unwrap();
        assert_eq!(parsed_meta.generation, 7);
        let rgba = &packed[4 + meta_len..];
        assert_eq!(rgba, &[255, 255, 255, 128]);

        let packed_dirty = pack_binary_dirty_preview_frame(&meta, &[255, 255, 255, 128]).unwrap();
        assert_eq!(packed_dirty, packed);
    }

    #[test]
    fn lazy_queue_evicts_lru_without_evicting_demo() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = WorkspaceState::with_demo();
        ws.max_cached_disk_docs = 3;

        let mut ids = Vec::new();
        for i in 0..8 {
            let p = dir.path().join(format!("ep{i:02}.srt"));
            std::fs::write(
                &p,
                format!("1\n00:00:01,000 --> 00:00:03,000\n第{i}集\nEpisode {i}\n"),
            )
            .unwrap();
            let summary = ws
                .enqueue_lazy_disk_file(p, Some(dir.path().to_path_buf()))
                .unwrap();
            assert!(!summary.loaded);
            ids.push(summary.id);
        }
        assert_eq!(ws.cached_disk_doc_count(), 0);

        for id in &ids {
            let loaded = ws.ensure_loaded(id).unwrap();
            assert!(loaded.doc.is_some());
            assert!(ws.cached_disk_doc_count() <= 3);
        }
        assert_eq!(ws.cached_disk_doc_count(), 3);
        assert!(ws.files[0].is_demo());
        assert!(ws.files[0].doc.is_some());

        let (batch_items, protected, excluded_demo) = ws.collect_batch_items();
        assert_eq!(batch_items.len(), 8);
        assert_eq!(protected.len(), 8);
        assert_eq!(excluded_demo, 1);
    }

    #[test]
    fn reference_inspect_merge_before_micro_ass_and_classify_work() {
        let doc = parse_subtitle_bytes(DEMO_SUBTITLE_ASS.as_bytes(), None, None).unwrap();
        let inspect = build_reference_inspect_dto("demo.ass".into(), &doc);
        assert_eq!(inspect.play_res.effective_x, 1920);
        assert!(!inspect.styles.is_empty());
        assert!(!inspect.events.is_empty());
        assert!(inspect.events[0].is_bilingual);

        let ex_ev = extract_from_event(&doc, 1, Some("DemoEvent")).unwrap();
        assert_eq!(ex_ev.preset.version, 2);
        let ex_st = extract_from_styles(&doc, "Subtitle", "Subtitle", Some("DemoStyles")).unwrap();
        assert_eq!(ex_st.preset.version, 2);

        let (raw_ass, mid_ms, active_cnt) = build_raw_before_micro_ass(&doc, 1).unwrap();
        assert!(raw_ass.contains("[V4+ Styles]"));
        assert!(raw_ass.contains("PlayResX: 1920"));
        assert!(mid_ms > 0);
        assert!(active_cnt >= 1);

        // 4:3 low PlayRes (384x288) must scale up to full box height, never down-cap to 384x288.
        assert_eq!(fit_aspect_into_box(384, 288, 1280, 720), (960, 720));
        assert_eq!(fit_aspect_into_box(384, 288, 1920, 1080), (1440, 1080));
        assert_eq!(fit_aspect_into_box(1920, 1080, 1280, 720), (1280, 720));

        let zh_doc = parse_subtitle_bytes(
            "1\n00:00:01,000 --> 00:00:03,000\n你好世界\n\n2\n00:00:05,000 --> 00:00:09,000\n跨两句\n"
                .as_bytes(),
            None,
            None,
        )
        .unwrap();
        let en_doc = parse_subtitle_bytes(
            "1\n00:00:01,050 --> 00:00:03,050\nHello world\n\n2\n00:00:05,000 --> 00:00:07,000\nFirst\n\n3\n00:00:07,100 --> 00:00:09,000\nSecond\n\n4\n00:00:12,000 --> 00:00:14,000\nOrphan\n"
                .as_bytes(),
            None,
            None,
        )
        .unwrap();
        let (preview, _) =
            build_dual_merge_preview("en.srt", "zh.srt", &en_doc, &zh_doc, MergeRoleHint::Auto);
        assert_eq!(preview.zh_source_label, "zh.srt");
        assert_eq!(preview.en_source_label, "en.srt");
        assert_eq!(preview.paired_count, 1);
        assert_eq!(preview.partial_overlap_count, 3);
        assert_eq!(preview.unpaired_en_count, 1);

        let dir = tempfile::tempdir().unwrap();
        let sub_path = dir.path().join("ep1.ass");
        let mkv_path = dir.path().join("movie.mkv");
        let sub_dir = dir.path().join("subs");
        std::fs::write(&sub_path, "").unwrap();
        std::fs::write(&mkv_path, "").unwrap();
        std::fs::create_dir_all(&sub_dir).unwrap();
        let classified = classify_dropped_paths(vec![
            sub_path.display().to_string(),
            mkv_path.display().to_string(),
            sub_dir.display().to_string(),
        ]);
        assert_eq!(classified.subtitle_files.len(), 1);
        assert_eq!(classified.mkv_files.len(), 1);
        assert_eq!(classified.folders.len(), 1);
    }

    #[test]
    fn streaming_batch_export_writes_safely_and_honors_cancel() {
        let dir = tempfile::tempdir().unwrap();
        let out_dir = dir.path().join("out");
        std::fs::create_dir_all(&out_dir).unwrap();

        let mut items = Vec::new();
        let mut protected = HashSet::new();
        for i in 0..4 {
            let p = dir.path().join(format!("ep{i:02}.srt"));
            std::fs::write(
                &p,
                format!("1\n00:00:01,000 --> 00:00:03,000\n第{i}集字幕\nLine {i}\n"),
            )
            .unwrap();
            protected.insert(p.clone());
            items.push(BatchJobItem {
                file_id: format!("id-{i}"),
                file_name: format!("ep{i:02}.srt"),
                payload: BatchJobPayload::Disk {
                    path: p,
                    base_dir: Some(dir.path().to_path_buf()),
                    encoding_override: None,
                },
                scope_customized: false,
                selected_styles: Vec::new(),
                excluded_events: HashSet::new(),
                order_overrides: HashMap::new(),
                mode: TransformMode::Normal,
                merge_dual_events: false,
            });
        }

        let preset = builtin_presets().into_iter().next().unwrap();
        let cancel = Arc::new(AtomicBool::new(false));
        let report = run_batch_export_job(
            items,
            preset.clone(),
            BatchOutputMode::OutputDir {
                dir: out_dir.display().to_string(),
            },
            protected,
            cancel,
            2,
            |_| {},
        );
        assert_eq!(report.total, 4);
        assert_eq!(report.failed, 0);
        assert_eq!(report.cancelled, 0);
        for item in &report.items {
            assert!(matches!(
                item.status,
                BatchFileStatus::Ok | BatchFileStatus::Warning
            ));
            assert!(std::path::Path::new(item.output_path.as_ref().unwrap()).exists());
        }

        let p_cancel = dir.path().join("cancel.srt");
        std::fs::write(&p_cancel, "1\n00:00:01,000 --> 00:00:03,000\nCancel\n").unwrap();
        let cancel_report = run_batch_export_job(
            vec![BatchJobItem {
                file_id: "c1".into(),
                file_name: "cancel.srt".into(),
                payload: BatchJobPayload::Disk {
                    path: p_cancel.clone(),
                    base_dir: Some(dir.path().to_path_buf()),
                    encoding_override: None,
                },
                scope_customized: false,
                selected_styles: Vec::new(),
                excluded_events: HashSet::new(),
                order_overrides: HashMap::new(),
                mode: TransformMode::Normal,
                merge_dual_events: false,
            }],
            preset,
            BatchOutputMode::SameDir,
            HashSet::from([p_cancel]),
            Arc::new(AtomicBool::new(true)),
            2,
            |_| {},
        );
        assert_eq!(cancel_report.cancelled, 1);
        assert_eq!(cancel_report.items[0].status, BatchFileStatus::Cancelled);
    }
}
