# Third-Party Notices

TwinSub v2 itself is released under the MIT License (see [`LICENSE`](../LICENSE)).

TwinSub v2 statically links the following open-source native libraries inside the isolated `twinsub-render-worker` subprocess only. The core library (`twinsub-core`), MKV extractor (`twinsub-mkv`), render client (`twinsub-render-client`), CLI (`twinsub-cli`), and desktop host (`src-tauri`) do **not** link any of these native libraries directly.

All upstream source archives are pinned by version and SHA-256 digest in [`scripts/build-libass.py`](../scripts/build-libass.py). Complete verbatim license texts are bundled in [`LICENSES/`](../LICENSES/).

| Component | Version | License | License Text | Upstream SHA-256 |
| --- | --- | --- | --- | --- |
| **libass** | `0.17.5` | ISC | `LICENSES/libass-ISC.txt` | `2dca25c0e0c837ddf00b52011b3f82cac1e4ddd3ad018227806b0c2288864acc` |
| **HarfBuzz** | `15.2.0` | Old MIT | `LICENSES/harfbuzz-MIT.txt` | `e2ec49090744383cdbe7df808c1cedaafba06a97be8dc4211fe546ba585f12cb` |
| **FreeType** | `2.15.0` | FreeType License (FTL) / GPL-2 | `LICENSES/freetype-FTL.txt` | `93cd47eb719c325107f2d3cf087d06299e944c3b48a40b55537302304dea1dd5` |
| **FriBidi** | `1.0.18` | LGPL-2.1-or-later | `LICENSES/fribidi-LGPL-2.1.txt` | `1de5e8073d035388b71d0b2d452b1da1f8caeea8a7702997b401fe1b6250727f` |
| **libpng** | `1.6.59` | libpng License v2 | `LICENSES/libpng-LICENSE.txt` | `2540302a1844ad2b2b501977abecfa850f265f97b78f065a712ab4074a89f5b5` |
| **zlib** | `1.4` | zlib License | `LICENSES/zlib-LICENSE.txt` | `4f11c512053d7bab8d9e9b89bde3575add3e4c50a383b42ef6cb837035fc5a7c` |

## Key Pure-Rust Crates

The pure-Rust crates powering TwinSub v2 are licensed under permissive open-source licenses (MIT / Apache-2.0 / BSD):

- `tauri` / `tauri-plugin-dialog` — MIT / Apache-2.0
- `matroska-demuxer` — MIT / Apache-2.0
- `flate2` (with pure-Rust `miniz_oxide` backend) — MIT / Apache-2.0
- `fontdb` — MIT
- `chardetng` / `encoding_rs` — Apache-2.0 / MIT
- `rayon` — MIT / Apache-2.0
- `serde` / `serde_json` / `thiserror` / `anyhow` / `clap` — MIT / Apache-2.0
- `png` — MIT / Apache-2.0

## Reproducible Build & LGPL-2.1 Compliance

- To reproduce the exact native build on Windows, macOS, or Linux:
  ```bash
  python scripts/build-libass.py --target <rust-target-triple>
  ```
- **FriBidi (LGPL-2.1-or-later)**: Complete corresponding source archive location and build recipe are pinned in `scripts/build-libass.py`, and the full LGPL-2.1 license text is included in `LICENSES/fribidi-LGPL-2.1.txt`. When distributing closed-source builds, follow LGPL-2.1 relinking or dynamic-linking obligations; for open-source distributions, keep this notice alongside full source availability.
