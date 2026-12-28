# FIX-05　逐句替读归属与旧稿复核

R04 / S08，2026-12-27。实际派发配置 gpt-6.2-astra / medium（由调度端确认，未独立核验后台模型权重）。Windows DESKTOP-05MULHI 独立副本；未运行本地 Codex 或语音模型。读本卡、S08、执行约定和验收规范；未动主仓、台账、索引、提交、远程或受保护模型。

基线 HEAD `d87085cd395235f4e487dfd0e42bc94093b3a2b1` + FIX-01～04；进卡 tracked 差异（含台账）`.local/fix05/baseline.patch` SHA-256 7501df39e99ff60a91b708a2e97b6db3bb8169e9a7164e2ffc9c9d16b5b5b723. 源码与测试 9 个文件的前后摘要及截图摘要：`.local/fix05/manifest.json` SHA-256 6d84667c99e46da2f0979f518d0c04c6b1aaf503f8687801d9323ef2a0709eff。前摘要按 Git LF 内容，唯一共享改动文件 ipc/client.ts 的前内容来自 FIX-04 after-app 副本。结束源码身份 a3d89d7094eaf23bec16f9cd177abd57e1987166f1d5a27275d00d0152cef7b4（497 项）；依赖锁与候选工具版本见 identity.log。Cargo 1.97.0、Node v24.14.1、pnpm 9.15.9、Vitest 2.1.9。

**实现与影响。** 原生 planner 给出带方案版本的 source_key：源行与拆段表的 SHA-256、原文语段；重复项另绑原稿版本与组内出现次序。u 编号只供显示。保存仍使用 SQLite 单事务和先前序列号，未升级 schema；旧序号绝不自动认领。插入重复行使归属不确定时，人工内容留在待核对；在界面显式选无冲突的目标句重新归属，或两次点击后移除。原文/词表编辑不再清空整表。实际分段与合成使用同一原生解析；旧序号/不唯一/改段未复核不能生成。分段定位和输入框以同一份规划显示。人工已核听状态另外要求原稿键、原文、送读、PCM 摘要及帧数均相等，并沿用同讲师修订、同授权、上次有效暂存令牌边界。

| 同一输入 / 操作 | 改前实际 | 改后复验及层级 |
|---|---|---|
| MCP + 112 个甲 + 操作完成。换行“本次检查已结束。”；给原 u0002 设“本次检察已结束。”，再加 MCP => M-C-P | 原生 u0002“成。”串读成人工整句，u0003 读默认原文。正确行为断言失败，101。 | 原生 SQLite 先保存、更新词表、关闭重开 seq=2；u0001 展开 MCP，u0002“成。”→“成。”；u0003“本次检查已结束。”→“本次检察已结束。”。原生预览和实际合成入口规划送读一致，不是 WAV 成品。 |
| 首“甲段。”、中“中段。”、尾“尾段。”；首/尾设“首读。”和“末读。”，中→乙、保存重开 | 原 Pinia 存在序号的真实存量格式，改中后写回 {}，首尾消失；正确行为断言失败，1。 | 同一旧格式保存重开保留两条人工内容，不猜对应关系。用新键的同案例经 SQLite 提交重开 seq=4：u0001 首读。、u0002 乙段。、u0003 末读。。 |
| 插入、删除、编辑、恢复原稿、重复行、拆开、合并 | 原生只认 u 序号；编辑文本触发全清 | 唯一未变源句可移动；无法匹配完整保留，严格 planner 拒绝；精确恢复非歧义版本才恢复送读。重复句可在当前稿人工区分；前一行词表拆段不会串到另一重复句。重复产生后仅剩一条，前端仍保留待复核记录。 |
| 旧 u0002 草稿、完成重规划、人工重新指定第三句 | Edge + 受控 IPC 显示错误句的替读，第三句无替读 | 同页同稿先显示待核对、禁生成；明确选 u0003 后写回新键，u0002 替读为空、焦点可到 reading-u0003。 |
| 仅修第三句读法、缓存和核听 | 原缓存有单元/作用域边界 | Windows DPAPI 合成夹具：两段符合条件的缓存成功验证，修改的第三段不恢复；缺标记、错误授权/摘要不认可。签收迁移另以原生原句键+实际读法+相同 PCM 验证：同音轨的编号改变本身不阻断，键不同即阻断。草稿、预览或缓存命中均不等于新核听。 |

**日志和读回的退出码。** 路径均相对 `.local/fix05/`。命令及原始退出码分别保留在同名 .cmd 和 .exit；.log 为同时归集 stdout/stderr 的完整原始字节，非转抄输出。

