# FIX-06 原稿、读法和转写三方核对｜PASS（本卡工程范围）

- R05/R06；对应 S02/S04/S06/S08。调度指派配置 gpt-6.2-astra / medium，无本机 Codex CLI 或本机推理，不把标签当独立模型证明。Windows 独立工作树 HEAD `d87085cd395235f4e487dfd0e42bc94093b3a2b1`，未提交、暂存、拉取或发布；前卡累积改动保留，未动 STATUS。接卡前 diff SHA-256 `975c28530cccccaa84ddd7cf93000f7a97d502c372aa57a488df24029828f374`；终态 500 文件产品源指纹 `08a7443aeacdea3e692c1d9b9420b0af63087ffa5d32196298872d952d261a39`。
- 核对了本卡、总说明、验收、回执模板、原任务、规则、当前编辑器、原生规划和正式/恢复链路。只用虚构句、合成 PCM 和非音频占位字节。没有载入或复制讲师音色、个人课件、声学模型；只读历史隔离包的解释器、DLL、pypinyin 共 82 项与清单逐一匹配，pypinyin 0.55.0。没有 ASR 推理或人工听写。
- 改动：编辑与重新勾选用同一行原稿绑定实际读音；原生在分段和词表处理后核数量、顺序、复合单位、前缀、符号、标识符以及否定所在分句，受保护术语/关键短语按次数保真。数字等价只在能证明的单数字页码、等待/等候分钟上下文采用。普通未改稿不应因引擎自动拼读而被自身拦下；不能确定的数字、代码和带前导零的编号不泛化。不能由此推论任意自然语言同义或所有行业单位均已识别。
- JS/Rust 共同使用 reading-policy.json，Rust 直接引用锁文件已经存在的 regex（未换版本、无新增下载），Python 对两项核心模式做逐字对照。Python 送读前核原稿与读法，转写返回后再核三方；比较层保留原始分数、原始转写及明确差异，机器高相似率不覆盖错义；独立进程回执 Guard 重新绑定原始计划、录音哈希、来源并重算比较结果。Rust 正式入口独立核当前策略和可用通过态的三方事实，恢复/受管缓存更新域与受信摘要；旧 v2、更早无策略回执均不得复用。明确人工复听现有狭窄条件未扩大。
- 可信脚本只改 app/speech_engine.py、skill/training-voice-producer/scripts/receipt_guard.py。对 HEAD 所列条目验证旧摘要和字节数，仅替换各清单对应一行中的两个值，更新固定摘要；脚本最终 SHA-256 分别为 `56e86a6f3a727690588ace78ced12fafa2d0f9283a07f50565a3037a16dd3156`、`76caee37b64dd8f251108b68b4228c638a435972f6e9bd1e08fe6364e1d00f2f`。Python/Rust/PowerShell 固定摘要核对通过，复制这两个非音频脚本做同长度单比特替换均拒绝。未改原仓运行时、未重签任意目录。整包 27,363 文件和实际候选出片留 FIX-13。
- 回退应按文件/差异还原本卡策略、关联固定值与测试为一个整体，并保留前卡变更；不要把新旧证据串接，不通过回退恢复旧资格。

