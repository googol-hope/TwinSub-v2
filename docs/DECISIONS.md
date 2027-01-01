# TwinSub v2 架构决策与踩坑记录（DECISIONS）

本文件记录已拍板的核心架构决策（ADR）以及 M1–M3 实际踩平的跨平台/构建/领域坑，避免后续对话重复讨论或返工。

---

## 一、核心架构决策（ADR）

### ADR-001：半透明背景框采用标准 ASS `BorderStyle=3`
- **背景**：ASS 规范中 `BorderStyle` 不能通过行内标签切换，且 `BorderStyle=3` 会复用 `\3c`/`\3a`/`\bord` 作为背景框颜色、透明度与内边距。`BorderStyle=4` 仅为 libass 私有扩展，PotPlayer/VSFilter 不兼容。
- **决策**：启用 `backgroundBox` 时使用标准 **`BorderStyle=3`**，将背景框颜色/不透明度/内边距映射至 `\3c`/`\3a`/`\bord`，`shadow` 作为框阴影，同时自动关闭文字描边。100% 兼容主流播放器（与 Apple / Netflix 磨砂框观感一致）。

### ADR-002：普通模式粗斜体 Delta 合并语义
- **背景**：v1 曾在每行开头输出预设 `\b1\i1` 后紧跟原样式默认 `\b0\i0`，导致预设粗斜体被静默覆写。
- **决策**：
  - 主对白 Style 自身携带的 `Bold=-1` **不**覆盖预设 `preset.bold`（避免切换细体预设看似失效）。
  - 仅保留**行内显式局部强调 Delta**（`\b`/`\i`/`\r`/`\rStyle` 结束时回到预设基准值，而非硬写 `\b0\i0`）以及**独立斜体/旁白 Style**。
  - 强制模式则剥离全部行内强调并严格统一为预设。

### ADR-003：同文件双事件双语默认保持双事件结构
- **决策**：`ConvertOptions.merge_dual_events` 默认为 `false`（分别应用 `TwinSub_ZH` / `TwinSub_EN` 样式，保持各自原时间轴 100% 零改动）；仅在用户显式勾选时合并为单条事件。

### ADR-004：渲染隔离与 Cargo Workspace 分层
- **决策**：
  - `twinsub-render-client` 保持 **100% 纯 Rust（零 C/libass 依赖）**，供 `twinsub-cli` 与 `src-tauri` 共用。
  - 仅 `twinsub-render-worker` 静态链接原生 `libass 0.17.5` 及其依赖链。
  - `apps/desktop/src-tauri` 从根 `Cargo.toml` 中 `exclude` 并使用独立 `[workspace]`，确保无头 CLI/Core/Worker CI 无需安装 GTK/WebKitGTK。

### ADR-005：Preset v1 兼容与 AppData UUID 预设存储
- **决策**：
  - `parse_preset_json` 自动识别 `version`/`Version`，精确兼容 v1 `FLUX.zh-en.json`（PascalCase 字段 + camelCase 别名）并产出迁移诊断。
  - 桌面端个人预设内部文件名一律采用 **UUID**（`<uuid>.json`），用户显示名仅存 JSON 内部，杜绝特殊字符/路径穿越风险。

### ADR-006：程序化电影场景底图
- **决策**：内置 4 套观影底图（深夜暗场 / 雪地高亮 / 高对比纹理 / 纯黑影院）使用纯 Canvas 程序化绘制（零大体积静态图、任意 DPI 锐利），同时支持用户拖入任意真实电影截图作为底图。

### ADR-007：纯 Rust MKV 内封字幕抽取（`twinsub-mkv`）
- **决策**：新增独立 `crates/twinsub-mkv`，采用 `matroska-demuxer 0.9` + `flate2`（`default-features = false`, `features = ["rust_backend"]` 纯 Rust `miniz_oxide`），零 FFmpeg / 零 C 编译器依赖。
- **细节**：探测仅读取 EBML Header / SegmentInfo / Tracks；抽取采用单遍流式扫描并按 `ReadOrder` 重排 ASS Block；`zlib` 解压带 4 MiB 单包上限防压缩炸弹；图形轨（PGS/VobSub）明确灰显提示需 OCR。

