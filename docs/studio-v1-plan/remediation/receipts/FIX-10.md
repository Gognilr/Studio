# FIX-10　制作用途预检与独立工作区隔离

R12、R13；对应 S05/S06/S08。2026-12-27，调度指定云端 GPT-6.2 Astra / medium；Windows 隔离候选，未使用本机 Codex。HEAD `d87085cd395235f4e487dfd0e42bc94093b3a2b1`，继承 FIX-01～09。**受控界面与原生单元/集成边界通过；未进行原生整机实装、真实录音或音质签收。**

## 同输入改前、改后

| 输入与操作 | 改前 | 改后及边界 |
|---|---|---|
| 在已保存的虚构课改选「试听甲」，进入样片再进入制作预检 | 讲师检查显示「试听甲 · 原声」，无启动也无纠正入口 | 样片页明确仅试听；预检标记不能制作，显示改选/登记按钮。键盘 Enter 打开声音中心；用途不符不可选；选「课程乙」（制作）仍在预检，开始按钮出现。其余页图、脚本等检查继续独立生效，未发起正式任务。 |
| 两次课程→独配→同一课程：首趟主动选择独配「独配丙」（可本机导出）并编稿 | 两趟独配均继承课程「试听甲」 | 首次未选；第二趟恢复独配自己的「独配丙」，独配文本不变，每次返回原课程仍选「试听甲」。独配页只接受具备本机导出用途的声音，产生候选前没有可核听或导出的东西。 |
| 一面写入失败，尝试切到另一面 | 非历史主缺陷，本轮增补故障分支 | 独配自动保存失败后不能返回，原文可见；恢复写权限再返回成功。课程改选后保存失败，独配入口留在原课且讲稿不丢；恢复后可切换，再次打开该课是新保存的「课程乙」。 |
| 无许可、仅旧片回放、试听、制作、制作及导出、过期、撤回、过时版本 | 已有原生区分；原 UI 将试听等同制作 | 受控组件逐态断言；旧片回放不产生新声音选择。原生矩阵与 Windows 封存旧片重复验证，测试分层而非一条端到端授权。取消只关对话框，不授权。迟到目录/改变版本不冒选，迟到独配候选只丢弃；不恢复核听或课程签收。 |

## 实现与兼容性

- `App.vue`、`views/ProductionView.vue`、`views/SpeakerSheet.vue`、`stores/session.ts`、`stores/production.ts`（以上相对 `desktop/src/`），以及 `desktop/src/__tests__/workspace-purpose.test.ts`。修正全课预检、状态、纠正入口及等待完成后的发起前用途复查。新的选择只引用现有作用域和有效版本；登记仍需真实录音、确认人和明确勾选，由原生命令裁决。不能扩大原授权。
- 独配选声仅在本会话保存身份和版本；重新进入按当前目录/撤回状态核实，首次不从课程复制。课程仍按各自保存的工作区重新打开。独配文字、逐段候选、试听及核对沿用独立生命周期；未把许可/成片/核听回执写入草稿，无 schema 变更。保持 FIX-03 本会话撤回禁用及 FIX-04 在途任务归属；FIX-05 疑音提示和 FIX-08 读音绑定不改。
- SHA 身份清单 `.local/fix10/source.json`（最终磁盘字节及逆向重建改前 LF 摘要）；回退仅限 `.local/fix10/delta.patch` 本卡差异。先保留新稿和现场状态；**不回滚**许可、撤回记录、任务、课程、其他修复。逆向只检查、未执行。
- 页面「智课工坊」；Edge 159.0.4402.78，1280×720、DPR 1，受控虚构本地 IPC、实际 App、真实按钮/键盘。原态与改后同页分别见 `.local/fix10/{exact-before,release}-preflight.png` 和 `{exact-before,release}-independent.png`；改选对话框 `release-picker.png`。界面矩阵和原生测试没有访问真人声音、外部模型、真实项目或现场数据。

## 实际命令与证据

| 命令或操作 | 原始本地日志、SHA-256 | 退出码 | 执行 / 失败 / 跳过 |
|---|---|---:|---|
| 隔离前态执行 exact-before.py：同输入、真实 Edge 控件 | `.local/fix10/exact-before.log` · `19823876984bb31583ed4f173e1a7edfc552ee38bc4e3277091b0ec9661ba93e` | 1 | 1 条流程，命中 3 个旧行为 |
| 执行 edge.py release：改选、键盘确认、往返及双工作面保存故障 | `.local/fix10/release.log` · `ccb8e83eff66982a5b12ca4601260b3d64499b20fc4dca520d86ff0272b921e0` | 0 | 1 条流程，两次完整往返及一次失败恢复 |
| pnpm --filter @studio/desktop exec vitest run（下列 9 个测试文件） | `.local/fix10/release-unit.log` · `48a66f1b73b0c4c5e1cd5d1ec367c422efa0f5713a6ed9d56a261d51dc9a03cc` | 0 | 58 / 0 / 0 |
| pnpm --filter @studio/desktop typecheck | `.local/fix10/release-type.log` · `54a57627efd86b3a64ec47927e5109d2837b3f0e820459f3775ce36b1a04b9ec` | 0 | 类型检查 |
| cargo test --locked --offline -j1 -p studio-engine --lib matrix_expiry_and_scope_changes | `.local/fix10/matrix.log` · `94b94f3bcc0c99364d6157d1c3cd168c4b911921927319c3e7c7798e0f3a8f8a` | 0 | 1 / 0 / 0（其余过滤） |
| cargo test --locked --offline -j1 -p studio-desktop --lib native_checkpoint::tests:: | `.local/fix10/native.log` · `5d5ff9cc5642627283afcd27fd660c3c44d4e66b393574b61daea64a0573be64` | 0 | 3 / 0 / 0（其余过滤） |
| cargo test --locked --offline -j1 -p studio-jobs | `.local/fix10/jobs.log` · `950471955531eac639599803f6a23169e63395edd7a02e5313515527546868c7` | 0 | 8 / 0 / 0（lib/doc 0） |
| git diff --check | `.local/fix10/checked.log` · `f538bb74b4747e0939159a70c1722f00f6625e5e2fc66675e7e6f33f74fca08d` | 0 | 检查，含原有换行提示 |
| git apply --reverse --check --ignore-space-change .local/fix10/delta.patch | `.local/fix10/reverse-check.log` · `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` | 0 | 只做可撤回检查，未实际回退 |

前端文件：workspace-purpose、speaker-rights-s05、voiceDraftFlow、production-receipts、s08-queue、native-sample、sample-stream、job-ownership、audio-pipeline（均在 `desktop/src/__tests__/*.test.ts`）。58 项含本卡新增 10 项；重跑数不累加。原生分别验证制作/导出等级及版本/有效期、仅回放的 Windows 封存与撤回、任务持久状态。这里只跑命中的原生过滤器，未声称全部原生门禁。旧的 `before.log` 因测试适配器错误保存嵌套草稿而失败，不作结论；`before2.log` 修正后得到两次串用讲师。最终 `exact-before.log` 在仅反向重建本卡前态的隔离副本复测同核心动作。

未验：现场授权/跨 Windows 账户、原生 WebView2 同窗口全链路、实际模型合成/独配导出、系统 DPI/读屏、人工核听。浏览器授权数据为虚构测试目录，不是现场许可；没有跳过原生验证、安装、提交、推送或变更台账。本卡交回总调度，不启动后卡。

证据清单：`.local/fix10/evidence.json` · `270a38c7c6f971e3f064ae94a0865e90b6844f3f1fb26408d1360b848e884e5b`。