|来源与首错|改前正确行为断言|同输入修复后|
|---|---|---|
|R05 十组，含规定长前缀与原稿≠读法=识别|原始 17 对照先过；首错负六度被放行（分数 1，空 flags）。完整十组基线 1–9 错放，10 已拒，9/10 红。|原 17 加 10 共 27/27；每组均独立回执核对、反转需复听标志拒绝、两版旧缓存拒绝。R05-08、09 即使识别与错读完全一致仍拒绝。门禁枚举 27 个原名，重复行顶替原对照被拒。|
|R06 编辑/按钮与原生|既有编辑器 10→100 已拒，10→一百、10→秒、否定对象互换仍可核过；合法第一页错拒。原生首例 10→100 错放。早期前端 43 个断言 14 失败。|5 组在实际 Vue 组件的 Edge 输入+点击、store 和原生规划给出预期，合法第一页可恢复已核；受影响段仍可保存。另测单数字重复、分行、引号、无数字、符号、复合单位；最终前端专测 47/47。|
|相邻 FIX-05 重复句归属|原先正例给无数词原文新增“只读第二处。”，新语义正确拒绝导致旧归属正例失败。|经调度确认，保持相同位置、重复数、分段与前后归属断言；用无序数的虚构读法验证归属，旧字串原封保留作拒绝负例。相邻三项全过。|
|扩大核对后的防误挡|“共6分钟、需8分钟、等待0分钟、第0页”触发旧自动变读自拒；复合量纲差异在初版未识别。|未经许可的上下文不再自动改读，保留原字；等候6分钟可等价。速度 m/s→m/h、马力→海里两组保留为跨语言夹具。|
|最终门禁|全前端曾有 1 项旧提示子串断言失败；保留断言并改进提示。首次额外 UI 重跑解释器缺 playwright。|前端 201 过/1 条 F1b 环境夹具未运行；typecheck 及 Web 构建退出 0。Rust 媒体+引擎 56 过、11 项原标 ignored，含独立归属、正式核对与缓存；Python 清单 4/4。显式可用浏览器解释器复跑 5/5。|

**证据界限**：Edge 159.0.4402.78 无头真实浏览器，1440×900/100%，只挂载真实 CueEditor 并使用虚构课程；没有伪称 WebView2 完整原生 E2E。前后第 2/4/5 组同态截图在 `.local/fix06/`，点击核对后的焦点与是否已核见 UI 日志。独立原生规划与合成回执测试不是实音频听写。无真实引擎、人工签收、F1/F1b/F2 出片、真机 DPI、生产账户或发布验收；FIX-13 须用同一候选及适当授权材料另验。

## 完整命令、执行次数和证据

工作目录为独立工作树根。每行一次真实进程启动。绝对解释器路径仅在命令列匿名化为 <已核验的 Python>（隔离运行包、真实 pypinyin）或 <宿主测试 Python>（并行检查显式使用的宿主解释器）；其他所有参数、命令名、结果和日志摘要不变，原始命令见同名 .cmd。证据目录 `.local/fix06/`；同名 .cmd 记录完整实参，.log 为原始输出，.exit 为 subprocess 完成后立即写入、读回的退出码。多次尝试均保留，非零未被改写为绿灯（media-final 是第一次默认发音修正脚本语法错误导致仍红，media-final2 纠正；前述两个阶段的绿灯不代替最终实际运行）。无测试数的构建、检查和受控故障注入不要按测试通过数累计。

