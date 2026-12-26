# 智课工坊（Studio）

Windows 桌面培训课件制作工具：把 PPT 课件做成带讲稿、配音、字幕和互动题的培训视频。五步流水线：**导入与备课 → 审稿与教学 → 代表片 → 全课制作 → 复核与导出**。

技术栈：Tauri 2 + Vue 3 + Pinia 前端，Rust 工作区（domain / director / engine / jobs / media / models / store / export）后端，离线语音引擎 GPT-SoVITS + Whisper（运行时约 3.84 GB，不入 Git，离线包就位）。

## 当前状态（2026-12-26）

**V1 云端整合候选，等待 Windows 实机独立验收。** 客户端已编码，五步流水线均可操作；不是发布版本，没有安装包。

已实现并有自动化核验（细节与边界见 [V1 整合说明](docs/progress/STUDIO-V1-CLOUD-INTEGRATION.md)）：

- ① 导入与备课：文字/图片来源、外发材料预览与成本确认、长课分窗、撤销与续取
- ② 审稿与教学：带页码/来源/原句的建议、采纳/撤销、人工标注、逐笔板书、问题与讲评成对加入、独立二次审稿
- ③ 代表片：真实 MP4 生成，嵌入播放器点字幕、拖波形、调速度；输入变化须重新生成
- ④ 全课：多章/全片/字幕/互动题/板书与圈画真实生成，暂停中断可重开，未授权音色不偷换声音
- ⑤ 复核与导出：问题回原句、逐段确认与人工署名、导出核验清单/章节/整片/字幕，签收不匹配拒绝
- 项目库与旧课：只读副本保存、原件指纹重绑、复制版本不继承通过/签收/音色授权、只重做变化片段
- 设置与故障排查：脱敏诊断导出、线上连接测试（先预览、确认预算）

核验基线（2026-12-23 整合树）：Rust 工作区 96 测试通过；Web 前端 19 套 87/87 通过，类型检查与构建通过；真实 FFmpeg 媒体专项与 SQLite 迁移回归通过。输入均为合成/虚构素材。

**仍待实机与人工验收，不能算已完成：** Windows 原生运行（Office、WebView2、系统文件选择器、凭据管理）、真实模型服务与账单（ZK-27）、真实录音/课件与长课吞吐、全新机器安装/升级/回滚与新手试用（ZK-28/29/30）。任务板状态见 `docs/progress/ZK-*.md`。

## 仓库结构

| 位置 | 用途 |
|---|---|
| `desktop/` | Tauri 2 + Vue 3 桌面客户端（`src/` 界面，`src-tauri/` 原生壳） |
| `crates/` | Rust 工作区：domain 领域模型、director 编排、engine 语音引擎、jobs 任务、media 媒体、models 模型、store 存储、export 导出 |
| `adapters/office/` | Office 导页适配（高保真自动导页依赖 Office，手动导入逐页 PNG 为替代） |
| `engines/TrainingVoiceOffline/` | 离线语音引擎根；`runtime/` 为约 3.84 GB 离线运行时（私有 Python、GPT-SoVITS v2、RoBERTa、HuBERT、G2PW、Whisper-small、ffmpeg），不入 Git |
| `resources/` | 运行时逐文件清单（`runtime-manifest/`，只按清单装配）与授权预置音色 |
| `docs/` | `progress/` 任务卡回执与整合说明，`decisions/` 架构决策，`runbook/` 安装与发布候选 |
| `RustStudio-Plan/` | 原交接包：设计文档、30 张任务卡、五步样稿、7 张设计图、Schema、技能快照（历史基线，进度以 `docs/progress/` 为准） |
| `scripts/` | 运行时核对与装配脚本 |
| `.local/` | 仅本机验证结果，不分发 |

仓库不含个人声音、照片、原课程、讲师身份配置、API Key 与历史生成物；首次使用需独立授权并导入讲师。离线资料随项目准备不代表第三方软件已获得对外分发许可，模型与引擎许可见引擎根 `licenses/`。

## 开发

```powershell
pnpm install
pnpm dev          # 启动桌面端开发
pnpm typecheck    # Vue 类型检查
pnpm test:unit    # 前端单元测试
pnpm build        # 前端构建
cargo test --locked   # Rust 工作区测试
```

## 新机克隆后就位离线运行时

克隆本仓后，`engines/TrainingVoiceOffline/runtime/` 默认为空目录（未随 Git 分发）。请将离线 CPU 运行时包中的 `runtime/` 目录复制到 `engines/TrainingVoiceOffline/runtime/`（若原机同级存在 `../TrainingVoiceOffline_Windows_CPU_v1.0/TrainingVoiceOffline`，也可运行 `python scripts/verify_runtime.py --stage` 补齐），再执行下方只读核对。

## 从项目根复核运行时

```powershell
$b = 'engines/TrainingVoiceOffline'
$py = "$b/runtime/python/python.exe"
& $py -I -B -X utf8 scripts/verify_runtime.py
& $py -I -B -X utf8 "$b/app/cli.py" selftest
& $py -I -B -X utf8 RustStudio-Plan/checks/plan_test.py
& $py -I -B -X utf8 RustStudio-Plan/checks/skills_test.py --root "$b/skill"
& $py -I -B -X utf8 RustStudio-Plan/checks/flow_test.py "$b/skill/training-video-producer/scripts" "$b/skill/training-voice-producer/scripts"
```

只读核对用不带参数的 `verify_runtime.py`。`--stage` 仅供原机从旧清单补齐缺件，切勿用作安装命令。`selftest` 会在引擎根写本次自检记录，按白名单打包时排除。完整目录迁移请保留路径结构；跨电脑运行需另测。

## 文档入口

[开工提示词](开工提示词.md) · [V1 整合说明](docs/progress/STUDIO-V1-CLOUD-INTEGRATION.md) · [整体方案](RustStudio-Plan/PLAN.md) · [任务清单](RustStudio-Plan/LIST.md) · [技能核对](RustStudio-Plan/spec/SKILLS.md) · [安装](docs/runbook/install.md) · [发布候选](docs/runbook/release-candidate.md)
