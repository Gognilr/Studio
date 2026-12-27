# 智课工坊 · ZK-30 历史候选清单

**以下记录仅代表历史 ZK-30，不是最新候选或发布批准。当前入口：[自用候选与门禁](v1-self-use.md)。**

> 本文件汇总 `ZK-01`–`ZK-30` 全仓实现与验证矩阵。按 `HANDOFF.md` 与 `QA.md` 规定，当前处于 **内部可审阅候选（Internal Preview Candidate）**，在 Windows 真机实测、离线 3.84 GB 运行时联调与 `ZK-27` 真实模型最小授权验收完成前，**不标记为发布就绪**。

## 已在 Linux 沙箱通过的自动化门禁
- `cargo fmt --all -- --check`：PASS
- `cargo test --all-targets --locked`：24/24 PASS（覆盖 `domain`、`store`、`jobs`、`engine`、`models`、`director`、`media`、`export` 共 8 个核心箱）
- `cargo clippy --all-targets --locked -- -D warnings`：PASS（0 警告）
- `pnpm run typecheck`（`vue-tsc --noEmit`）：PASS
- `pnpm run test:unit`（Vitest + happy-dom）：6/6 PASS
- `pnpm run build`（Vite）：PASS
- `python3 -B RustStudio-Plan/checks/plan_test.py`：5/5 PASS
- `python3 -B RustStudio-Plan/checks/skills_test.py --root engines/TrainingVoiceOffline/skill`：12/12 PASS

## 待 Windows 真机与现场授权补齐项
1. **Windows 原生构建与 Tauri 2 WebView2 实拍**（`ZK-01`, `ZK-05`–`ZK-08`, `ZK-28`, `ZK-29`）：在 Windows 执行 `./scripts/doctor.ps1`、`cargo check --workspace`、`cargo tauri build` 及多分辨率/200% DPI 截图对照。
2. **离线 3.84 GB 语音运行时与 Office COM 实机联调**（`ZK-09`–`ZK-14`, `ZK-20`–`ZK-24`）：在放有本地 `runtime/` 与 PowerPoint 的 Windows 机器上执行真实合成与导图验收。
3. **真实云端模型最小验收（`ZK-27`）**：当前标记 `BLOCKED-LIVE`（沙箱无用户 API Key 与计费授权），需在本地按预算上限与明确授权执行后补齐实测成本记录。
4. **3 名首次使用者观察走查（`ZK-29`）**：需现场观察记录。