|证据名|完整命令|退出码|log SHA-256|
|---|---|---:|---|
|adjacent-final|`cargo test --locked --offline -p studio-engine --test reading_ownership`|0|`88c2276d2f1647853d47eea7d517684a6baba1f8406c0b64847a49ef6a98dff5`|
|adjacent|`cargo test --locked --offline -p studio-engine --test reading_ownership`|101|`9250e01d8a23a571116128bfcac7db98c4c338b51cc09915ce24c7f45f76c1c1`|
|default-red|`cargo test --locked --offline -p studio-media default_pronunciation_never_creates_a_self_rejected_reading`|101|`d75d64288385accd04ade8a4f6a905c64a401a6f724f2a941f04ae26095ab337`|
|diff-check|`git diff --check`|0|`836b8fed29c6a1dcdd8c59082ad2132595a7a0e0b888531bdc38f9541db4e550`|
|diff-final|`git diff --check`|0|`836b8fed29c6a1dcdd8c59082ad2132595a7a0e0b888531bdc38f9541db4e550`|
|engine|`cargo test --offline --locked -p studio-engine --lib`|0|`3321b15af367550ff1f50a42f3a1cf71a5ae234e9432c2ce72be1b8c26c37245`|
|ext-green|`pnpm.cmd --filter @studio/desktop exec vitest run src/__tests__/courseText.test.ts`|0|`9d61aaf1612cb178cc7077b9e27845e784011399abfd21c56291b90ae3f0601c`|
|ext-red|`pnpm.cmd --filter @studio/desktop exec vitest run src/__tests__/courseText.test.ts`|1|`e202787160bd3a6727143c46fbc97b7a425acc90c4ef94531658f42731d95e7f`|
|front-final|`pnpm.cmd run test:unit`|0|`5a9d7f956a599b111d3ab5176b14522135549897b56eb80e9bc4532475076521`|
|front-full|`pnpm.cmd run test:unit`|1|`e1ab338f6651b53391285e588a4027ce2f04d76aca4fc79c7637bfa3b22429be`|
|gate-negative|`pwsh -NoProfile -File .local/fix06/gate-negative.ps1`|0|`e7eb9adf5587c2dfc9783a3e23469620425bc98ca72765f62a34679b2f9adb5d`|
|green-asr|`<已核验的 Python> -I -B -X utf8 scripts/tests/s02-asr.py`|0|`aa05f80926cf1696b0f3b9e67264c24202f674830d0efcb9d150715c0e00828c`|
|green-front|`pnpm.cmd --filter @studio/desktop exec vitest run src/__tests__/courseText.test.ts`|0|`29bd1bd4dc9f608023b37151a5cfe95eb5112519103ae3a4d6ecc84faa605db2`|
|identity-final|`python -I -B scripts/candidate_identity.py source`|0|`19e5e4a48c156e0444589efdb28e808ac0280cac43fa5ca4225a8e18a9e62e91`|
|identity|`<宿主测试 Python> -I -B scripts/candidate_identity.py source`|0|`b75e9e7eb8cdd56d95bec00046cd72ca7599c1446d0fc68a1d07dfda839e727a`|
|interpreter|`<已核验的 Python> -I -B -X utf8 .local/fix06/interpreter.py`|0|`d35c4a3801562a1668abef62f45b0717bec36694b74a026bdfca2961af1f85dd`|
|inventory-final|`<宿主测试 Python> -B -X utf8 -m unittest discover -s scripts/tests -p test_runtime_inventory.py`|0|`88350208ad2242127a1346eb88e0bce8fbae88c8e9c1c31473eb93f2f27da73b`|
|inventory|`python -B -X utf8 -m unittest discover -s scripts/tests -p test_runtime_inventory.py`|0|`07e029aaf0fd7769e2cf56d91e36759307d6a38e197c3915f0f2540aee2c5cd8`|
|lock|`cargo check --offline -p studio-media`|0|`d86cf6d5bb0ed5e9eae5a34647b2ea7648ec3c5bcfd905357a2cc1571ca978b5`|
|media-final|`cargo test --locked --offline -p studio-media`|101|`d7e6300378d994088d4aac54608a985490004ae7d0735957496ec8f10e73c448`|
|media-final2|`cargo test --locked --offline -p studio-media`|0|`8edeab6d4fe3599d2079c6d89d6ee694ba472f533d47ee9a5cc6588cf6bd51a9`|
|media|`cargo test --offline --locked -p studio-media`|0|`36e1e564268086171deb2320ab90438c4f7b266e64b8b1ead15f0bf9808805ed`|
|pin-substitution|`python -B -X utf8 -m unittest discover -s scripts/tests -p test_runtime_inventory.py`|0|`9849128a2e8548ebb77739a3a88972af0379a2cbc4b2316466b0ee0c36beaf51`|
|pins|`python -X utf8 .local/fix06/pins.py`|0|`ab8b43a17197c129e13cf1f2b2866578f319fe559e4b239b81b92c90b8c50f24`|
|policy-final|`pwsh -NoProfile -Command ". ./scripts/gate-common.ps1; Invoke-GateStep 'asr-comparison-policy' '<已核验的 Python>' @('-I','-B','-X','utf8','scripts/tests/s02-asr.py') -TestKind AsrPolicy"`|0|`c97476416b2721f48ecccd1f39662043019bd6491d88320a8242d6616359bbe1`|
|policy|`pwsh -NoProfile -Command ". ./scripts/gate-common.ps1; Invoke-GateStep 'asr-comparison-policy' '<已核验的 Python>' @('-I','-B','-X','utf8','scripts/tests/s02-asr.py') -TestKind AsrPolicy"`|0|`c97476416b2721f48ecccd1f39662043019bd6491d88320a8242d6616359bbe1`|
|red-asr|`<已核验的 Python> -I -B -X utf8 scripts/tests/s02-asr.py`|1|`5a7b438c328ba0587e06492f31fe9ae18ab80316bec92fefa362cf17475cc69e`|
|red-front|`pnpm.cmd --filter @studio/desktop exec vitest run src/__tests__/courseText.test.ts`|1|`552e42ff4dd3e7c57e9d6903267817cd9aecb71a44aa4366c4d0eba52e41a194`|
|red-native|`cargo test --offline --locked -p studio-media common_editor_and_native_text_fixture`|101|`7ac8b124b376b95ec3637f6cb0b21acb407676633cf2fdce68513206db642c73`|
|red-ten|`<已核验的 Python> -I -B -X utf8 .local/fix06/baseline-ten.py`|1|`81a37b3df934087e3555c01b557e68c0ecda78813a8bd24e25ff7551bfaf3460`|
|repin|`python -X utf8 .local/fix06/repin.py`|0|`22b7ae3dd4ae05e7fd6b9e6d1bf0799add7086d25481517efe986afe8d3cadd9`|
|rust-final|`cargo test --locked --offline -p studio-media -p studio-engine`|0|`99698c31620ae1383918187c23646717bbd19f70d11f36abfe5c57ef25dd0257`|
|type|`pnpm.cmd run typecheck`|0|`6e23412a70101c2fc6bffab9d11b4dd7bf1c19f64cbc7d32f1d940cb583cd76d`|
|ui-after|`python -X utf8 .local/fix06/ui.py after`|0|`dda0ecd2a359f20c19b0a6e18ea995c10ef46436219b8070342903d97aba302e`|
|ui-before|`python -X utf8 .local/fix06/ui.py before`|0|`8110e4b500e2a7bcb7b1ae8a233dad388019fe54a596cfe82257b33579a9a417`|
|ui-final|`<宿主测试 Python> -X utf8 .local/fix06/ui.py after`|1|`1d5155d56e798baf04243ebc8595a5a88d9cfa549450874e04652ef376bcf149`|
|ui-final2|`python -X utf8 .local/fix06/ui.py after`|0|`dda0ecd2a359f20c19b0a6e18ea995c10ef46436219b8070342903d97aba302e`|
|vitest-final|`pnpm.cmd run test:unit`|0|`376af36e25933be1c03cb2f0487d634ed69ff671a7e3f9a1646e36ac6e53ed76`|
|web-build|`pnpm.cmd run build`|0|`a014cb3b8ba70c15c39769634e8da25f1793203881283216c63ed303fb962f0a`|

