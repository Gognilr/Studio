# FIX-03｜撤回旧片回放许可：内嵌播放器同步停止

R07，关联 S05/S08。结论：受控 Windows 原生授权层、前端状态层和真实 Edge 媒体层通过。未验证原生 WebView2 完整交互或现场使用，不代签。执行配置由总调度记录；本回执不自行声明未核实的模型等级。隔离工作副本，HEAD `d87085cd395235f4e487dfd0e42bc94093b3a2b1`；FIX-01/02 的前置补丁 SHA-256 `53bc9622a5ebe3051c5fec3101c03b0ed4e07671747ee013a55bb87d56f49cff`。未提交、未发布。

**改动与兼容性。** 保存或恢复样片时，Rust 将本轮已核对的输入中的讲师、修订、用途随回执返回；恢复旧清单时不采用清单里的授权数据，重新核对现存样片来源，无需迁移授权库。新的播放回执缺字段、未知用途或已撤权则拒绝。声音中心按该绑定先同步停止本会话内的样片、取消在途加载和清除 URL，再请求本机持久撤回；记录失败可重试且不复播。未从历史许可恢复合成、导出等权利。其他讲师/修订不因该条撤回而直接失权；如果用户主动切换当前讲师，原编辑版本的样片仍按既有规则失效。修复文件、最终摘要及本机证据索引：`.local/fix03/manifest.json` · `86a82e16a88ecc1c4a2c85d113c392f9b144cd942282e582275fb8a724efb8a4`。

| 相同输入/邻近场景 | 预期和观察 | 层级 |
|---|---|---|
| 8 秒无声虚构 MP4；无当前讲师；播放后打开声音中心，点击“撤回旧片回放许可”，关闭声音中心 | 改前 0.5758→1.4429 秒，URL 创建/释放 1/0，失败。改后 0→0 秒，约 862ms 内无前进；原 video 已 pause、去 src 并卸载；创建/释放 1/1，释放先于撤回 IPC 约 0.10ms。 | Edge 159.0.4402.78，真实解码、真实媒体时钟；原生 IPC 为内存虚构账号替身。并非 WebView2 |
| 先暂停/加载期间撤回 | 暂停态 0→0，URL 1/1。加载中撤回后才交付已发请求的响应，URL 0/0；未挂载 video。四组撤回后均无新媒体读请求。 | Edge 同上 |
| 首次持久撤回报告失败→重试 | 失败先停播；点明确的重试按钮后收到成功回执；媒体没有复活；创建/释放 1/1。未选择讲师，没有新增合成资格。 | Edge 同上 |
| 已选 B、媒体绑定 A；同 ID 的另一修订；空绑定/未知用途、合法仅回放、过期/不同项目/异步回执 | 精确匹配 A 的旧片失效，其他授权和另一修订保留；选择变化会清除旧媒体；既有合法仅回放不能开新样片、制作或签署交付。 | Pinia/Vitest，IPC 模拟，31/31（5 文件） |
| 回放授权先允许，再撤回并重新打开本地资料库 | Windows 对真实临时授权记录执行记忆、读回、到期、撤回、持久写失败和重试；销毁并重建应用状态、重开库后旧修订仍拒绝，撤回标记仍在。 | Rust 原生 3/3（其余 26 项被筛除）；非安装版 EXE 进程级重启 |

| 命令 | 本机原始日志与 SHA-256 | 退出码 |
|---|---|---:|
| `py -3 -X utf8 .local/fix03/edge.py before` | `.local/fix03/edge-before-final.log` · `b02960b39f8a61ab75783f4f59c6ebf0752da6a7f62f7152c146b92665c81f0b` | 1 |
| `py -3 -X utf8 .local/fix03/edge.py after` | `.local/fix03/accept-edge.log` · `b82351f4d4531b3ed8d04338961f1361ea5c4d77f273e621f775208224fa3788` | 0 |
| `pnpm --dir .local/fix03/before-app exec vitest run src/__tests__/native-sample.test.ts` | `.local/fix03/exact-before.log` · `eb3608e1a74d8d99d8a04be326bf970f43aae490bf23bcea3b40c4a38ca2c7cf` | 1 |
| `pnpm --filter @studio/desktop exec vitest run src/__tests__/native-sample.test.ts src/__tests__/sample-stream.test.ts src/__tests__/speaker-rights-s05.test.ts src/__tests__/s08-queue.test.ts src/__tests__/audio-pipeline.test.ts` | `.local/fix03/accept-unit.log` · `ee95d5e888ef7653a0fda7d959d37e64347857cbaa7f629c6c5cb5d8a6b6f62f` | 0 |
| `cargo test --offline --locked -j1 -p studio-desktop --lib native_checkpoint::tests::` | `.local/fix03/native-final.log` · `b169e9384ec71bfe64d588ecdcab97f55740321b31ef1e1c7cf73606f3d3a507` | 0 |
| `pnpm --filter @studio/desktop typecheck` | `.local/fix03/accept-type.log` · `54a57627efd86b3a64ec47927e5109d2837b3f0e820459f3775ce36b1a04b9ec` | 0 |
| `git diff --check` | `.local/fix03/diff-check.log` · `337bb8297213bbfdf724ec764c153565499b932041980ecc5440a7e522bc162a` | 0 |

截图：`.local/fix03/{before,after}-playing-{before,after}.png`，受控页标题 FIX-03 controlled player，1280×800，DPR 1；按钮通过真实中文按钮定位，关闭后采样。均为自制无声测试媒体，没有上传语音、模型或真实课程。原始失败是正确行为断言未通过，不是“预期失败所以算绿”；最初夹具遗漏保存态的两条失败单独保留在 `before.log`，不作原始缺陷证据。表内 `exact-before` 才是修正夹具后的 8 通过、1 失败。没有将原生授权测试冒充浏览器联调，也没有将“没有发出新读请求”冒充端到端原生拒读实测。

**未验证及回退。** 未实测原生 WebView2 整机进程与 Rust 直通播放、独立系统播放器、真实个人声音/课件、安装或人工现场。系统外部已打开播放器不属于此次内嵌播放器能力。独立现场验收仍需受权操作人。源码按本卡文件差异单独撤销，须保留 FIX-01/02 差异；不要删除或回滚撤回台账，不要退回旧的放行行为来恢复播放。验证失败应确认可写用户目录后重新撤回。
