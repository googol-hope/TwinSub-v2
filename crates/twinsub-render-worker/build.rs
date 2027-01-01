use std::env;
use std::fs;
use std::path::{Path, PathBuf};

/// Minimal pure-Rust SHA-256 (FIPS 180-4) to verify `vendor/libass/<target>/manifest.sha256`
/// without pulling extra build dependencies.
fn sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];

    let bit_len = (data.len() as u64) * 8;
    let mut msg = Vec::with_capacity(data.len() + 72);
    msg.extend_from_slice(data);
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    let mut w = [0u32; 64];
    for chunk in msg.chunks_exact(64) {
        for (i, word) in chunk.chunks_exact(4).enumerate() {
            w[i] = u32::from_be_bytes([word[0], word[1], word[2], word[3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }

        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }

        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }

    let mut out = String::with_capacity(64);
    for word in h {
        out.push_str(&format!("{word:08x}"));
    }
    out
}

fn verify_manifest(prefix: &Path) {
    let manifest_path = prefix.join("manifest.sha256");
    let content = fs::read_to_string(&manifest_path).unwrap_or_else(|e| {
        panic!(
            "Missing or unreadable libass manifest at '{}': {e}\nRun `python scripts/build-libass.py` first.",
            manifest_path.display()
        )
    });
    println!("cargo:rerun-if-changed={}", manifest_path.display());

    let mut count = 0usize;
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let mut parts = trimmed.splitn(2, char::is_whitespace);
        let expected = parts.next().unwrap().trim();
        let rel = parts.next().unwrap_or("").trim();
        if expected.len() != 64 || rel.is_empty() {
            panic!("Malformed line in manifest.sha256: {trimmed}");
        }
        let full = prefix.join(rel);
        let bytes = fs::read(&full).unwrap_or_else(|e| {
            panic!("Manifest entry missing '{}': {e}", full.display());
        });
        let actual = sha256_hex(&bytes);
        if actual != expected {
            panic!(
                "SHA-256 mismatch for '{}': expected {expected}, got {actual}",
                rel
            );
        }
        count += 1;
    }
    if count == 0 {
        panic!("manifest.sha256 is empty at '{}'", manifest_path.display());
    }
}

fn pick_lib(lib_dir: &Path, candidates: &[&str]) -> Option<String> {
    for &name in candidates {
        if lib_dir.join(format!("lib{name}.a")).exists()
            || lib_dir.join(format!("{name}.lib")).exists()
        {
            return Some(name.to_string());
        }
    }
    None
}

fn main() {
    println!("cargo:rerun-if-env-changed=TWINSUB_LIBASS_PREFIX");
    println!("cargo:rerun-if-changed=csrc/ass_log_shim.c");

    let target = env::var("TARGET").expect("TARGET not set");
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let workspace_root = manifest_dir.join("../..");

    let prefix = match env::var("TWINSUB_LIBASS_PREFIX") {
        Ok(p) if !p.trim().is_empty() => PathBuf::from(p),
        _ => workspace_root.join("vendor").join("libass").join(&target),
    };

    verify_manifest(&prefix);

    let include_dir = prefix.join("include");
    let lib_dir = prefix.join("lib");

    // Compile the ~25-line C99 vsnprintf log bridge.
    cc::Build::new()
        .file("csrc/ass_log_shim.c")
        .include(&include_dir)
        .warnings(true)
        .compile("twinsub_ass_log_shim");

    println!("cargo:rustc-link-search=native={}", lib_dir.display());

    // Static link order matters for GNU ld: dependents before dependencies.
    println!("cargo:rustc-link-lib=static=ass");
    if let Some(hb) = pick_lib(&lib_dir, &["harfbuzz"]) {
        println!("cargo:rustc-link-lib=static={hb}");
    }
    if let Some(ft) = pick_lib(&lib_dir, &["freetype", "freetype2"]) {
        println!("cargo:rustc-link-lib=static={ft}");
    }
    if let Some(fb) = pick_lib(&lib_dir, &["fribidi"]) {
        println!("cargo:rustc-link-lib=static={fb}");
    }
    if let Some(png) = pick_lib(&lib_dir, &["png16", "libpng16_static", "png", "libpng"]) {
        println!("cargo:rustc-link-lib=static={png}");
    }
    if let Some(z) = pick_lib(&lib_dir, &["z", "zlibstatic", "libzs", "zs", "zlib"]) {
        println!("cargo:rustc-link-lib=static={z}");
    }

    if target.contains("windows-gnu") {
        println!("cargo:rustc-link-lib=stdc++");
        println!("cargo:rustc-link-lib=dwrite");
        println!("cargo:rustc-link-lib=user32");
        println!("cargo:rustc-link-lib=gdi32");
        println!("cargo:rustc-link-lib=ole32");
        println!("cargo:rustc-link-lib=uuid");
        println!("cargo:rustc-link-lib=usp10");
        println!("cargo:rustc-link-lib=rpcrt4");
        println!("cargo:rustc-link-lib=m");
    } else if target.contains("windows-msvc") {
        println!("cargo:rustc-link-lib=dwrite");
        println!("cargo:rustc-link-lib=user32");
        println!("cargo:rustc-link-lib=gdi32");
        println!("cargo:rustc-link-lib=ole32");
        println!("cargo:rustc-link-lib=uuid");
        println!("cargo:rustc-link-lib=usp10");
        println!("cargo:rustc-link-lib=rpcrt4");
    } else if target.contains("apple-darwin") {
        println!("cargo:rustc-link-lib=c++");
        println!("cargo:rustc-link-lib=framework=CoreText");
        println!("cargo:rustc-link-lib=framework=CoreFoundation");
        println!("cargo:rustc-link-lib=framework=ApplicationServices");
        println!("cargo:rustc-link-lib=m");
    } else if target.contains("linux") {
        println!("cargo:rustc-link-lib=stdc++");
        println!("cargo:rustc-link-lib=fontconfig");
        println!("cargo:rustc-link-lib=m");
        println!("cargo:rustc-link-lib=pthread");
    }
}
