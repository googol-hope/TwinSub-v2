use std::fs;
use std::path::Path;
use std::process::Command;

fn cli_bin() -> &'static str {
    env!("CARGO_BIN_EXE_twinsub")
}

#[test]
fn cli_inspect_convert_merge_extract_e2e() {
    let dir = tempfile::tempdir().unwrap();
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/comprehensive.ass");
    let flux_preset = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../FLUX.zh-en.json");

    // 1. inspect --json
    let out = Command::new(cli_bin())
        .args(["inspect", fixture.to_str().unwrap(), "--json"])
        .output()
        .unwrap();
    assert!(out.status.success(), "inspect failed: {}", String::from_utf8_lossy(&out.stderr));
    let inspect_json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(inspect_json["playRes"]["effectiveX"], 1920);
    assert_eq!(inspect_json["playRes"]["effectiveY"], 1080);

    // 2. convert using FLUX.zh-en.json (v1 preset)
    let converted_path = dir.path().join("styled.ass");
    let out = Command::new(cli_bin())
        .args([
            "convert",
            fixture.to_str().unwrap(),
            "--preset",
            flux_preset.to_str().unwrap(),
            "--out",
            converted_path.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(out.status.success(), "convert failed: {}", String::from_utf8_lossy(&out.stderr));
    let converted_text = fs::read_to_string(&converted_path).unwrap();
    assert!(converted_text.contains("Style: TwinSub_Base,"));
    assert!(converted_text.contains("Keep this comment byte-identical"));

    // 3. merge two single-language SRT files
    let zh = dir.path().join("ep01.zh.srt");
    let en = dir.path().join("ep01.en.srt");
    let merged_out = dir.path().join("ep01.bilingual.ass");
    fs::write(&zh, "1\n00:00:01,000 --> 00:00:03,000\n你好世界\n").unwrap();
    fs::write(&en, "1\n00:00:01,050 --> 00:00:03,050\nHello world\n").unwrap();
    let out = Command::new(cli_bin())
        .args([
            "merge",
            zh.to_str().unwrap(),
            en.to_str().unwrap(),
            "--preset",
            "netflix-cinema",
            "--out",
            merged_out.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(out.status.success(), "merge failed: {}", String::from_utf8_lossy(&out.stderr));
    let merged_text = fs::read_to_string(&merged_out).unwrap();
    assert!(merged_text.contains("你好世界"));
    assert!(merged_text.contains("Hello world"));

    // 4. extract preset from reference ASS
    let extracted_json = dir.path().join("extracted.json");
    let out = Command::new(cli_bin())
        .args([
            "extract",
            fixture.to_str().unwrap(),
            "--event",
            "2",
            "--out",
            extracted_json.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(out.status.success(), "extract failed: {}", String::from_utf8_lossy(&out.stderr));
    let extracted: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&extracted_json).unwrap()).unwrap();
    assert_eq!(extracted["version"], 2);

    // 5. preview via isolated libass render worker
    let preview_png = dir.path().join("preview.png");
    let out = Command::new(cli_bin())
        .args([
            "preview",
            fixture.to_str().unwrap(),
            "--preset",
            flux_preset.to_str().unwrap(),
            "--event",
            "2",
            "--out",
            preview_png.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(out.status.success(), "preview failed: {}", String::from_utf8_lossy(&out.stderr));
    let png_bytes = fs::read(&preview_png).unwrap();
    assert!(png_bytes.starts_with(b"\x89PNG\r\n\x1a\n"), "Output is not a valid PNG");
    // IHDR width/height bytes at offsets 16..24 (big-endian u32)
    let w = u32::from_be_bytes(png_bytes[16..20].try_into().unwrap());
    let h = u32::from_be_bytes(png_bytes[20..24].try_into().unwrap());
    assert_eq!((w, h), (1920, 1080));
}

#[test]
fn cli_mkv_tracks_and_extract_e2e() {
    fn ebml_vint(len: usize) -> Vec<u8> {
        if len < 0x7F {
            vec![0x80 | (len as u8)]
        } else {
            let v = 0x4000 | (len as u16);
            v.to_be_bytes().to_vec()
        }
    }
    fn elem(id: &[u8], payload: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(id.len() + 2 + payload.len());
        out.extend_from_slice(id);
        out.extend_from_slice(&ebml_vint(payload.len()));
        out.extend_from_slice(payload);
        out
    }
    fn uint(id: &[u8], val: u64) -> Vec<u8> {
        let b = val.to_be_bytes();
        let i = b.iter().position(|&x| x != 0).unwrap_or(7);
        elem(id, &b[i..])
    }

    let mut hdr = Vec::new();
    hdr.extend_from_slice(&uint(&[0x42, 0x86], 1));
    hdr.extend_from_slice(&uint(&[0x42, 0xF7], 1));
    hdr.extend_from_slice(&uint(&[0x42, 0xF2], 4));
    hdr.extend_from_slice(&uint(&[0x42, 0xF3], 8));
    hdr.extend_from_slice(&elem(&[0x42, 0x82], b"matroska"));
    hdr.extend_from_slice(&uint(&[0x42, 0x87], 4));
    hdr.extend_from_slice(&uint(&[0x42, 0x85], 2));
    let ebml = elem(&[0x1A, 0x45, 0xDF, 0xA3], &hdr);

    let mut info = Vec::new();
    info.extend_from_slice(&uint(&[0x2A, 0xD7, 0xB1], 1_000_000));
    info.extend_from_slice(&elem(&[0x4D, 0x80], b"cli-test"));
    info.extend_from_slice(&elem(&[0x57, 0x41], b"cli-test"));
    let info_e = elem(&[0x15, 0x49, 0xA9, 0x66], &info);

    let ass_hdr = b"[Script Info]\nScriptType: v4.00+\nPlayResX: 1920\nPlayResY: 1080\n\n[V4+ Styles]\nFormat: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\nStyle: Default,Microsoft YaHei,48,&H00FFFFFF,&H000000FF,&H00000000,&H80000000,0,0,0,0,100,100,0,0,1,2,1,2,20,20,30,1\n\n[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n";
    let mut t1 = Vec::new();
    t1.extend_from_slice(&uint(&[0xD7], 1));
    t1.extend_from_slice(&uint(&[0x73, 0xC5], 1));
    t1.extend_from_slice(&uint(&[0x83], 0x11));
    t1.extend_from_slice(&elem(&[0x86], b"S_TEXT/ASS"));
    t1.extend_from_slice(&elem(&[0x22, 0xB5, 0x9C], b"chi"));
    t1.extend_from_slice(&elem(&[0x63, 0xA2], ass_hdr));
    let tracks_e = elem(&[0x16, 0x54, 0xAE, 0x6B], &elem(&[0xAE], &t1));

    let payload = "1,0,Default,,0,0,0,,你好，世界\\NHello, world".as_bytes();
    let mut blk = vec![0x81, 0x00, 0x00, 0x00];
    blk.extend_from_slice(payload);
    let mut bg = Vec::new();
    bg.extend_from_slice(&elem(&[0xA1], &blk));
    bg.extend_from_slice(&uint(&[0x9B], 2000));
    let mut cl = Vec::new();
    cl.extend_from_slice(&uint(&[0xE7], 1000));
    cl.extend_from_slice(&elem(&[0xA0], &bg));
    let cluster_e = elem(&[0x1F, 0x43, 0xB6, 0x75], &cl);

    let mut seg_payload = Vec::new();
    seg_payload.extend_from_slice(&info_e);
    seg_payload.extend_from_slice(&tracks_e);
    seg_payload.extend_from_slice(&cluster_e);
    let mut mkv = ebml;
    mkv.extend_from_slice(&elem(&[0x18, 0x53, 0x80, 0x67], &seg_payload));

    let dir = tempfile::tempdir().unwrap();
    let mkv_path = dir.path().join("movie.mkv");
    fs::write(&mkv_path, mkv).unwrap();

    // mkv tracks --json
    let out = Command::new(cli_bin())
        .args(["mkv", "tracks", mkv_path.to_str().unwrap(), "--json"])
        .output()
        .unwrap();
    assert!(out.status.success(), "mkv tracks failed: {}", String::from_utf8_lossy(&out.stderr));
    let tracks_json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(tracks_json["tracks"].as_array().unwrap().len(), 1);
    assert_eq!(tracks_json["tracks"][0]["supported"], true);

    // mkv extract --preset netflix-cinema --out-dir <dir> --json
    let out = Command::new(cli_bin())
        .args([
            "mkv",
            "extract",
            mkv_path.to_str().unwrap(),
            "--track",
            "1",
            "--preset",
            "netflix-cinema",
            "--out-dir",
            dir.path().to_str().unwrap(),
            "--json",
        ])
        .output()
        .unwrap();
    assert!(out.status.success(), "mkv extract failed: {}", String::from_utf8_lossy(&out.stderr));
    let ext_json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let out_ass = ext_json["tracks"][0]["output"].as_str().unwrap();
    let styled = fs::read_to_string(out_ass).unwrap();
    assert!(styled.contains("Style: TwinSub_Base,"));
    assert!(styled.contains("你好，世界"));
}
