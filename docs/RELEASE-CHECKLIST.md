# TwinSub v2 发布前实机验收清单（RELEASE-CHECKLIST）

> 本清单用于发布前在**无开发环境（无 `.NET` / Python / Rust / Visual Studio）**的干净实机上完成最终签收。

---

## 一、自动化闸门（每次发版必过）

- [ ] `python scripts/verify-licenses.py` 通过（许可原文齐备、SHA-256 与 `build-libass.py` 一致、`testsubs/` 未入库、隔离边界无越界）
- [ ] `cargo test --workspace --release` 全绿
- [ ] `cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml` 全绿
- [ ] `npm run build --prefix apps/desktop` 零错误
- [ ] `python scripts/run-local-regression.py --require-files` 全绿（5 份本地真实商业字幕零损保护、时间轴不变、渲染 `< 5 ms/帧`）
- [ ] `cargo test --release -p twinsub-render-client -- --ignored --nocapture`（Micro-ASS 与整文件 ASS 逐字节像素一致）
- [ ] GitHub Actions `ci.yml` 与 `release.yml` 全平台产物成功生成，并附带 `SHA256SUMS.txt`

---

## 二、Windows 10 / 11 干净实机验收

测试环境要求：**未安装 `.NET` / Python / Rust / VS Build Tools**，分别测试 **100% / 125% / 150% DPI**。

- [ ] **绿色便携版 ZIP**：解压至含**中文与空格**的路径（如 `D:\测试 目录\TwinSub`），双击 `TwinSub-v2.exe` 直接启动；确认目录内含 `twinsub-render-worker.exe`、`twinsub.exe`、`THIRD-PARTY-NOTICES.md`、`LICENSES/`
- [ ] **NSIS 安装包**：单用户安装/启动/卸载流程顺畅，无 UAC 异常
- [ ] **界面清晰度（100% / 125% / 150% DPI）**：字体锐利无模糊、三栏无截断、弹窗居中可滚动
- [ ] **核心 3 秒闭环**：
  - [ ] 启动自动加载内置双语演示字幕（点击导出时自动排除演示字幕）
  - [ ] 拖入单份 ASS/SRT/VTT（含 GBK/UTF-16 编码）自动识别对白范围
  - [ ] 切换 8 套影院预设、滑块微调 60fps 流畅无卡顿
  - [ ] 画布上下拖动字幕直接修改 `marginBottom`（标尺同步）
  - [ ] `原字幕 | 分屏对比 | 新样式` 滑杆对比正常
  - [ ] 开启 `BorderStyle=3` 半透明背景框后白字 100% 不透明清晰可读
  - [ ] `Ctrl+Z` / `Ctrl+Y` 撤销重做正常
- [ ] **M4 高级能力**：
  - [ ] 拖入整季文件夹：异步安全扫描、懒加载按需预览、批量导出进度与优雅停止正常、导出报告可筛选
  - [ ] 拖入 `.mkv` 文件：毫秒级列出轨道、正确灰显图形字幕、成功抽取文本轨
  - [ ] 「吸取参考」弹窗：从参考 ASS 提取并保存个人预设，限制诊断清晰展示
  - [ ] 「双文件合轨」向导：自动识别角色、互换、配对预览与载入舞台正常
- [ ] **崩溃隔离自愈**：预览时在任务管理器强杀 `twinsub-render-worker.exe`，主界面不崩溃且 1 秒内自动重启恢复渲染
- [ ] **离线与文件安全**：断网可用；导出文件绝不覆盖源文件（冲突自动递增 `.2.ass`）；异常中断无 `.tmp` 残留

---

## 三、macOS Retina（Apple Silicon / Intel Universal DMG）

- [ ] 挂载 `.dmg` 拖入 `/Applications` 启动正常（验证 Universal 二进制：`lipo -info` 显示 `arm64 x86_64`）
- [ ] Retina 高分屏字幕描边与背景框锐利
- [ ] CoreText 字体列表加载与新装字体「刷新系统字体」正常
- [ ] `.app/Contents/Resources/` 中包含 `LICENSE`、`THIRD-PARTY-NOTICES.md`、`LICENSES/`

---

## 四、Linux x64（AppImage / `.deb`）

- [ ] `chmod +x *.AppImage && ./TwinSub*.AppImage` 在纯净 Ubuntu 22.04+ 直接启动
- [ ] Fontconfig 字体枚举与中文回退渲染正常
- [ ] CLI `twinsub --version`、`twinsub mkv tracks`、`twinsub preview` 运行正常

---

## 五、开源许可与版权合规终审

- [ ] 确认发布页与安装包均附带 `LICENSE`、`THIRD-PARTY-NOTICES.md` 及 `LICENSES/` 下全部 6 份许可原文
- [ ] 确认 `SHA256SUMS.txt` 与实际上传产物一一匹配
- [ ] 确认公开仓库与 Release Notes 中**零**商业影视字幕原文或受版权保护样本