| 实际执行命令 | 日志 / SHA-256 | 退出 | 结果 |
|---|---|---:|---|
| `cargo test --locked --offline -j1 -p studio-engine --test reading_ownership -- --nocapture` | red-native.log · `cdd7c59c58406bab837a877c7334a23c7bd2eb9b5289c64026cdb27dedad668d` | 101 | 1 执行，1 失败 |
| `pnpm.cmd --filter @studio/desktop exec vitest run src/__tests__/voiceDraft.test.ts` | red-front.log · `fdc92556bdf1b13933e439268d9803f957fa24791e98f5b4ef53d91646d3459e` | 1 | 7 执行，6 成功 / 1 失败 |
| `cargo test --locked --offline -j1 -p studio-engine --test reading_ownership -- --nocapture` | enginefinal.log · `49a996cfa3daedd4ec666d4a2b7a6a736280f23354937517dc23553abd6a36ea` | 0 | 3/3，0 略过 |
| `cargo test --locked --offline -j1 -p studio-desktop --lib s08_gate_tests -- --nocapture` | nativefinal.log · `7f668d0e3d9cce7b9a3f6251496ae95d9c52e12d62de1e842bc9a680f527d00a` | 0 | 3/3，28 过滤；真实 SQLite 和原生 planner |
| `pnpm.cmd --filter @studio/desktop exec vitest run src/__tests__/voiceDraft.test.ts src/__tests__/voiceDraftFlow.test.ts src/__tests__/audio-pipeline.test.ts src/__tests__/s08-queue.test.ts` | front2.log · `ddfa2121f57ca81f3a97c781b346f9be4cf726a029bfa7c7fbbe39b38d2eedbe` | 0 | 24/24，四个要求套件，0 略过 |
| `cargo test --locked --offline -j1 -p studio-engine --lib s08_plan_tests` | plan.log · `31a39ae66b9f79d51bfbe2273f73544a24b6fdee8aee1ff9734e14bf03136538` | 0 | 2/2，23 过滤 |
| `cargo test --locked --offline -j1 -p studio-engine --lib delivery_retry::` | reuse.log · `dc9d818ba060234b96abf23d2c4d883d15c812cc2e2e216d4054c0fecd9cdecd` | 0 | 4/4，21 过滤 |
| `cargo test --locked --offline -j1 -p studio-store --lib voice_draft::` | store.log · `de261098a1f57433ca8955967a7e330f6d800d69551e868e9c4d1347281c22fe` | 0 | 1/1，5 过滤 |
| `pnpm.cmd --filter @studio/desktop typecheck` | type2.log · `fd3ca28d665697161b98dab19aa17de35e8c4f18e982959be3c55c1d1cad988c` | 0 | 类型检查，无错误 |
| `python -X utf8 .local/fix05/brow.py before` | browser.log · `d964e842bfd2d8631a127912f7739e4a43bed87ccb845f83fa2b506e887b77a0` | 0 | 观察同输入改前真实 UI；非正确性绿灯 |
| `python -X utf8 .local/fix05/brow.py after` | browser2.log · `eacb21ad68d5090169095432685fca1b51d54950cbaa3c79e926abd820a7428e` | 0 | 真实 Edge 渲染/点击；受控 IPC |
| `git diff --check` | diff.log · `836b8fed29c6a1dcdd8c59082ad2132595a7a0e0b888531bdc38f9541db4e550` | 0 | 累积 diff 无空白错误 |
| `python -I -B scripts/candidate_identity.py source` | identity.log · `0558cec9db362fa017823fa6e8eec51d0b7626555e7682552daf884b05c607ba` | 0 | 497 项源码候选摘要 |

**截图**：Edge 159.0.4402.78，1440×900、DPR=1、默认缩放；标题“FIX-05 虚构讲稿 · 独立配音”；before.png / after.png 为同一虚构旧稿、同页“查看实际分段与替读”，rebound.png 为人工选择后的焦点。仅受控 IPC，没有假冒原生 WebView2、讲师、实际模型或成品。

**保守边界 / 交接。** 整条源行改动或重新切分时，该行既有绑定可能全部待核对；其他不受影响的独立源行保留。受保护的失败重试音频缓存仍绑定整篇原稿和词表版本，改变正文或词表会保守重建，未放宽成可跨稿搬运的缓存；本卡没有证明高成本音频在所有重新切段场景都能复用。真实 F2、实际 WAV/MP3、试听设备、真人核听/导出与整体验收留 FIX-13。出现待核对，请先在实际分段中逐句重绑，不必清稿。回退仅回本卡差异，保留此前各卡和完整 SQLite；旧版不理解 r1/hold 键，降级前备份，禁止用旧程序自动覆盖新草稿。未新增外部服务、未变更授权或质量阈值。


## 第2轮：FIX-08/FIX-09 的并发总回归中出现的独立配音额外保存（2026-12-27）

HEAD 仍为 d87085cd395235f4e487dfd0e42bc94093b3a2b1，基于 FIX-01～11 及 FIX-09 二轮累积状态进行。原第1轮产品修复及验收结论不被替代；本轮补充并替代此前将两个默认并发失败仅归为未定因的记录。只修改测试夹具 `desktop/src/__tests__/audio-pipeline.test.ts`，前/后物理 SHA-256 分别为 `4aa95cc31cc0ad34fae38b4e7ee9b09a06c58563b1b995db525020e4c15fe43c` / `cdef55a03fb581aca5b6e61f7b6e0ee9aa54179cbfe5d36006f2a12bac8c8893`，进卡累积 tracked 差异 `.local/fix05-return/baseline.patch` SHA-256 `6f4e4b07e8223f5e065cde52266d0a606650348a3e36867aa7420f179a89158d`。无产品、授权、原句归属、保存策略、其他卡或台账修改；未暂存提交推送。

