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