### ADR-008：懒加载 LRU 队列与流式有界并发批导出
- **决策**：大目录扫描先以 Lazy 轻量占位入队（不全文常驻内存），预览时按需解析并缓存至上限 8 份磁盘文档的 LRU（Demo 与内存虚拟源永久 pin）。批导出采用 `min(4, num_cpus)` 有界线程池，逐文件 `load → convert → atomic_write_non_overwriting → drop(doc)`，配合原子取消令牌实现优雅停止（等待正在落盘的当前文件安全写完，零半成品零 `.tmp` 残留）。

### ADR-009：`tauri.release.conf.json` 叠加配置与 macOS Universal 交叉静态构建
- **决策**：平时开发/单测使用干净的 `tauri.conf.json`（不强制预置 sidecar 二进制）；发布打包时叠加 `tauri.release.conf.json` 声明 `externalBin`、`resources`（自动随包分发 `LICENSE`、`THIRD-PARTY-NOTICES.md`、`LICENSES/*`）、Windows NSIS 与 macOS `11.0+`。`scripts/build-libass.py` 支持在 Apple Silicon Runner 上通过 CMake `-DCMAKE_OSX_ARCHITECTURES` + 自动生成的 Meson cross-file 交叉编译 `x86_64-apple-darwin`，再用 `lipo` 合并通用 `twinsub-render-worker`。

### ADR-010：逻辑 `PlayRes` 与显示光栅化分辨率分离、SHM 脏矩形零全帧拷贝与 Release 瘦身
- **背景**：真实商业字幕大量采用 `384×288` / `640×360` 的 `PlayRes`；直接将其作为 `libass` 输出像素尺寸会导致预览严重模糊。同时桌面端 3 块常驻高分 GPU `<canvas>` 和每帧 8.3 MB SHM 全帧堆拷贝推高了 WebView2 `gpu-process` Commit（`237.9 MB`），未 strip 的 Release `TwinSub-v2.exe` 达 `24.33 MB`。
- **决策**：
  - `PlayRes` 仅决定预览舞台纵横比与 ASS 逻辑坐标；`libass` 输出像素按舞台实际 CSS 尺寸 × `min(devicePixelRatio, 2)` 动态计算（常规模式边界框 `1280×720`，聚焦描边模式边界框 `1920×1080`，均取偶数且不向下截断至 `PlayRes`）。
  - 底图改纯 CSS 渐变 / 原生 `<img>`，`before`/`after` `<canvas>` 按 `compareMode` 按需挂载，移除重型 `backdrop-blur`。
  - `RenderWorkerSupervisor::render_frame_dirty_straight_rgba` 直接在 SHM 切片上按 `dirty_rect` 逐行反预乘提取 Straight RGBA；桌面端 `initial_slot_pixels` 降至 `1280×720` 并通过 `initial_font_index` 复用已加载的 `SystemFontIndex`（严格避免嵌套锁）。
  - 根 `Cargo.toml` 启用 `lto = "thin"` / `codegen-units = 1` / `strip = "symbols"`，`apps/desktop/src-tauri/Cargo.toml` 额外启用 `opt-level = "s"`（保留默认 `panic = "unwind"` 与 Worker `opt-level = 3`）。
  - 默认窗口尺寸由 `1380×860` 调整为 `1140×660`（居中，最小 `960×580`），适配 1080p@150% DPI。

---

## 二、已踩平的平台与 CI 坑（避坑速查）

