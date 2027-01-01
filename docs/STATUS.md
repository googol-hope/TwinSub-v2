# TwinSub v2 项目进度快照（STATUS）

> 本文件用于在多个会话间快速同步项目当前状态，每次里程碑完成后更新。

- **当前阶段**：M1 / M2 / M3 / M4 已完成并全部通过本地自动化验收，准备提交推送并进入 **M5**
- **最新基线提交**：`4b3f2f0`（M4 提交前）
- **GitHub Actions CI**：**[Run #53142162319](https://github.com/googol-hope/TwinSub-v2/actions/runs/53142162319) — 4 / 4 ALL GREEN ✅**
  - `windows-latest`（`x86_64-pc-windows-msvc` + 静态 `libass 0.17.5` + DirectWrite + Debug/Tests/Release）：**SUCCESS**
  - `macos-latest`（`aarch64-apple-darwin` + 静态 `libass 0.17.5` + CoreText + Debug/Tests/Release）：**SUCCESS**（1m07s）
  - `ubuntu-latest`（`x86_64-unknown-linux-gnu` + 静态 `libass 0.17.5` + Fontconfig + Debug/Tests/Release）：**SUCCESS**（56s）
  - `desktop-frontend`（`tsc --noEmit && vite build`）：**SUCCESS**（15s）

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

## 已完成里程碑（含 M4）

### M4 · 高级能力与批处理体验 ✅
- **文件夹异步安全扫描 + 懒加载队列**：`parse_subtitle_file` 读前 `metadata().len()` 64 MiB 硬上限预检；`scan_subtitle_files_with_options` 支持后台取消、进度事件 (`twinsub://scan-progress`) 与可选扫描 `.mkv`；桌面端队列采用按需懒加载 + 有界 LRU 文档缓存（默认 8 份磁盘文档，Demo 与内存虚拟源永久 pin 不被淘汰）
- **纯 Rust MKV 内封字幕抽取 (`crates/twinsub-mkv`)**：基于 `matroska-demuxer 0.9` + `flate2`（纯 Rust `miniz_oxide` 后端，零 FFmpeg / 零 C 依赖），毫秒级轨道探测（不扫描 Cluster）、单遍多轨流式抽取、支持 `S_TEXT/ASS` / `S_TEXT/SSA`（按 `ReadOrder` 重排并结合 `TimestampScale` 精确还原时间轴）/ `S_TEXT/UTF8` / `S_TEXT/WEBVTT`、支持 `zlib`（含 4 MiB 单包防炸弹上限）与 `Header Stripping` 解码、图形轨（PGS/VobSub）友好灰显说明；CLI 新增 `twinsub mkv tracks` / `twinsub mkv extract`；桌面端新增 `MkvTrackModal`（恰好勾选 2 轨时支持一键进入双文件合轨）
- **参考 ASS 可视化吸取弹窗 (`ReferenceExtractModal`)**：复用 `extract_from_event`（加权主入口）与 `extract_from_styles`（辅助入口），支持实时视觉预览、参考画布展示、透明列出 `ReferenceExtractionLimitation` 限制诊断，并支持一键应用或保存为个人预设
- **双文件合轨向导 (`DualMergeModal`)**：复用 `merge_dual_files`（150ms 容差 / ≥60% 重叠率、1-to-N 保持原轴、孤立条目告警），支持一键互换中/英角色、配对抽样预览、同时拖入 2 份字幕时弹出快捷合轨提示条
- **流式有界并发批导出 (`BatchExportModal` + `batch_export.rs`)**：`min(4, num_cpus)` 有界工作池，逐文件 `load → convert → atomic_write_non_overwriting → drop(doc)`，自动排除演示字幕，支持原目录/指定目录（保留相对子目录结构）、实时进度条、优雅停止（等待当前原子写入安全完成，零 `.tmp` 残留）与可筛选诊断报告面板
- **验收**：根 Workspace Release **22 / 22 通过**（`core` 13 / `mkv` 1 / `render-client` 6 [`0.27 ms/帧`] / `cli` 2），桌面端 `src-tauri` **6 / 6 通过**，前端 `tsc --noEmit && vite build`（**104.10 KB gzip**，0 错误）

---

## 待开展里程碑

### M5 · 多平台打包、实机验收与发布
- [ ] GitHub Actions Release 工作流（Windows x64 NSIS + 便携版、macOS Universal DMG、Linux AppImage）
- [ ] 随包分发 `THIRD-PARTY-NOTICES.md` 与 `LICENSES/` 合规检查
- [ ] 干净无开发环境 Windows 10/11（100%/125%/150% DPI）与 macOS（Retina）实机验收
- [ ] `testsubs/` 本地真实影视字幕全量回归测试（保持不入库）
