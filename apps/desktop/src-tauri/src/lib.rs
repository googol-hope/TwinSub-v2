mod commands;
mod presets_store;
mod state;

use state::AppState;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(AppState::new())
        .invoke_handler(tauri::generate_handler![
            commands::init_workspace,
            commands::open_subtitle_files,
            commands::reload_file_encoding,
            commands::remove_file,
            commands::update_file_scope,
            commands::render_preview_frame,
            commands::export_single_ass,
            commands::refresh_system_fonts,
            commands::save_user_preset,
            commands::delete_user_preset,
            commands::import_preset_text,
            commands::import_preset_file,
            commands::export_preset_file,
            commands::encode_preset_share_code,
            commands::decode_preset_share_code,
            commands::save_preferences,
        ])
        .run(tauri::generate_context!())
        .expect("error while running TwinSub v2 desktop application");
}

#[cfg(test)]
mod tests {
    use super::presets_store::{PresetStore, decode_share_code, encode_share_code};
    use super::state::{
        DEMO_SUBTITLE_ASS, LoadedSubtitleEntry, PreviewFrameMeta, pack_binary_preview_frame,
    };
    use twinsub_core::{builtin_presets, convert_document, parse_subtitle_bytes};
    use twinsub_render_client::Rect;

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

        // Import real v1 FLUX.zh-en.json
        let flux_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../FLUX.zh-en.json");
        let flux_raw = std::fs::read_to_string(&flux_path).unwrap();
        let (migrated, diags) = store.import_preset_text(&flux_raw).unwrap();
        assert_eq!(migrated.version, 2);
        assert!(!diags.is_empty());

        store.delete_user_preset(&saved.storage_id).unwrap();
        assert!(store.list_user_presets().is_empty());
    }

    #[test]
    fn binary_preview_frame_packs_dirty_rect_and_unpremultiplies() {
        // 4x2 premultiplied RGBA canvas; put a 50% opaque pure white pixel at (1, 1) -> (128,128,128,128)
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
        assert_eq!(rgba.len(), 4);
        assert_eq!(rgba, &[255, 255, 255, 128]);
    }

    #[test]
    fn demo_subtitle_parses_cleanly_and_matches_cli_core_output() {
        let doc = parse_subtitle_bytes(DEMO_SUBTITLE_ASS.as_bytes(), None, None).unwrap();
        assert!(doc.protected_event_count() >= 1);
        assert!(doc.needs_confirmation_count() >= 1);

        let entry = LoadedSubtitleEntry::from_document("demo".into(), None, true, doc.clone(), None);
        assert!(entry.is_demo);

        let preset = builtin_presets().into_iter().next().unwrap();
        let out_gui = convert_document(&entry.doc, &preset, &entry.to_convert_options());
        let out_cli = convert_document(&doc, &preset, &twinsub_core::ConvertOptions::default());
        assert_eq!(out_gui.ass_text, out_cli.ass_text);
    }
}
