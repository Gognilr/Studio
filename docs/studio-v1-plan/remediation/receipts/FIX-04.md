# FIX-04　任务失联、原任务取消与关闭保护

R08 / S06。2026-12-27，Windows DESKTOP-05MULHI，隔离副本 HEAD `d87085cd395235f4e487dfd0e42bc94093b3a2b1`。执行模型与强度由总调度记录。结论：本卡的断联保护与原生写库风险在下列实测层级通过；不是安装版、真实声音或现场验收。未暂存、提交、发布。

改前受控树沿用 FIX-03 累计差异 `94e3d9eefc7de2fb2e06c4f03404be6f6c841db9422f9f8ce303ecd1d39304e0`；另在本卡开工记录 tracked 差异（含总调度的状态更新）`.local/fix04/baseline.patch`，SHA-256 `1ace56606e4f3a4cc5b7a980ee05f3af83fe0b7555912a511fb7f666fa029493`。本卡 12 个源码/测试文件和截图前后摘要：`.local/fix04/manifest.json`，SHA-256 `9af4c00fbdc164afbb640de49edfc3a7a38a2f524885ce1a75c94df6146abb75`；除两个共享文件（客户端 IPC 及 resume 测试）和协调者维护的 STATUS 外，前卡改动逐个比对未变；共享文件在前卡基础上增量添加，不还原既有成果。

| 同一输入 / 场景 | 改前与改后 | 证据层级 |
|---|---|---|
| j-1，先 running#1，随后事件查询抛错两次 | 改前第一次断连即解除关窗保护。改后标“任务待重连”，保留 ID、#1、原始计数，不显示百分比或当前 ETA；可取消或重查，不能再次开工。无新事件恢复先前 running，取消确认前不解锁；cancelled#2 后解除。全程仅 1 次 job_start。 | 真实 Edge 点击正常制作台；仅 IPC 为虚构替身 |
| 换讲师或改稿，随后旧 succeeded 晚到；启动回执晚于改稿 | 旧版 reset 丢 ID；新版本保留原项目/修订/草稿与任务号，取消走原锁，材料改变后仅重新读原任务状态。不跑旧机检、不继承签收；确认旧终态才解除。校验初始快照前缀，查不到事件不自行合成。 | Pinia + Vue，受控 IPC |
| 暂停、恢复、取消未获确认与项目重开 | 暂停和恢复的控制回执不代替事件；拒绝取消不更新完成数或解除保护。重开恢复 j-1 后，断联时实际点击品牌返回、底部上一步，另触发原生关闭回调与 beforeunload；仍在当前项目，未打开第二项目。核验终态后可进入库。 | 挂载 App / 制作台；Tauri 窗口回调替身，不是 OS Alt+F4 |
| 虚构 SQLite 库只对真实 jobs 终态 UPDATE 注入失败；同时请求第二次启动 | 改前保持 running#2，重复请求取得同一个 ID 且无新 claim；与原线程相同的一次写函数返回 SQLite 1811，原调用随后移除登记。改后原登记不释放，终态写失败信号为真；撤除故障后无需重新渲染，只补存原 cancelled#3 一次。同课不同稿也不可重领；旧输入只可读状态，不能作为当前媒体凭据。 | Rust/真实 SQLite 临时文件、真实事务；单独线程验证暂停安全边界、取消唤醒和登记匹配 |

原生改前以语义不变的提取函数承载原来的单次 record_event；没有移除原保护、改写媒体或人为制造第二个 worker。发现的是**无活跃工作却会回传旧 running 记录**，不是已重复渲染。改后按 250ms 起退避、最长 5s 的间隔重试同一终态；磁盘一直不可写则不声称已成功、已取消或已恢复。故障凭证：改前 eb813935-f65d-4a02-bafd-ed400b2a1d38；最终改后 728c57c6-803c-4c17-bbbf-160f4bb82bb2。重启隔离 SQLite、孤儿失败终态和幂等恢复亦由本次 jobs 测试重新执行。