| 平台 / 模块 | 症状 | 根因 | 已落地的修复 |
| --- | --- | --- | --- |
| **Windows GNU (`rustc 1.101.0`)** | `dlltool.exe: CreateProcess` | rustup 自带 `self-contained` 不含 `as.exe` | 安装便携版 `WinLibs (POSIX, MSVCRT)`（含 `gcc`/`as`/`dlltool`/`cmake`/`ninja`/`pkgconf`/`nasm`） |
| **Windows MSVC CI** | `libharfbuzz.a : fatal error LNK1143` | GitHub Runner 上误用 MinGW GCC 编译 C 依赖 | CI 加入 `ilammy/msvc-dev-cmd@v1`；`build-libass.py` 在 `is_msvc` 下强制 `CC=cl`/`CXX=cl`，并将 Meson 产出的 `lib*.a` 同步复制为 `*.lib` |
| **Windows MSVC CI** | `freetype.lib` / `libpng16_static.lib` 找不到 zlib 符号 | CMake `zlib 1.4` 在 MSVC 下产出文件名是 **`libzs.lib`** | 在 `build-libass.py` 与 `twinsub-render-worker/build.rs` 中补充 `libzs` / `libzs.lib` 候选名 |
| **Windows MSVC CI** | `ass_directwrite.c.obj` 缺 `__imp_GetDC` / `__imp_ReleaseDC` | DirectWrite 字体匹配调用了 Win32 `user32` | 在 `twinsub-render-worker/build.rs` 的 Windows 分支显式链接 `user32` |
| **macOS CI (`aarch64`)** | `libfreetype.a` 缺 `_HVF_*` 符号 | FreeType `2.15.0` 默认开启 Apple `HVF` 框架 | 在 `build-libass.py` 的 FreeType Meson 参数中加入 `-Dhvf=disabled` |
| **Linux CI (`ubuntu-latest`)** | `ERROR: Dependency "fontconfig" not found` | `PKG_CONFIG_LIBDIR` 覆盖了系统 `/usr/lib/.../pkgconfig` | 在 `build-libass.py` 的 Linux 分支仅前置追加 `PKG_CONFIG_PATH`，不覆盖 `PKG_CONFIG_LIBDIR` |
| **Linux / macOS CI** | `Permission denied (os error 13)` when spawning worker | 新版 Cargo `target/debug/build/twinsub-render-worker/` 是同名目录，`cand.exists()` 误判为可执行文件 | `supervisor.rs` 的 `resolve_worker_binary` 改为严格使用 `cand.is_file()` |
| **Windows GNU + Tauri 2** | `ld.exe: export ordinal too large: 101122` | `crate-type = ["lib", "cdylib", "staticlib"]` 触发 Debug 符号全量导出 DLL | 桌面端 `src-tauri/Cargo.toml` 精简为 `crate-type = ["lib"]` |
| **Windows + Tauri 托管状态** | `State<'_, AppState>` 不满足 `Send` | `WindowsJobObject` 含裸 Win32 `HANDLE` | 在 `supervisor.rs` 为独占拥有的 `WindowsJobObject` 实现 `unsafe impl Send` |
| **Rust Edition 2024** | `expected identifier, found reserved keyword gen` | `gen` 为 2024 Edition 保留字 | 变量/参数统一命名为 `generation` |
| **公开仓库合规** | `testsubs/` 含商业影视字幕文件 | 本地真实样本误入 `git add -A` 暂存区 | `.gitignore` 严格忽略 `/testsubs/`，公开仓仅保留合成样本 `tests/fixtures/` |
| **`matroska-demuxer` 版本差异** | `0.5.0` 的 `Frame` 无 `duration`、`ContentEncoding` 字段不同 | crates.io 最高 compatible 锁在了 `0.5.0` | 显式升级至 `matroska-demuxer = "0.9"`（含 `frame.duration: Option<u64>` 与 `ContentCompAlgo::{Zlib, Stripping}`），进度追踪改用 `Arc<AtomicU64>` 包装 `ProgressReader` |
| **CJK 标签 UTF-8 切片 Panic（真实字幕回归发现）** | `testsubs/` 3/5 样本 `inspect` panic：`end byte index 4/5 is not a char boundary` | `ass_tags.rs:222` 对 `\fn微软雅黑` 等含多字节 CJK 的标签直接做 `&body_trimmed[..prefix.len()]`；`ass.rs` / `time.rs` 亦有同类裸切片 | 全部改为 `.get(..prefix.len()).is_some_and(...)` 并拦截非 ASCII 单字母标签首字节；补充合成回归测试并通过全部 5/5 真实样本 + 10 组像素逐字节一致校验 |
| **Windows GNU 便携版缺 `WebView2Loader.dll`** | 双击 `TwinSub-v2.exe` 报「找不到 `WebView2Loader.dll`」 | `x86_64-pc-windows-gnu` 下 `webview2-com-sys` 默认动态链接 `WebView2Loader.dll`（与 `twinsub-desktop.exe` 同目录生成）；MSVC 下则为静态链接 | `scripts/prepare-release-assets.py` 打包便携 ZIP 时自动检测并打入同级 `WebView2Loader.dll`（支持 `--webview2-loader` 覆盖） |
| **Tauri 2 直接 `cargo build --release` 报 `localhost 拒绝连接`** | 打开本地便携版显示无法访问 `localhost:1420` | 未使用 `tauri build` 且 `Cargo.toml` 缺 `custom-protocol` feature 时，`tauri` 按 `cfg(dev)` 编译并指向 `devUrl` | `src-tauri/Cargo.toml` 新增 `custom-protocol = ["tauri/custom-protocol"]`，本地 Release 打包显式传入 `--features custom-protocol` 以内嵌 `apps/desktop/dist/` |
| **macOS Universal `tauri build` 找不到 sidecar** | `resource path binaries/twinsub-render-worker-aarch64-apple-darwin doesn't exist` | `tauri build --target universal-apple-darwin` 会先逐架构编译切片并校验各自 triple 后缀的 sidecar | `scripts/prepare-release-assets.py stage-sidecar --universal` 同时复制 `-aarch64-apple-darwin`、`-x86_64-apple-darwin` 并生成 `-universal-apple-darwin` |
| **Windows 11 弹出终端错误 `0x800700e8`** | 启动 `twinsub-render-worker.exe` 时弹窗报错且无渲染画面 | 桌面端是 `windows_subsystem = "windows"`，未传 `CREATE_NO_WINDOW` 启动控制台子进程时 Win11 会拉起 Windows Terminal (ConPTY) | `supervisor.rs` 在 Windows 分支为子进程设置 `creation_flags(CREATE_NO_WINDOW)` (`0x0800_0000`) |
| **Tauri 2 二进制 IPC 报 `DataView` TypeError** | `First argument to DataView constructor must be an ArrayBuffer` | `tauri.conf.json` 的 CSP 未放行 `connect-src 'self' ipc: http://ipc.localhost https://ipc.localhost`，导致 WebView2 拦截自定义协议并回退到 `postMessage`（JSON `number[]`） | 在 CSP 中显式放行 Tauri 2 IPC 协议，并在前端 `parseBinaryPreviewFrame` 中兼容 `ArrayBuffer` / `Uint8Array` / `number[]` |
| **`fonts.rs` 多字节 CJK 标签切片隐患** | 含 `{\特效}` / `{\fn微软雅黑}` 等多字节 UTF-8 时裸 `&s[..len]` 潜在 panic | `strip_prefix_ci` 与 `extract_inline_fn_tags` 未做 char 边界安全切片 | 统一改为 `.get(..n).is_some_and(|h| h.eq_ignore_ascii_case(...))` 并补充单测 |
| **旧版 `PlayRes 384×288` 预览模糊 + 4:3 纵向裁剪** | 打开 `testsubs/` 真实字幕画面糊字、小窗口下字幕底边裁切 | `PreviewStage` 将 `playRes` 直接当作输出位图尺寸且 `stageBoxRef` 仅限制宽度未限制最大高度 | 由外层视口 `ResizeObserver` 等比计算 `boxW/boxH`，`libass` 按物理显示尺寸（上限 `1280×720` / 聚焦 `1920×1080`）光栅化 |
