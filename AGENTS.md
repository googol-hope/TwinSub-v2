# AGENTS.md — TwinSub v2 协作与工程指南

> **给新对话 / 协作者的第一页入口**：开始任何 M4 / M5 开发或 Bug 修复前，请先阅读本文件与 [`docs/STATUS.md`](docs/STATUS.md)、[`docs/DECISIONS.md`](docs/DECISIONS.md)。完整初始规格见 [`docs/TwinSub-v2-设计规格与交接文档.md`](docs/TwinSub-v2-设计规格与交接文档.md)。

## 1. 产品边界（严格禁止越界）
TwinSub v2 是一款**简洁优雅、跨平台、零运行时依赖、100% 本地离线**的双语字幕样式美化工具（核心目标：3 秒出片、100% 不损原字幕与源文件）。

**坚决不做**：
- 机器翻译、AI 润色或 ASR 语音识别
- 时间轴编辑、变速拉伸或音频对齐
- 视频播放或硬压字幕到视频（仅支持抽离 MKV 内封字幕轨 / 单帧底图）
- 特效、卡拉 OK、矢量绘图编辑器（遇到此类条目必须原样逐字节透传）
- 任何云端服务或遥测上报

## 2. 领域红线（历史实战沉淀，修改前必看）
1. **普通模式粗斜体语义**：严禁用原样式默认 `\b0\i0` 覆写预设粗/斜体；主对白样式自身的 `Bold=-1` 服从 `preset.bold`；仅保留行内显式强调 Delta（`\b`/`\i`/`\r`/`\rStyle` 结束时回到预设基准值而非硬写 `0`）及独立斜体/旁白 Style。
2. **独立颜色与透明度**：拆分文字 (`\1c`/`\1a`)、描边 (`\3c`/`\3a`)、阴影 (`\4c`/`\4a`)；UI 用直觉不透明度 `0%–100%`，底层反算 ASS Alpha `00=不透明 / FF=全透明`。开启半透明背景框时采用标准 **`BorderStyle=3`**（框占用 `\3c`/`\3a`/`\bord`，文字描边自动关闭，100% 播放器兼容）。
3. **`PlayRes` 缺失回退**：严格对齐 `libass 0.17.5+`（双缺 `384×288`；缺 Y 且 X=1280 → 1024 否则 `max(1,(X-1)-(X-1)/4)`；缺 X 且 Y=1024 → 1280 否则 `Y+Y/3`）。
4. **词边界样式推荐**：按非字母数字分词匹配排除招牌/歌词/OP/ED/标题/特效，绝不能误杀 `Subtitle` / `Subtitles`。
5. **宽容解析 + 无损保护**：脏 SRT/VTT/ASS 走局部降级 + 诊断，零整文件拒收；`\t`、`\k*`、`\p1+`、矢量 `\clip`、`\pos`/`\move`、非空 `Effect`、`Comment:`、未选中 Style、未知扩展标签全部**逐字节透传**。
6. **预览隔离架构**：预览必须使用 **Micro-ASS + 独立子进程 `twinsub-render-worker`**（IPC + 双缓冲共享内存 + Generation Guard + 2s 看门狗 + 崩溃熔断自愈）。**禁止**让 `twinsub-core`、`twinsub-render-client`、`twinsub-cli` 或 `src-tauri` 直接链接任何 C/C++ 原生字幕库。
7. **非覆盖原子落盘与版权红线**：同目录 `.twinsub-<uuid>.tmp` + `sync_all()` + `hard_link` 非覆盖递增（`.2.ass`, `.3.ass`）；绝不触碰源文件。真实影视字幕位于 `testsubs/`（已 `.gitignore`），**严禁提交到公开仓库**。

## 3. Monorepo 结构速览
```text
TwinSub-v2/
├── Cargo.toml                  # 根 Workspace（显式 exclude apps/desktop/src-tauri）
├── crates/
│   ├── twinsub-core/           # 纯 Rust 零 UI：编码探测、容错 AST/IR、双语识别、合轨、转换、Micro-ASS、参考提取、原子 IO
│   ├── twinsub-render-client/  # 纯 Rust 零 libass：IPC 协议、共享内存、fontdb 字体索引、PNG 导出、Worker 监护与自愈
│   ├── twinsub-render-worker/  # 唯一静态链接 libass 0.17.5 + HarfBuzz + FreeType + FriBidi + libpng + zlib 的子进程
│   └── twinsub-cli/            # twinsub CLI（inspect / convert / merge / extract / preview）
├── apps/desktop/               # Tauri 2 + React 19 + TypeScript + Vite + Tailwind CSS v4 桌面端
│   ├── src-tauri/              # 独立 Cargo workspace（免除无头 CI 的 GTK/WebKitGTK 依赖）
│   └── src/                    # 三栏工作台 UI
├── scripts/build-libass.py     # 可复现跨平台静态 libass 构建脚本（锁定版本 + SHA-256 + manifest.sha256）
├── tests/fixtures/             # 合成回归样本（可公开）
├── testsubs/                   # 本地真实影视字幕测试集（已 gitignore，禁止提交）
└── docs/                       # 规格书、STATUS、DECISIONS、THIRD-PARTY-NOTICES
```

## 4. 本地构建与测试命令（Windows / WinLibs GNU）
```powershell
# 1. 准备 PATH（Rust + WinLibs MinGW-w64）
$mingwBin = (Get-ChildItem "$env:LOCALAPPDATA\Microsoft\WinGet\Packages\BrechtSanders.WinLibs.POSIX.MSVCRT*" -Recurse -Filter "dlltool.exe" | Select-Object -First 1).DirectoryName
$env:PATH = "$env:USERPROFILE\.cargo\bin;$mingwBin;$env:PATH"

# 2. 首次或升级依赖时编译静态 libass 0.17.5（输出至 vendor/libass/x86_64-pc-windows-gnu）
& ".venv-build\Scripts\python.exe" scripts/build-libass.py --target x86_64-pc-windows-gnu

# 3. 根 Workspace 构建与测试（先 build 确保 twinsub-render-worker 二进制存在）
cargo build --workspace --release
cargo test --workspace --release -- --nocapture

# 4. 桌面端前端校验与构建
npm run build --prefix apps/desktop

# 5. 桌面端 Tauri 宿主后端测试与构建
cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml -- --nocapture
cargo build --manifest-path apps/desktop/src-tauri/Cargo.toml
```

## 5. 文档同步约定
- 每完成一个里程碑或解决重大平台/领域坑时，同步更新：
  - [`docs/STATUS.md`](docs/STATUS.md)（完成度、最新实测指标、CI 运行号、下一步清单）
  - [`docs/DECISIONS.md`](docs/DECISIONS.md)（新增 ADR 或已解决的平台/CI 踩坑记录）