| 完整命令（工作树根） | 原始日志 SHA-256（目录 .local/fix04） | 读回退出码 | 实测 |
|---|---|---:|---|
| `pnpm.cmd --dir .local/fix04/before-app exec vitest run src/__tests__/job-ownership.test.ts` | `ui-before.log` · `84687d4191225b1a3f46c3a144fd4a9d4ba6a47a5350a79118a267578e879960` | 1 | 5 执行，5 失败，0 跳过 |
| `pnpm.cmd --filter @studio/desktop exec vitest run src/__tests__/job-ownership.test.ts src/__tests__/production-receipts.test.ts src/__tests__/resume.test.ts src/__tests__/s06-metrics.test.ts src/__tests__/native-sample.test.ts src/__tests__/voiceDraftFlow.test.ts` | `ui-after.log` · `44c49a8cf3dc0faf4dcb4329b4dfbea25a7c5795cb815c9807334dfa675d6dff` | 0 | 53 执行，0 失败，0 跳过 |
| `cargo test --offline --locked -j1 -p studio-jobs --test ipc_jobs terminal_write_failure -- --nocapture` | `native-before.log` · `4ae7e113dc8fd3ad422f7366a9d7cc0aa290ed24ebbed363bf8baee81c2cb988` | 101 | 1 执行，1 失败，6 过滤 |
| `cargo test --locked --offline -j1 -p studio-jobs -- --nocapture` | `jobs-final.log` · `517f5b8b3b10e0da7389114d186bbd51a6348aefa80905868c38c70ae64e1de4` | 0 | 8 执行，0 失败，0 忽略；lib/doc 各 0 |
| `cargo test --locked --offline -j1 -p studio-desktop --lib render_worker::` | `worker-final.log` · `d599e5b1be3252a64a749efe9d0470fe60034687677773e5a6952523864b9223` | 0 | 2 执行，0 失败，0 忽略，28 过滤 |
| `cargo test --locked --offline -j1 -p studio-desktop --lib delivery::tests::` | `native-delivery.log` · `467d96952b3a85bb8f9d14019ed0b6e29757fc4f72dc1be5d1aeb081ff92f978` | 0 | 2 执行，0 失败，0 忽略，28 过滤 |
| `py -3 -X utf8 .local/fix04/edge.py before` | `edge-red.log` · `f01088e8ae7461e0754140bd288fdddadc85555b499eb6eee5e6c8ea20c9eb1f` | 1 | 1 组，旧保护断言失败 |
| `py -3 -X utf8 .local/fix04/edge.py after` | `edge-accepted.log` · `e66719ab76cfb5ef0f765c01c086cc2ac5f989a5d78da3e2bb7ec9f8e36c3472` | 0 | 同输入 1 组通过 |
| `pnpm.cmd --filter @studio/desktop typecheck` | `type-accepted.log` · `fd3ca28d665697161b98dab19aa17de35e8c4f18e982959be3c55c1d1cad988c` | 0 | vue-tsc 无错误 |
| `git diff --check` | `diff.log` · `368df1592678660ceca9225ada47af47e42625d3465e3f852a366ee6b5d541ed` | 0 | 无空白错误 |

Edge 159.0.4402.78，页面标题“FIX-04 虚构任务 · 制作台”，1280×720、DPR 1，生产视图正常按钮，按中文名称点击：开始全课制作→重新核取任务事件→取消后续制作。改前/改后同态截图 before-outage.png / after-outage.png，终态 after-cancelled.png。模拟 IPC、无模型、不使用用户文件。记录旧断言失败与修正夹具的中间日志均保留；最初夹具因测试初始化讲师触发草稿自动保存，不能作为断联证据，以上 ui-before、edge-red 才是定稿同输入改前对照。此处没有将星号过滤或空测试计为通过。

**未验 / 续接**：未运行真实原生 WebView2 窗口点击、系统强制关机或杀进程、完整合成、安装、长期硬盘不可写、三档系统 DPI、读屏和人工核听；未验证首次启动请求在原生端是否送达且始终没有返回任务号的全链路断连。队列有原生同课单任务保护，这不是该异常的端到端验证。现场如需确认，使用无个人资料的隔离装机、同一受控任务，分别触发标题栏与 Alt+F4，先恢复磁盘写权限再核对同一 ID 的持久终态。无 DB 迁移，不回滚成片、讲稿、撤权或签收记录；按本卡差异回退时保留 FIX-01～03。只交本卡，后续由总调度处理。
