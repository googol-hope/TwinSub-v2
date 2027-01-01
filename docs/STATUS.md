# TwinSub v2 项目进度快照（STATUS）

> 本文件用于在多个会话间快速同步项目当前状态，每次里程碑完成后更新。

- **当前阶段**：M1 / M2 / M3 / M4 / M5 工程、性能优化与清晰度/窗口修复全部完成 🎉
- **最新基线提交**：`8873663`（本轮优化前基线；待推送本轮优化提交）
- **GitHub Actions CI**：
  - 上一轮 CI **[Run #53147616385](https://github.com/googol-hope/TwinSub-v2/actions/runs/53147616385) — 5 / 5 ALL GREEN ✅**
  - 上一轮 Release 试打包 **[Run #53152361181](https://github.com/googol-hope/TwinSub-v2/actions/runs/53152361181) — 5 / 5 ALL GREEN ✅**
  - `windows-latest`（`x86_64-pc-windows-msvc` + 静态 `libass 0.17.5` + DirectWrite + Debug/Tests/Release）：**SUCCESS**
  - `macos-latest`（`aarch64-apple-darwin` + 静态 `libass 0.17.5` + CoreText + Debug/Tests/Release）：**SUCCESS**
  - `ubuntu-latest`（`x86_64-unknown-linux-gnu` + 静态 `libass 0.17.5` + Fontconfig + Debug/Tests/Release）：**SUCCESS**
  - `desktop-frontend`（`tsc --noEmit && vite build`）：**SUCCESS**

---

## 已完成里程碑

### M1 · 核心引擎与 CLI（`twinsub-core` + `twinsub-cli`）✅
- 多编码自动探测（UTF-32/UTF-16/UTF-8 BOM → 严格 UTF-8 → `chardetng` 回退 + 手动覆盖）
- 容错无损 AST（`AssDocument` + 原行透传切片 + 零正则 `{...}` 状态机 + SRT/WebVTT HTML 栈修复 + 残留 `{\an8}` / 字面 `{}` 区分 + `TIME_COLLAPSED`）
- `PlayRes` 回退严格对齐 `libass 0.17.5+`
- 词边界样式推荐（排除招牌/歌词/OP/ED/标题/特效，绝不误杀 `Subtitle`）
- Unicode 标量值 CJK 扩展区识别 + 单字英文上下文消歧 + 中英混杂句判定 + 同文件双事件配对 + 双文件确定性合轨
- 转换器：普通模式粗斜体 Delta 修复、独立文字/描边/阴影色与透明度、`BorderStyle=3` 半透明背景框、`inline_single_event` / `dual_style_events` 双模式
- `< 2KB` Micro-ASS 切片、参考 ASS 提取（按双语条目加权主入口 + 双 Style 入口 + 限制诊断）
- Preset v2 + 8 套内置影院预设 + **完整兼容 `FLUX.zh-en.json` v1 迁移层**
- 安全目录扫描（跳过 symlink/junction）+ 非覆盖原子落盘（16 线程并发验证零损坏零覆盖）
- CLI：`inspect` / `convert` / `merge` / `extract` / `preview`
- 验收：**12 core + 1 CLI E2E = 13 / 13 通过**

### M2 · 隔离 `libass 0.17.5` 渲染引擎（`twinsub-render-client` + `twinsub-render-worker`）✅
- `scripts/build-libass.py` 可复现构建脚本（锁定 `zlib 1.4` / `libpng 1.6.59` / `fribidi 1.0.18` / `freetype 2.15.0` / `harfbuzz 15.2.0` / `libass 0.17.5` + SHA-256 + `manifest.sha256`）
- 独立 C99 `vsnprintf` 日志桥（规避跨语言 `va_list` ABI 风险）+ Windows `SetDefaultDllDirectories` 防劫持 + `dup` 隔离 IPC `stdout`
- 命名共享内存双缓冲 Ping-Pong 槽位（Premultiplied RGBA + 脏矩形局部清理）
- Generation Guard + Windows Job Object + 2s 超时看门狗 + 崩溃透明重启 + 5s/3次 熔断保护
- `fontdb` 系统字体索引（中英文族名双向别名 + 缺失字体探测 + 热刷新）
- 实测性能（Release 1080p Micro-ASS）：**`0.30 ms/帧`（`304 µs`）**（远优于 `< 5 ms/帧` 目标）
- 产物体积（Release）：`twinsub.exe` **4.73 MB**、`twinsub-render-worker.exe` **5.31 MB**
- 验收：**6 / 6 Worker 集成测试通过**（含 Micro-ASS 与整文件 ASS 逐字节像素一致、半透明框像素断言、强杀 `< 1s` 自愈、看门狗/熔断、缺失字体上报）

### M3 · Tauri 2 桌面工作台（`apps/desktop`）✅
- 宿主 `src-tauri`（零 `libass` 链接）：`tauri::ipc::Response` 原始二进制直传（脏矩形 Straight-RGBA，零 Base64 / 零 PNG 编解码）、UUID 内部文件名 AppData 预设存储、v1/v2 导入、`TWINSUB2:` 分享码、内置演示字幕（含保护招牌与需确认条，导出自动排除）
- 前端 React 19 + TypeScript + Vite + Tailwind CSS v4 三栏工作台：
  - 顶栏（打开、`原字幕 | 分屏对比 | 新样式`、Undo/Redo、明暗主题、导出 ASS）
  - 左栏（队列徽标、智能 Style 范围、保护计数、可折叠高级强制模式）
  - 中央舞台（4 套程序化电影场景底图 + 自定义截图拖入、直接上下拖动调 `marginBottom` + 参考标尺、聚焦描边缩放、可拖动分屏滑杆、`ReviewDrawer` 异常抽屉、`MissingFontToast` 缺失字体非阻塞提示）
  - 右栏（8 套可视化预设卡片画廊、我的预设、导入/分享码、`中文 | 英文 | 布局` 分段精调、分组搜索字体选择器、可折叠高级布局）
- 验收：前端 `tsc --noEmit && vite build`（**93.6 KB gzip**，0 错误）+ Tauri 宿主 **3 / 3 单测通过** + 本地 WinLibs GNU 编译链接成功

---

## 已完成里程碑（M1 – M5 全部完成）

### M5 · 多平台打包、许可合规检查与真实字幕回归 ✅
- **开源许可与自动化合规闸门**：
  - 根目录新增项目 `LICENSE`（MIT）与 `LICENSES/`（从 SHA-256 校验过的上游源码包原文提取全部 6 份许可：`libass-ISC.txt`、`harfbuzz-MIT.txt`、`freetype-FTL.txt`、`fribidi-LGPL-2.1.txt`、`libpng-LICENSE.txt`、`zlib-LICENSE.txt`）
  - 同步更新 [`THIRD-PARTY-NOTICES.md`](THIRD-PARTY-NOTICES.md) 并新增 [`scripts/verify-licenses.py`](../scripts/verify-licenses.py)（校验许可齐备、版本与 SHA-256 同步、`testsubs/` 未入库、隔离边界无越界及打包产物 `--verify-bundle`），已接入 `ci.yml` 与 `release.yml`
- **跨平台打包与 Release 工作流**：
  - [`apps/desktop/src-tauri/tauri.release.conf.json`](../apps/desktop/src-tauri/tauri.release.conf.json)：以叠加配置声明 sidecar（`externalBin`）、随包许可资源、Windows NSIS 中文/单用户安装与 macOS `11.0+`
  - [`scripts/build-libass.py`](../scripts/build-libass.py)：扩展支持在 `arm64` macOS Runner 上交叉静态构建 `x86_64-apple-darwin`（`MACOSX_DEPLOYMENT_TARGET=11.0` + 自动生成 Meson cross-file）
  - [`scripts/prepare-release-assets.py`](../scripts/prepare-release-assets.py)：sidecar 归位（含 macOS `lipo` Universal 合并）、Windows 绿色便携版 ZIP 组装与 `SHA256SUMS.txt` 生成
  - [`.github/workflows/release.yml`](../.github/workflows/release.yml)：推送 `v*` Tag 或手动 `workflow_dispatch` 构建 Windows x64（NSIS + Portable ZIP + CLI）、macOS Universal（DMG + CLI）、Linux x64（AppImage + deb + CLI）与 `SHA256SUMS.txt`
  - [`docs/RELEASE-CHECKLIST.md`](RELEASE-CHECKLIST.md)：无开发环境干净机（100%/125%/150% DPI）与 Retina 实机验收清单
- **本地 Windows 便携版实测产物**：
  - `dist-release/TwinSub-v2-0.1.0-windows-x64-portable.zip`（**`10.61 MB`**，含桌面端 + `twinsub-render-worker.exe` + `twinsub.exe` CLI + `LICENSE` + `THIRD-PARTY-NOTICES.md` + `LICENSES/`），通过 `verify-licenses.py --verify-bundle` ✅
- **真实影视字幕回归顺手修复重大 Bug**：
  - `testsubs/` 全量回归抓出 `ass_tags.rs` 在解析含 CJK 字体名/样式名标签（如 `\fn微软雅黑`、`\r中文字幕`）时的 UTF-8 多字节切片 panic，以及 `ass.rs` / `time.rs` 同类隐患；已全部改为 `.get(..n)` 边界安全检查并补充合成回归测试（`twinsub-core` 现为 **14 / 14** 通过）
- **本地 `testsubs/` 5 份真实商业字幕全量回归（严格脱敏统计，零台词泄露）**：

| Sample | Format | PlayRes | Events | Transformed | Protected | Micro-ASS | Cold Preview | Warm Micro-ASS (FLUX / Box) | Pixel Parity | Status |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| sample-01 | ass | 384×288 | 395 | 394 | 0 | 711 B | 10.11 ms | 70 µs / 122 µs | EXACT | PASS |
| sample-02 | ass | 384×288 | 373 | 373 | 0 | 844 B | 10.06 ms | 52 µs / 151 µs | EXACT | PASS |
| sample-03 | ass | 640×360 | 771 | 681 | 90 | 3329 B | 5.11 ms | 79 µs / 188 µs | EXACT | PASS |
| sample-04 | ass | 384×288 | 1138 | 1138 | 0 | 897 B | 10.34 ms | 107 µs / 230 µs | EXACT | PASS |
| sample-05 | ass | 384×288 | 641 | 641 | 0 | 1003 B | 11.12 ms | 135 µs / 368 µs | EXACT | PASS |

- **全量自动化测试汇总**：根 Workspace Release **23 / 23**（`core` 14 / `mkv` 1 / `render-client` 6 [`0.28 ms/帧`] / `cli` 2）+ 忽略项真实像素一致性 **1 / 1**（10 组全匹配）+ 桌面端 `src-tauri` **6 / 6** + 前端 `tsc --noEmit && vite build`（`104.10 kB gzip`，0 错误）

### M4 · 高级能力与批处理体验 ✅
- **文件夹异步安全扫描 + 懒加载队列**：`parse_subtitle_file` 读前 `metadata().len()` 64 MiB 硬上限预检；`scan_subtitle_files_with_options` 支持后台取消、进度事件 (`twinsub://scan-progress`) 与可选扫描 `.mkv`；桌面端队列采用按需懒加载 + 有界 LRU 文档缓存（默认 8 份磁盘文档，Demo 与内存虚拟源永久 pin 不被淘汰）
- **纯 Rust MKV 内封字幕抽取 (`crates/twinsub-mkv`)**：基于 `matroska-demuxer 0.9` + `flate2`（纯 Rust `miniz_oxide` 后端，零 FFmpeg / 零 C 依赖），毫秒级轨道探测（不扫描 Cluster）、单遍多轨流式抽取、支持 `S_TEXT/ASS` / `S_TEXT/SSA`（按 `ReadOrder` 重排并结合 `TimestampScale` 精确还原时间轴）/ `S_TEXT/UTF8` / `S_TEXT/WEBVTT`、支持 `zlib`（含 4 MiB 单包防炸弹上限）与 `Header Stripping` 解码、图形轨（PGS/VobSub）友好灰显说明；CLI 新增 `twinsub mkv tracks` / `twinsub mkv extract`；桌面端新增 `MkvTrackModal`（恰好勾选 2 轨时支持一键进入双文件合轨）
- **参考 ASS 可视化吸取弹窗 (`ReferenceExtractModal`)**：复用 `extract_from_event`（加权主入口）与 `extract_from_styles`（辅助入口），支持实时视觉预览、参考画布展示、透明列出 `ReferenceExtractionLimitation` 限制诊断，并支持一键应用或保存为个人预设
- **双文件合轨向导 (`DualMergeModal`)**：复用 `merge_dual_files`（150ms 容差 / ≥60% 重叠率、1-to-N 保持原轴、孤立条目告警），支持一键互换中/英角色、配对抽样预览、同时拖入 2 份字幕时弹出快捷合轨提示条
- **流式有界并发批导出 (`BatchExportModal` + `batch_export.rs`)**：`min(4, num_cpus)` 有界工作池，逐文件 `load → convert → atomic_write_non_overwriting → drop(doc)`，自动排除演示字幕，支持原目录/指定目录（保留相对子目录结构）、实时进度条、优雅停止（等待当前原子写入安全完成，零 `.tmp` 残留）与可筛选诊断报告面板
- **验收**：根 Workspace Release **22 / 22 通过**（`core` 13 / `mkv` 1 / `render-client` 6 [`0.27 ms/帧`] / `cli` 2），桌面端 `src-tauri` **6 / 6 通过**，前端 `tsc --noEmit && vite build`（**104.10 KB gzip**，0 错误）

---

## 体验修复与性能优化实测对比（Windows 11 Release 便携版）

### 已修复体验问题
- **真实字幕预览模糊 + 4:3 画布纵向裁剪**：`testsubs/` 中 4/5 样本 `PlayRes` 为 `384×288`（另 1 份 `640×360`），此前直接以 `PlayRes` 光栅化再被 CSS 放大 2.5×–6×；现已将 `PlayRes` 严格仅用于纵横比约束，由 `ResizeObserver` 按实际显示物理像素（常规上限 `1280×720`，4:3 最高 `960×720`；聚焦描边模式上限 `1920×1080`，4:3 最高 `1440×1080`）交给 `libass` 矢量锐利渲染，并完整适配舞台容器防纵向裁剪。
- **默认窗口过大**：`tauri.conf.json` 默认窗口由 `1380×860`（最小 `1080×700`）调整为 **`1140×660`**（居中显示，最小 `960×580`），兼容 1080p@150% 可用区不超屏；左栏收窄至 `236px`、右栏收窄至 `300px`，释放更多中央预览舞台空间。

### 核心性能优化前后对比

| 指标 | 优化前基线 | 优化后实测 | 变化 |
| --- | --- | --- | --- |
| **静置 CPU（8 个业务进程）** | `0.0%` | **`0.0%`** | 持平 |
| **WorkingSetPrivate（真实物理内存）** | `102.6 MB` | **`100.4 MB`**（含 `conhost` `101.9 MB`） | `-2.2 MB (-2.1%)` |
| **PrivateBytes（整套 Commit）** | `353.3 MB` | **`242.7 MB`**（含 `conhost` `245.7 MB`） | **`-110.6 MB (-31.3%)`** |
| **`msedgewebview2 (gpu-process)` Commit** | `237.9 MB` | **`127.0 MB`** | **`-110.9 MB (-46.6%)`** |
| **`TwinSub-v2.exe` 体积** | `24.33 MB` | **`6.13 MB`** | **`-18.20 MB (-74.8%)`** |
| **`twinsub-render-worker.exe` 体积** | `5.31 MB` | **`3.17 MB`** | **`-2.14 MB (-40.3%)`** |
| **`twinsub.exe` CLI 体积** | `5.15 MB` | **`2.40 MB`** | **`-2.75 MB (-53.4%)`** |
| **Windows 便携版 ZIP** | `10.78 MB` | **`5.17 MB`** | **`-5.61 MB (-52.0%)`** |
| **1080p Micro-ASS 单帧延迟（空载）** | `0.28–0.35 ms` | **`0.35 ms (348 µs)`** | 持平 |

### 主要落地项
- **优化 1**：4 套内置电影底图改纯 CSS 渐变、自定义底图改 `<img>`（卸除 `backdropCanvasRef`），`before/after` `<canvas>` 按需挂载（默认 `after` 模式仅 1 块 GPU `<canvas>`），动态预览分辨率（常规 `<= 1280×720` / 聚焦 `<= 1920×1080`），移除重型 `backdrop-blur`，消除 `paintOverlay` 对齐时的二次 `Uint8ClampedArray` 拷贝，并合并 `after/before` 为单 `rAF` 顺序管线消除 `split` 竞态。
- **优化 2**：`RenderWorkerSupervisor::render_frame_dirty_straight_rgba` 直接从 SHM 切片按脏矩形逐行反预乘提取 Straight RGBA（消除 60fps 下 1080p 全帧 8.3 MB 堆分配抖动）；桌面端初始 `initial_slot_pixels` 设为 `1280×720`。
- **优化 3**：`SystemFontIndex` 支持 `Clone` 并通过 `WorkerConfig.initial_font_index` 注入复用，`refresh_system_fonts` 同步刷新 Worker 侧索引；顺手修复 `fonts.rs` 两处 UTF-8 边界切片隐患并补单测。
- **优化 4**：根 `Cargo.toml` 与 `apps/desktop/src-tauri/Cargo.toml` 启用 `lto = "thin"` / `codegen-units = 1` / `strip = "symbols"`（宿主端 `opt-level = "s"`，保持 `panic = "unwind"` 与 Worker `opt-level = 3`）。
- **优化 5**：稳定 `useWorkspace` 中 `activeFile` / `effectivePreviewPreset` / `EMPTY_SCOPE` 引用与 `App.tsx` 回调，防止非样式状态变更触发冗余渲染；`FontPicker` 收起时不筛选不渲染；`LeftQueuePanel` 使用 `memo` + `contentVisibility: 'auto'`。
- **最新自动化测试汇总**：根 Workspace Release **26 / 26**（`core` 14 / `mkv` 1 / `render-client` 2 单测 + 7 集成 / `cli` 2）+ 真实 `testsubs/` 回归 **5 / 5 PASS** + `--ignored` 真实像素一致性 **10 / 10 EXACT** + 桌面端 `src-tauri` **6 / 6** + 前端 `tsc --noEmit && vite build`（`104.61 kB gzip`，0 错误）。

---

## 后续可选发布动作
- [ ] 在干净无开发环境 Windows 10/11（100%/125%/150% DPI）与 macOS Retina 按 [`docs/RELEASE-CHECKLIST.md`](RELEASE-CHECKLIST.md) 完成最终人工签收
- [ ] 在 GitHub Actions 手动触发 `release.yml`（或推送 `v0.1.0` Tag）产出三平台正式安装包（NSIS / Universal DMG / AppImage）与 `SHA256SUMS.txt`