历史证据：

- `.local/fix08/front.log` SHA-256 `8028162c5a8060c0f08367af7f18560048977aed58f6bab784a33b70f566de8d`
- `.local/fix09-return/full-front.log` SHA-256 `304668b43625662987db68591f8d9193e14ac0d9d5377d1548efd034b717f11d`

两个均在 sends the original unabridged text… 的原执行顺序断言收到 save→stage→save，而非两条。单文件通过和串行通过均未解决。

**定因（原样产品 store，无产品修改）**：同一 audio-pipeline 文件先前 parametrized 测例真正更改人工替读“乙段替读。”，该同步 watcher 启动 300ms 防抖；随后裸挂载的 AudioOnlyView 被直接卸载，没有真实 App 的 canLeaveProject，Pinia 被新建替换，IPC mock 被清空重用。卸载视图不会结束 App 级单例草稿保存；即使处置旧 Pinia，已经调度的 JS timeout 仍可运行。定向新回归先真实操作同一旧视图及替读输入，再切换新 Pinia/长稿（包含原测试的 Unicode、空格、500 次段落、词表），精确推进 300ms 虚拟防抖，不采用 sleep。原 red 观测：退出时 dirty=true、待执行计时器2；下个夹具 save→stage 后收到上一稿 seq=1、script=“甲段。\n乙段。”、readings={"test-key:乙段。":"乙段替读。"}；当期稿实际 seq=0、完整长稿、词表正确。新模拟后端序列恰好匹配，若误放在同一个真实持久化库而没有隔离则可能混淆草稿；历史真实 App 同进程却没有夹具重置/换 mock 的路径。此次受控重现证明该跨测试机制足以产生同一额外写，而非声称事后知道历史日志未记录的请求正文。

**修复**：仅测试退出 helper，按 App.vue canLeaveProject 的原规则等待该旧 store.flush() 并断言 dirty=false，之后 unmount；旧 mock 用真实递增序列，旧稿最后替读确实写入，不丢最后编辑。afterEach disposePinia 后才结束测试，下一例才启用新 IPC。保留原长稿测试的严格两条请求及完整 payload 断言；新增回归同样严格校验新稿只有 save→stage 且旧稿最后提交完整替读。改后 trace：旧稿在 first fixture 内 seq=1 保存替读、dirty=false、计时器0；新稿仅自己的 seq=0 保存；推进同一 300ms 无额外保存。此前 voiceDraft 的慢 ACK 并发 coalescing、错误重试、显式弃稿、原句复核及 voiceDraftFlow 的真实 App 离开/原生关闭拦阻均原样运行。本轮并不将真实用户跨窗口、真实磁盘、语音质量或授权行为推断为端到端通过。

| 实际命令/记录 | 日志 SHA-256 | 退出、结果 |
|---|---|---|
| `pnpm.cmd --filter @studio/desktop exec vitest run src/__tests__/audio-pipeline.test.ts -t "settles the previous"` | `.local/fix05-return/red.log` · `8fa486f2b03184de1ac94c392b34a1536cedcc6640ab9ced0d246c8105dce9f6` | 1，1 失败，12 过滤；旧稿污染重现 |
| `pnpm.cmd --filter @studio/desktop exec vitest run src/__tests__/audio-pipeline.test.ts src/__tests__/voiceDraft.test.ts src/__tests__/voiceDraftFlow.test.ts src/__tests__/s08-queue.test.ts` | `.local/fix05-return/directed.log` · `d5097e32e468a5cd6c2bc24a76ce77b08177440d48cc7cd89d47d306b84d069c` | 0，25/25，4 文件 |
| `pnpm.cmd --filter @studio/desktop exec vitest run` | `.local/fix05-return/concurrent.log` · `fbe9d64fd1aea9a0d42ed1d93a9c3a87d042a62cbeabc8023ed77c3851b2bb6c` | 0，243 通过、1 明确未跑（S07 外部夹具），32 文件通过、1 跳过，原默认并发 |
| `pnpm.cmd --filter @studio/desktop typecheck` | `.local/fix05-return/type.log` · `814b95a059b0f8ba735e526594f1edec297396741116ecd6d93e4229a274a9e8` | 2，首次类型检查仅新测试局部变量类型错误，已修复 |
| `pnpm.cmd --filter @studio/desktop typecheck` | `.local/fix05-return/type-final.log` · `fd3ca28d665697161b98dab19aa17de35e8c4f18e982959be3c55c1d1cad988c` | 0，最终类型检查无错 |

全并发义务已跑，未通过串行、重复轮询或增大等待时间规避；在全并发后只修正新测试局部变量的 TS 静态类型（具体 mount 变量别名，执行行为不变），最终 vue-tsc exit 0；git diff --check exit 0，索引空。S07 外部夹具留总验收；实际 F2 同前交 FIX-13。不将替读文本的受控 IPC 模拟当实际出声证据。