截图（SHA-256）：
- after-2.png：`63d2b4a7216e462af579038d34253bf3d15c981ab55d469d2463aaf0432dec30`
- after-4.png：`d743c9db963436d8cb289c9c6e5303373e17f1d3c4f7bb1a973d7882d7447f11`
- after-5.png：`4b22e04cb68ba175fcd3f0aab0f45a7d385ca67790e43718caa443bccb2641ae`
- before-2.png：`b29e4f669c3ad480b209982dc3106a824454aa89200f280d31d648f1813efcd6`
- before-4.png：`1a659b4d413ee2104e0ddf79bc87cda5cf285596515a815a04ef062fdadcd276`
- before-5.png：`b8afc05f9c750aab388d0ae84f454944010079ab6e9ea921f5e69d74c59ccf6c`

## FIX-13 回退责任卡补充（课程及独立配音诊断补齐，实物复验转 FIX-13）

冻结 A 三份实测保持原样。仅使用授权虚构材料，不重跑三份重型课程，不使用模型、不触原运行时或污染现场。核对 FIX-13 所列 F2 u0003 原始 WAV SHA-256 \`d2a65cfa5245d6bad226d1aa27e87db9303b81230db3215b7c0e32f3ad566e91\` 相合；报告识别“頂斷保存結果”，此前用户只确认开头“丙段”，不是完整签收。F1b 对照“哪像陰仙河队”；F1 首题原失败音没有保存，不推断。

- 启动入口：launch.cmd 原 -I 漏 -B，修为 -I -B，仅更新 Windows 清单的 launch 记录（206→209字节）及两个清单可信值，不放宽目录、文件类型或忽略规则。新的 launch SHA-256 \`df63b3ede0bbb7318edd22a9bd83f3edc2f2b52fe803d577c2e19b8ce432cb07\`，清单 SHA-256 \`aa7320cfa8cee41370576e3a6319200dd5b1b946ffae76e25dd51e7c2ad6d282\`。复制已核过的 bundled Python/stdlib 到一次性隔离夹具（无私人语音或模型），执行旧/新实际 launch 命令与相同探测 app；旧入口 25 个新增 pyc 退出1，修后 sys.dont_write_bytecode=True、全文件集合及 SHA 不变、退出0。常规测试增加精确入口标志和实际 Python 导入无新增文件检查；全量27,363项新副本 selftest交13重复验证。
- 课程正式失败新建仅进程内单槽诊断，最多32MiB一条原 WAV，无持久化或普通候选、无可签收票据。只有既有完整 provenance 检查、正式 PCM 与信号检查、源句/授权仍匹配且原 reviewable 严格判定拒绝时才捕获。原特殊页夜人工复核条件不变；“diagnostic” 与“pending”分开。复听只读，删除只删除诊断对象，不能签署、解锁或复用；10分钟/授权到期/撤回取消槽，后端与前端检查现行版本/授权。现有访问路径由原 native IPC 源、项目、草稿、讲师绑定鉴权，回放后再检查授权。重新编辑保存后旧绑定无法访问，重新制作须完整机检。
- 原 native 合成 PCM 测试先调用原 capture 证明非允许疑音硬拒，再测试新仅诊断的同段 WAV 一致、无票据、不签收、不恢复、旧稿/撤权/删除/过期拒绝。原页夜人审测试仍执行。Vue 真实组件点击（模拟 IPC，非真实浏览器或完整原生GUI）加载、删除及无接受/续做按钮已测；没有宣称真实 F1b 音频已经通过新入口。本次 UI 测试未实际进行真人听写，F1/F1b 在13冻结B真实验收。独立配音 F2 也保留原机检失败 Err，新增明确只诊断的出参（调用私有，不是 VoiceOutput、PreparedAudio 或新的成功响应），经过现行 guard、当前 PCM 摘要和信号，捕获一条失败音。原生 Reviews 仅在调用 epoch、随机 UUID、本机草稿 seq、原句 source_key、实际读法和 Delivery grant 全同的情况下提供诊断读；重做、取消、改稿、离开、撤权、到期及更换调用清理；迟到调用不能复活已取消诊断，最多保留128个取消 token。只增加 ListenDiagnostic/DiscardDiagnostic 两个动作，既有 Listen/Heard/Publish 只接受正式成功暂存的 token。UI 点击显示三方原文、失败原音、删除和纠读重制入口，不显示接受/核听完成/导出；原 13 条音频工作台测试保留，其中原请求无假结果字段断言明确增加随机诊断 UUID，未删安全断言。实际 F2 新入口 UI 定向14/14；原生短合成 PCM guard 不接受旧策略、错源、改 SHA、信号失败或成功标记；source_key 对照涉及移动、改文、重复句及送读变化。真实 F2 的冻结 A 失败句及本人听辨不变，不重新生成长课。实音复听和纠读重制在冻结 B 由13实际验证。

### 补充日志索引（命令完整实参由同名 .cmd 溯源）

|项目|执行命令（宿主路径匿名）|出口|日志 SHA-256|
|---|---|---:|---|
|reopen-course-native|`cargo test --locked --offline -p studio-engine --lib voice_review::tests`|0|`b0227c9a8e262f42c138e084ac4b8e64a1e458e787d396b2eabca4ffb84b834e`|
|reopen-desktop-final|`cargo check --locked --offline -p studio-desktop`|0|`c064c6d808b227f2e860b7552e4ceb1a4176479e5d6d362e4ec30fce4714d8a5`|
|reopen-desktop-last|`cargo check --locked --offline -p studio-desktop`|0|`10b862e74eabd9a8a20f6127f230d53a43ff7a90c9480d7e6f5eb8856fd9b283`|
|reopen-engine-check|`cargo check --offline --locked -p studio-desktop`|101|`fca904db724f7fcaa5a493d30cc37ef3508a0e8f452328cc031c6c2dd7c8253e`|
|reopen-engine-final|`cargo check --offline --locked -p studio-desktop`|0|`304ee786a86fa24178327eeebdf9156c255d01e33530cf974e1057b8e583a7aa`|
|reopen-f2-native-binding|`cargo test --locked --offline -p studio-desktop --lib diagnostic_cannot_follow_moved_or_changed_reading`|0|`284671591499be3ded5ac6defb56581695355977468464dcb747d73a18293b4e`|
|reopen-f2-native-last|`cargo test --locked --offline -p studio-desktop --lib diagnostic_cannot_follow_moved_or_changed_reading`|0|`225c8527646fcb2bef4ef29644708e4ba4af997aeec34b9ec2cc837f0b1077d0`|
|reopen-f2-native|`cargo test --locked --offline -p studio-engine --lib standalone_failure_diagnostic_requires_current_guarded_pcm_never_success`|0|`fdb113c18c741c0922087ad49d99fa1ec41e5a718e7cfaa750100cf64affd8cf`|
|reopen-f2-type|`pnpm.cmd run typecheck`|0|`6e23412a70101c2fc6bffab9d11b4dd7bf1c19f64cbc7d32f1d940cb583cd76d`|
|reopen-f2-ui-final|`pnpm.cmd --filter @studio/desktop exec vitest run src/__tests__/audio-pipeline.test.ts`|1|`f94fac50730e090594f7495019da3ccb4b2f99458dd9129ef55d995742868e40`|
|reopen-f2-ui-last|`pnpm.cmd --filter @studio/desktop exec vitest run src/__tests__/audio-pipeline.test.ts`|0|`458bb67fb825c5b0f7c5f169a17dbacd0b2f03ae82721bec84d3a3930260ae4e`|
|reopen-f2-ui|`pnpm.cmd --filter @studio/desktop exec vitest run src/__tests__/audio-pipeline.test.ts`|1|`065241331347753cde66e9abe733aa4a014ff0f42ac87a195f88d84651ab846d`|
|reopen-identity|`python -I -B scripts/candidate_identity.py source`|0|`ed6cbc14af279329ba240feaad49944240d40305d5b2e4e787cadc4da8c258cd`|
|reopen-inventory|`python -B -X utf8 -m unittest discover -s scripts/tests -p test_runtime_inventory.py`|0|`1b3a60cfae3f70547c4a3d4507853d1ad3937dea3329d41bac4c161ebd97ba76`|
|reopen-launch-green|`python -X utf8 .local/fix06/launch_probe.py after`|0|`163193dd1dd2bb68e81ad3ca3f8bec1012fd47e7bb63c532f8a6135be6005415`|
|reopen-launch-red|`python -X utf8 .local/fix06/launch_probe.py before`|1|`38d42e041ad3424f4e86aee64d1388e98d96c21e78b704912dc11cbf92e50a61`|
|reopen-native-final|`cargo test --locked --offline -p studio-engine --lib voice_review::tests`|0|`cd7d1573c225e07e36993ad2859cb0201608013c039f4008cf8d4c7c4d64b1f9`|
|reopen-native-last|`cargo test --locked --offline -p studio-engine --lib voice_review::tests`|0|`22528c8c7b9886c00ca9e85edc4bcaafa2d36f77c2c1b74de2ceffec55e46fc7`|
|reopen-runtime|`python -B -X utf8 -m unittest discover -s scripts/tests -p test_runtime_user_state.py`|0|`fc0e5447cadfdef732982900bbcd731f4a869e7ab453bd0198e7bf85426d3128`|
|reopen-standalone-check|`cargo check --locked --offline -p studio-desktop`|0|`56b7570e368a1abc6e219eb8c79fc6bd34f618f43bc7540f8d60ccdeaab63aa8`|
|reopen-type-final|`pnpm.cmd run typecheck`|0|`6e23412a70101c2fc6bffab9d11b4dd7bf1c19f64cbc7d32f1d940cb583cd76d`|
|reopen-type|`pnpm.cmd run typecheck`|0|`6e23412a70101c2fc6bffab9d11b4dd7bf1c19f64cbc7d32f1d940cb583cd76d`|
|reopen-ui-final|`pnpm.cmd --filter @studio/desktop exec vitest run src/__tests__/production-receipts.test.ts`|0|`0cc3a40b10e652fffb7678244145f007bbb07641561e301d18180db2513ca263`|
|reopen-ui|`pnpm.cmd --filter @studio/desktop exec vitest run src/__tests__/production-receipts.test.ts`|0|`7c806c0e4994a4c3f3f4abd51550ed0380576ef36147104687fed9d8488c1b9d`|


## 冻结 B 后最后定向 G1 回归（仅测试契约收敛）

G1 首错为 workspace-purpose.test.ts 的晚到独立配音用例：切至仅试听授权时正在进行的独立配音尚无返回。新增失败诊断通道必须在切换当下取消本次诊断 nonce；晚到结果的处理分支再次对同一 nonce 作幂等取消，即使前一次异步清理未及时到达，也不会恢复诊断；随后仅对晚到成功返回的不同正式 stage token 进行一次 discard。原生有取消 nonce 戳、防止调用尚未登记时遗漏取消，因此保留现有两时点取消而不减损撤权/迟到防护。旧测试仅允许第三个成功暂存清理动作，与新协议不相容。

本次唯一源码改动：desktop/src/__tests__/workspace-purpose.test.ts。原 10 条定向测试先跑，9 过 1 败，实见两个相同随机 nonce 的 discard_diagnostic 和唯一 discard(stage)。更正的断言精确绑定本次真实请求的规范 UUID v4，在释放晚到回执前必须已出现第一次取消，释放后恰好按顺序出现第二次同 nonce 取消和一次 synthetic-stage 清理。拒绝任意其它动作，包括诊断读/试听、核听、通过或导出；仍无正式候选及签收、无失败声音控件，原稿未变、制作按钮已禁用。不是放宽任意调用匹配。产品、原生协议、运行时、断言所验证的其他安全条件均不改。

同输入修正后 workspace-purpose + audio-pipeline 共 24/24，typecheck 退出 0。未重新运行任何模型/完整 F1/F1b/F2；B 实物证据仍由其责任卡保全。

最终 HEAD `d87085cd395235f4e487dfd0e42bc94093b3a2b1`；产品源身份 507 项，`ca470f7c96fbf721dc6896d4c20e5da4c422f5e88a42fb22827167be038901f9`。实际测试文件 SHA-256 `e2d8b5d78cca9f1553a706296ccf4cef913e75729e8f05b3531019f733a02941`。

|定向项目|实际命令|出口|日志 SHA-256|
|---|---|---:|---|
|final-workspace-red|`pnpm.cmd --filter @studio/desktop exec vitest run src/__tests__/workspace-purpose.test.ts`|1|`3eed3cbeb5f4e6813c273338b0dad3c032b7e1e1a35c6e43bcc6841dc0e95b59`|
|final-workspace-green|`pnpm.cmd --filter @studio/desktop exec vitest run src/__tests__/workspace-purpose.test.ts src/__tests__/audio-pipeline.test.ts`|0|`09881d8dd22ccc4072837061863bc7de651ca4be217918440a73aea517f348e9`|
|final-workspace-type|`pnpm.cmd run typecheck`|0|`6e23412a70101c2fc6bffab9d11b4dd7bf1c19f64cbc7d32f1d940cb583cd76d`|
|final-workspace-identity|`python -I -B scripts/candidate_identity.py source`|0|`f79815140e96586d1254c99a8fe675c53f0dfb891c2628590ab48f4a14fbf73f`|
