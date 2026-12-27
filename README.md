# 智课工坊（Studio）

Windows 桌面培训课件制作工具：把 PPT 课件做成带讲稿、配音、字幕和互动题的培训视频。五步流水线：**导入与备课 → 审稿与教学 → 代表片 → 全课制作 → 复核与导出**。

技术栈：Tauri 2 + Vue 3 + Pinia 前端，Rust 工作区（domain / director / engine / jobs / media / models / store / export）后端，离线语音引擎 GPT-SoVITS + Whisper（运行时约 3.84 GB，不入 Git，离线包就位）。

## 当前状态（2026-12-27）

**当前执行[第二轮整改计划](docs/studio-v1-plan/remediation-round2/README.md)。** 首轮候选 C 独立复审有 8 组工程通过、7 组需返工，另有正式配音 F2 第三句未通过。先核[首轮开发基线](docs/studio-v1-plan/remediation-round2/BASELINE.md)，再按[第二轮台账](docs/studio-v1-plan/remediation-round2/STATUS.md)接手。计划提交不含隔离交付的首轮产品变更。已通过且不受影响的项目沿用原证据。

**本人离线自用工程候选；不是可安装或可分发版本。** [现状、实物与门禁](docs/runbook/v1-self-use.md)区分已实现、Windows 局部实跑及仍需现场验证的步骤。后续改动以同一版本的实际程序、运行时和独立验收结果为准。

操作主线：导入 PPT／页图 → 审稿、分章和教学编排 → 试听代表片（可跳过，跳过不算已听）→ 制作全课 → 逐段听看、人工确认、导出与登记。仅做独立配音时不必导入 PPT。应用默认不启用真实付费服务。源工程可重开、已生成文件、已审核、已交付是不同状态。

开发核验与历史数据见[逐卡回执](docs/studio-v1-plan/STATUS.md)。历史 ZK 报告仅代表原版本；Windows 曾跑过的短课、Office 导入或普通 Release 编译不能替代本版本安装、回退、真人听看或长课验收。

## 仓库结构

| 位置 | 用途 |
|---|---|
| `desktop/` | Tauri 2 + Vue 3 桌面客户端（`src/` 界面，`src-tauri/` 原生壳） |
| `crates/` | Rust 工作区：domain 领域模型、director 编排、engine 语音引擎、jobs 任务、media 媒体、models 模型、store 存储、export 导出 |
| `adapters/office/` | Office 导页适配（高保真自动导页依赖 Office，手动导入逐页 PNG 为替代） |
| `engines/TrainingVoiceOffline/` | 离线语音引擎根；`runtime/` 为约 3.84 GB 离线运行时（私有 Python、GPT-SoVITS v2、RoBERTa、HuBERT、G2PW、Whisper-small、ffmpeg），不入 Git |
| `resources/` | 运行时逐文件清单（`runtime-manifest/`，只按清单装配）与历史预置音色的隔离台账（默认不启用） |
| `docs/` | `progress/` 任务卡回执与整合说明，`decisions/` 架构决策，`runbook/` 安装与发布候选 |
| `RustStudio-Plan/` | 原交接包：设计文档、30 张任务卡、五步样稿、7 张设计图、Schema、技能快照（历史基线，进度以 `docs/progress/` 为准） |
| `scripts/` | 运行时核对与装配脚本 |
| `.local/` | 仅本机验证结果，不分发 |

仓库不含个人声音、照片、原课程、讲师身份配置、API Key 与历史生成物；首次制作语音需对当前用途独立授权并登记参考声。离线资料随项目准备不代表第三方软件已获得对外分发许可，模型与引擎许可见引擎根 `licenses/`。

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

克隆源码不会下载模型。只在责任人准入的只读安装根使用与该版本相符的受控运行包；不再提供从旧目录自动补齐或按现场文件重建信任清单的 `--stage`。不要修改用户原有安装目录。没有语音组件仍可离线备课。五份历史预置音色无可核渠道凭据，不作为默认声音、示范素材或授权记录。

## 核对离线运行包与候选

在受信审查工作站运行（请以实际安装的**绝对路径**替换示例）；普通安装机不需要系统 Python，`package.ps1` 可用 PowerShell 先逐件验证专用 Python，再运行检查。

~~~powershell
python -B scripts/verify_runtime.py --install-root "E:\Studio-Candidate" --target internal
pwsh -NoProfile -File scripts/package.ps1 -VerifyOnly -InstallRoot "E:\Studio-Candidate" -Target internal
pwsh -NoProfile -File scripts/package.ps1 -VerifyOnly -InstallRoot "E:\Studio-Candidate" -Target customer
~~~

完整性合格不等于知识产权准入或批准发布。已解包的成品必须以成品目录外的受信版本描述逐件反查，不能拿目录自报清单放行；当前无签名成品，两渠道均不得发包。自检只认本次进程结果，诊断写入当前用户 `Studio/diagnostics`。见 [S03 回执](docs/studio-v1-plan/receipts/S03.md)。

## 文档入口

[开工提示词](开工提示词.md) · [V1 整合说明](docs/progress/STUDIO-V1-CLOUD-INTEGRATION.md) · [整体方案](RustStudio-Plan/PLAN.md) · [任务清单](RustStudio-Plan/LIST.md) · [技能核对](RustStudio-Plan/spec/SKILLS.md) · [安装](docs/runbook/install.md) · [发布候选](docs/runbook/release-candidate.md)
