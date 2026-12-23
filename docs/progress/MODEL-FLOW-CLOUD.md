# 模型备课与逐页稿：云端接线回执

基线 `25512bd6834b47c3bc3fad196071b5743d2685e4`；独立分支 `work/cloud-model-flow`。真实付费请求 0 次，ZK-27 保持 **BLOCKED-LIVE**。本次不改五步流程，不替换离线稿或个人声音。

## 从哪里用

1. 在桌面模型设置中选定服务商、地址及模型，保存 Key；Key 只进 Windows 凭据管理器，仅用于已绑定的模型配置和地址。普通网页或演示不会发送。
2. 在导入页核对并确认允许发送的材料，进入备课页「模型备课与逐页稿」。只选本次需要的连续 1～24 页，标题、正文、备注可分别排除。勾选的图片必须先裁切，再看实际像素预览。不会附上原始课件、文件路径或声音。
3. 填有效费率和模型上下文上限，先看本次范围、材料、模型地址、预算及最大预留。仅最后的明确确认才发出一次请求。达到项目上限、草稿过期、已归档、只读或网络错误时不自动重试。无官方用量时按预留封顶，不把估算当实收。
4. 收到逐页来源、备课要点、讲稿及图片观察后，选中本页目标段。点装入只生成差异；再手动接受或拒绝，不自动覆写、不代签审核。返回无来源引用、越页、过时材料等按规则拒绝。

## 实现与边界

`crates/models/src/dispatch/` 负责单次请求、HTTPS 传输、预算预留、输出模式及逐字引用；`os_key.rs` 管 Windows 凭据；`desktop/src-tauri/src/model_flow.rs` 绑定真实项目及版本；`ModelAssistant.vue`、`modelDispatch.ts` 和讲稿编辑器负责范围、差异、采纳来源。三种选择通过 OpenAI 兼容的非流式接口工作：DeepSeek、通义千问及手动配置的兼容服务。图片模型不保证每个服务商/模型可用。拒绝重定向，失败不自动再次调用。费用单位为美元的美分；真实价格、上下文和账单由使用者向服务商确认。

## 本次云端验证

| 验证 | 结果 |
|---|---|
| `cargo test -p studio-models` | exit 0，5 个调度/预算用例及原有 7 个用例全部通过。真实 TCP 到环回假服务，未接真实模型。 |
| `pnpm --filter @studio/desktop test:unit` | exit 0，11 套 / 50 项。页面范围收窄最后一次修改后另定向回跑下列两套。 |
| `pnpm --filter @studio/desktop exec vitest run src/__tests__/model-dispatch.test.ts src/__tests__/scope-consent.test.ts` | exit 0，10 项通过，包含确认前不发送与缩小最终正文范围。 |
| `cargo test -p studio-models --lib reservation_is_atomic_across_restarts_and_revisions` | exit 0，1 项；验证并发预留与后续账本读取，不等于实机断电恢复。 |
| `pnpm --filter @studio/desktop typecheck` 和 `pnpm --filter @studio/desktop build` | 均 exit 0。 |
| `cargo check --locked -p studio-desktop --tests --target x86_64-pc-windows-gnu` | exit 0。编译检查覆盖 Win32 凭据调用和 Tauri 命令，不等于 Windows 上实际运行。 |
| 云端 Chromium 1550×1080 | 实际 Vue 备课组件 + 虚构课件 + 模拟 Windows IPC / 模型；从预览、发送、装入差异直至人工接受。回执截图不是真实桌面或模型效果证明。 |

## 本机放行还需做什么

- Windows 新建虚构课件，在 WebView2 中验证 Key 保存、重新打开、解绑；只对获准且已核价的供应商手动发送一次。核对实际选中范围、输出、真实账单与预算；分别用文字模型和明确支持图像的模型验证。
- 保存并重开人工采纳的讲稿，检查来源；保留同一布置的离线稿、只读和失败回退流程。真实价格、模型质量、实际 Windows 凭据和 Windows 网络缺失不能用云端结果代替。
- 当前是按批逐页、人在回路的可用入口，不是整套教案自动编排。跨批自动续跑与缓存、章节/测验/板书完整提案、已发网络请求的主动中止，均未由本候选实现。撤销未发预览或忽略过期返回，不等于撤回已发数据。
