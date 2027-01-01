# TwinSub v2

[![CI](https://github.com/googol-hope/TwinSub-v2/actions/workflows/ci.yml/badge.svg)](https://github.com/googol-hope/TwinSub-v2/actions/workflows/ci.yml)

**简洁优雅、跨平台、零运行时依赖、100% 本地离线**的双语字幕样式美化工具。  
在 3 秒内将杂乱的中英双语 ASS / SRT / WebVTT 字幕转换为影院级排版，并严格保证**不损原字幕文本、时间轴与受保护特效**。

> **核心原则**：不做翻译、不做时间轴编辑、不做视频播放/压制、零云端上传。

## ✨ 核心特性

- **真实 `libass 0.17.5` 排版 + 崩溃隔离渲染**：独立 `twinsub-render-worker` 子进程通过 IPC + 共享内存双缓冲传输 Premultiplied RGBA 脏矩形，1080p Micro-ASS 实测平均 **`0.28 ms/帧`**（Release，真实字幕稳态 `0.05–0.37 ms/帧`）；即使异常字幕触发崩溃或超时，也能 `< 1s` 自动隔离重启且主界面零数据丢失。
- **100% 无损保护**：`\t` 动画、`\k*` 卡拉 OK、`\p1+` 矢量绘图、矢量 `\clip`、`\pos`/`\move` 招牌、非空 `Effect`、`Comment:`、未选中 Style 与未知扩展标签一律逐字节透传。
- **修复真实影视字幕痛点**：
  - 独立拆分文字 (`\1c`/`\1a`)、描边 (`\3c`/`\3a`)、阴影 (`\4c`/`\4a`) 颜色与不透明度，支持标准 `BorderStyle=3` 半透明深色背景框 + 100% 不透明白字；
  - 普通模式正确合并粗体/斜体 Delta，绝不覆写预设粗斜体；
  - `PlayRes` 缺失回退严格对齐 `libass 0.17.5+`；
  - 词边界样式推荐，避免误杀 `Subtitle` / `Subtitles`；
  - 宽容解析野生脏 SRT/VTT/ASS（自动探测 UTF-32/UTF-16/UTF-8/GB18030/Big5/Shift-JIS，局部降级 + 诊断）。
- **三种双语形态全支持**：单事件多行双语、同文件双事件同轴配对、双文件时间窗口合轨。
- **Preset v2 与 v1 兼容**：内置 8 套电影级预设，支持导入 v1 JSON 自动迁移、`TWINSUB2:` 分享码、从参考 ASS 加权提取样式。
- **跨平台零门槛**：`Rust` + `Tauri 2` + `React 19` + `Tailwind CSS v4`，无需安装 `.NET` 或 Python 运行时。

## 📦 工程进度

- [x] **M1**：`twinsub-core` 核心引擎 + `twinsub-cli`（14/14 core + 2/2 CLI 测试通过）
- [x] **M2**：`twinsub-render-client` + `twinsub-render-worker` 静态 `libass 0.17.5` 隔离渲染引擎 + `twinsub preview`（三平台 CI 全绿）
- [x] **M3**：`apps/desktop` Tauri 2 三栏桌面工作台与 60fps 实时预览舞台
- [x] **M4**：文件夹异步安全扫描与懒加载 LRU 队列、纯 Rust MKV 内封字幕抽取 (`twinsub-mkv`)、参考 ASS 可视化吸取弹窗、双文件合轨向导、流式有界并发批导出
- [x] **M5**：多平台 Release 打包工作流（Windows NSIS/10.6 MB 便携版 ZIP、macOS Universal DMG、Linux AppImage/deb）、`LICENSES/` 自动化合规闸门与 5 份本地真实商业字幕全量回归（10 组像素逐字节一致）

详细进度见 [`docs/STATUS.md`](docs/STATUS.md)，架构决策与踩坑记录见 [`docs/DECISIONS.md`](docs/DECISIONS.md)。

## 🚀 CLI 快速上手

```bash
# 查看编码、PlayRes、推荐对白样式与诊断信息
twinsub inspect input.ass --json

# 单文件 / 整季文件夹批量转换（默认普通模式，--force 强制统一）
twinsub convert input.ass --preset netflix-cinema --out output.ass
twinsub convert ./season1/ --preset my-style.json --out-dir ./styled --force --jobs 4

# 双文件合轨转换
twinsub merge movie.zh.srt movie.en.srt --preset netflix-cinema --out movie.bilingual.ass

# 从参考 ASS 提取预设（按双语条目加权主入口 / 按双 Style）
twinsub extract ref.ass --event 12 --out my-style.json
twinsub extract ref.ass --zh-style Default --en-style EN --out my-style.json

# 无头 libass 渲染单帧预览图
twinsub preview input.ass --preset netflix-cinema --event 2 --out preview.png --bg dark

# 纯 Rust 探测与抽取 MKV 内封字幕轨（零 FFmpeg 依赖）
twinsub mkv tracks movie.mkv --json
twinsub mkv extract movie.mkv --track 1 --preset netflix-cinema --out-dir ./styled
```

## 🛠️ 本地构建

需要工具：Rust stable、Python 3（安装 `meson`）、CMake、Ninja、NASM、`pkgconf`/`pkg-config`（Windows 推荐 WinLibs MinGW-w64 或 MSVC Build Tools），以及 Node.js 22（桌面前端）。

```bash
# 1. 可复现静态编译 libass 0.17.5 及全部依赖（含 SHA-256 校验）
python scripts/build-libass.py

# 2. 编译并测试核心引擎、渲染子进程与 CLI
cargo build --workspace --release
cargo test --workspace --release

# 3. 校验并构建桌面端前端
npm ci --prefix apps/desktop
npm run build --prefix apps/desktop

# 4. 测试桌面端 Tauri 宿主后端
cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml
```

## 📄 文档与许可

- 设计规格书：[`docs/TwinSub-v2-设计规格与交接文档.md`](docs/TwinSub-v2-设计规格与交接文档.md)
- AI 协作入口：[`AGENTS.md`](AGENTS.md)
- 项目进度：[`docs/STATUS.md`](docs/STATUS.md)
- 架构决策与踩坑录：[`docs/DECISIONS.md`](docs/DECISIONS.md)
- 第三方原生库许可说明（含 LGPL-2.1 `FriBidi` 合规说明）：[`docs/THIRD-PARTY-NOTICES.md`](docs/THIRD-PARTY-NOTICES.md)
- 发布前实机验收清单：[`docs/RELEASE-CHECKLIST.md`](docs/RELEASE-CHECKLIST.md)
- 本项目许可协议：[`LICENSE`](LICENSE)（MIT）及上游原生库全文 [`LICENSES/`](LICENSES/)
