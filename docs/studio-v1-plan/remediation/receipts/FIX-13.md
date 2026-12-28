# FIX-13　同版离线验收（首轮已完成，待责任卡回修）

**工程门未通过；普通程序可构建，不是安装版，不是课程或独立配音交付。** 现场日期 2026-12-27，Windows 受控隔离工作树。本轮按调度的 6.2 Astra Medium 执行，非本机 Codex。对应 S03/S12/S13/S14/S15。未改产品、门禁、签收规则或四项实验；未安装、代签、上传或访问私人讲师音频。

- 基线 HEAD：`d87085cd395235f4e487dfd0e42bc94093b3a2b1`；12 卡累计补丁 SHA-256 `a639b99cd945b9c452514050d67ccc56762c0f5049215d914d062431b56028ca`；产品 507 项 `016dd3a7228e4f8338e36928dcc0151000363c9598a32355c4e31470bc300d79`。
- `.local/fix13/source-before.json` 记录所有锁与两份受信运行时清单。候选既有 215 个合格文件，其余 27,148 个通用文件逐项按审定长度与摘要从只读旧测试组件取材，非复制现状，不包含私声。仓库运行时和另装配的独立普通程序资源布局均完整只读验真 27,363 项，首次均零差异。
- 普通 Release 源码、Cargo 及 Vite 当轮构建：0.1.0 非调试、35,662,336 B、EXE SHA-256 `026fe28120bbd027e525bddacfdc023a4bce90d4cd62f7f29eb70a3a6c400857`，普通候选描述符 SHA-256 `13b6d78d4e16624b90371865c64fd9d4a3630f1922300804ca10d30600307108`。四项实验默认关闭，外部服务列表为空。
- 验收身份层级：Engine 取仓库相对根 `engines/TrainingVoiceOffline/runtime`；普通应用验证资源根为 `.local/fix13/layout`；Full 只收实际安装根，未给入任何伪造值。GUI 原生启动使用 Known Folder；本机只改进程环境不能隔离该用户真实数据，未经授权触碰现用配置，因此未启动完整普通 EXE GUI。禁止以静态资源验证、开发模式、浏览器或历史 EXE 冒称。
- 虚构 F1 三页原检材 SHA `4ef14edc773ad8ccc2384d6ad41746f8e9348fcdcfc84b49b211ba35382b1c1`，原手工 F1b 四页 SHA `19716124c6684a6224e2ad996ea7a97e21769df862d822525ee88720adc1fa33`，本轮按原数据生成草稿（实跑 1/1）；仅以微软系统语音读取虚构话术作参考，无人类签收。

|实际入口|结果|范围／首错|
|---|---|---|
|G0|1|doctor 0；rustfmt 要求格式统一，7 个源文件，后续步骤未由 G0 执行。详情 .local/fix13/g0.log。|
|G1|1|Rust 170 过、15 ignored、0 败；clippy 101：review_delivery.rs:30 多借用 &proof，未进入内置前端步骤。|
|独立全前端（默认并发）|0|有效 F1b；253/253，0 跳过；非串行替代。|
|前端类型／Python 工具集|0／0|Python 33 项，32 过 1 跳。|
|UI Synthetic|0|实际 1 条首页→独立配音；截图 .local/fix13/ui-workbench.png；非原生 WebView2、IME、DPI 或人工听看。|
|Engine 的 6 个实物专项|各 0|运动适配、逐帧变化、版本缓存、两章与取消、中文题卡、复核绑定导出。与正式三份课件声音验收分列。|
|Full|1|真实安装根、N/N−1 安装件、独立审过的交接摘要不具备，按正式入口在任何重型步骤前拒绝；未测真实安装／升级／回退。|

日志与原始退出码总索引：`.local/fix13/gate-index.json`。35+1 长课及三人观察未执行，私有证据不得作为正式成品或人工签收。需要回修 G0 格式及 G1 最小借用；不得关掉门禁。后续若变更产品须重新固定身份。

## 原始输入、运行后字节及人工诊断证据

1. **Engine 原门 0**：27 个正式比较策略样例、6 个不同媒体专项、原 F1 三页 Windows 系统测试声/本机 TTS 与 ASR、worker 锁和回执均通过。本轮预览代表片 6.640 秒；两章整课预览 26.000 秒。两套 5 个 MP4 均实际完整解码 H.264 和 AAC，抽出 mov_text 逐条文本与同名 SRT 相符，报告 `.local/fix13/preview-decode-all.log`。初版外加观察器误把合法字幕/章节数据轨当多余轨、退出 1，已保留并纠正观察器，不改视频。预览不是下述正式生产、人工复核、已登记导出或 GUI 重开。
2. **正式 F1**：原 3 页 Office 导出实际成功；持久化虚构课件调用与正式 worker 相同的 prepare_selected(None)。前三个讲解（含历史第一页第二句）实际生成，三段原音在 `.local/fix13/f1/formal-inputs/unit-000{0,1,2}.wav`。首错已后移到第 3 页第 4 语段 question、其子段 u0001：“演练时第一步应核对什么？”（送读相同）。准备拒绝并正常查询正式疑音列表，结果 **[]**。新观察器止于首次真正拒绝／人审前，测试实际 101。没有保留下这道题失败音频或转写，故不对哪个字读错、数字是否被改作推测。前三段不可代替失败题及其机检凭据。生产 render_worker→prepare→prepare_selected 与本次调用一致，正式绑定是存在的；voice_review::capture 的严格可复听规则不匹配时，在 persist 前返回硬拒。并非“所有拒绝均可从队列试听”。实际 GUI 控件未验。未完成正式全片、主审、写出、登记或重开。
3. **正式 F1b**：4 页 Office 真实导入，第一页常规语段先过，紧接着第 1 页首张手工题 u0001 被拒，原稿/送读“哪项应先核对？”，实际转写“哪像陰仙河队”，原始/归一音素比均 0.833333，critical_flags=[]，无数字和单位，机检需复核。实际 101，队列 []。最短复听：打开 `.local/fix13/f1b-observed/02-u0001/audio.wav`（虚构 1.771 秒；SHA-256 `b970ea9202fb093f294f8c23525178dca69e01da324294ca9d5c2c162d856314`），与同目录 voice.json 的本次送读、source.json 的转写对照。原生阻断并保留隔离现场，未对两组题6秒画面／音轨或退回重制、旧签收失效作正式通过判断。
4. **F2 首次诊断及两字听辨**：原稿“甲段整理文件。／乙段核对日期。／丙段保存结果。”；首轮首次 184.34 秒，u0003 识别“頂斷保存結果”，音素比 0.833333，needs_speech_review=true，没有正式导出；首两段分别识别“假断整理文件”“已断核對日期”，机检通过。各实际 WAV 与本轮 voice/subtitle JSON 三者摘要相合。末段原音 `.local/fix13/f2-observed/03-u0003/audio.wav`，SHA-256 `d2a65cfa5245d6bad226d1aa27e87db9303b81230db3215b7c0e32f3ad566e91`。经总调度转述，本人对该 1.543 秒音频开头的听辨原话为“丙段”。**只确认这两个字，不是对全句、整课、正式配音或发布的人工签收。** 旧观察器用顺序 ID 而非本轮源句绑定键，纠读阶段被明确拒绝，保留 101 原日志，不能称为改后音频结果。
5. **真实运行时前后**：原生 Engine 正常路径后，仓库运行时再次只读全检 27,363 项仍为 0 差异。随后独立执行用户入口 `engines/TrainingVoiceOffline/launch.cmd selftest`（原样，不额外传 -B），离线 CPU 实际 PASSED/0；正常执行后再次只读全检 1，**3,215 项未列 pyc，3214 在 runtime/，1 在 app/**；现有钉住项没有变动。不是历史的 1649+JSON。selftest_result.json 写入本轮隔离用户诊断区而非安装资源。保留原现场；需纠正发布入口不应写入安装树、重固定受影响清单并在全新受信根验前后，不删差异补绿。
6. **工程构建与普通资源布局**：当前程序放入独立物理副本 `.local/fix13/layout`，构建描述符、Windows FileVersion、程序摘要和该布局 27,363 项组合复核退出 0；无可信隔离系统身份，完整原生 GUI 未启动，不能称为程序曾实际在 GUI 探测该路径。`Full` 独立安装类材料仍缺。冻结源、三份正式输入及不可放宽的质量守门均保持原样。

### 同次授权仅改末段：当前绑定契约的最终实测

用本轮产品 `inspect_standalone_plan` 实际返回的第三段 source_key，将“丙段，保存结果。”仅绑定到源句“丙段保存结果。”，不用顺序 ID、没有降阈值。采用同版普通程序物理布局中的同一套受信引擎（资源根经独立 27,363/0 和描述符/EXE 组合核验）。两次合成属于同一进程、同一虚构声音登记、同一授权，且原文三段不动：

|操作|原始结论|同音频证据|
|---|---|---|
|第一次从原稿制作|178.61 s，u0003 拒绝，不存在正式导出|本轮新原音 1.54325 s，实际送读“丙段保存结果。”，转写“頂斷保存結果”，SHA-256 `3b34e0ae8587b2f6ac0b1956e3c26a0cd84b33939c1245ab10caba0680621242`|
|仅改第三段送读后续做|62.11 s，前两段实际合成与对齐缓存命中 2，仅 1 段新合成。u0003 再次拒绝，整条测试 101，不存在正式导出|实际送读“丙段，保存结果。”、转写“頂斷 保存結果”，2.03 s，音素 0.833333，critical_flags=[]。本轮新音 SHA-256 `71dc2a77413f831439d77ca0ec3ec8e40fe15f4d125a1358524f3414cb59739d`|

复听本轮新对照只需打开 `.local/fix13/f2-bound-observed/03-u0003/audio.wav` 和 `.local/fix13/f2-bound-observed/04-u0003/audio.wav`；每个目录中的 voice.json 和 source.json 分别绑定实际送读和本次识别，不能把第一次诊断时的本人两字听辨冒称这两份新音已获签收。原稿重复制作只是为了取得同次授权的正式前后对照；没有再重复试音。F2 观察务实范围是原生暂存与拒绝；未成功暂存完整 PreparedAudio，更未写出、复读界面最终 WAV/MP3。既有“跳过代表片只作用于当前稿、不能冒充试听”由 253 项前端测试中 native-sample 用例覆盖；本轮正式 GUI 跳过时的真人操作与界面提示未验。

### 交还和最短接续

- 本轮结束重新核对 507 项及全部锁；与开工相同。没有暂存、提交、推送、改原用户仓或清除现场。FIX-13 不含产品改动。
- 优先回修 G0 7 文件格式、G1 review_delivery 的 needless_borrow，以及普通 `launch.cmd` 导致的实装树 pyc 污染；对硬拒无试听路径另回 FIX-06/S14 评估诊断与权限边界，不得将真实疑音或风险改判通过。
- F1 案中正式失败原音已经随原生工作目录释放；仅此题不能发出“原失败音”。若必须再次取得，先完成正常产品可保留受权失败片段的改进，再在同版精确输入下取证；现阶段不得再用换词或反复生成代替原音。F1b 和 F2 各有上述准确原音可供本人复核。
- 当前未具备可以证明全链路的安装品、人签和独立 GUI 用户环境；已记录工程、原生真实合成、实际预览文件、安装及人审各自证据。变更后重固源及运行时，按影响重跑；在不变的具体组件上复用旧证据须说明理由。

### 原始结果清单（SHA-256、退出码均从写入后的原件读回）

|日志（相对 .local/fix13）|退出码|SHA-256|
|---|---:|---|
|g0.log|1|`592b45b407b5bf042339f59159fe4ccef53d5dd0f4572aa9d9af161e627b7788`|
|g1.log|1|`34ba3f0fc056fe795dec99e1247f1f624b46d7ddf71f1c4b3ea95454d1ce754d`|
|frontend-default.log|0|`1f7abe1f3ea0cc1f0ecafe462f1a7c21afc22c6f53b09f11b71a3c52ae637378`|
|ui.log|0|`6326ac5b867e8d4992b1347f96c344f9e4230c539fd96a603d1144a50358240d`|
|py.log|0|`da82db3b04dda9f57d6640dc6649a138f0aefd764fd051a90a9c4da68c9e2669`|
|type.log|0|`3f6a69f3457651983285fca8dbbb06a04be22f5bc7c15a424e25e174d6d76445`|
|release.log|0|`6521ef0a5cf9de5a24b88b0320bc08074efbee5933e6ff716efc671823797123`|
|layout-pre.log|0|`2410238054712fbecd353dc9ac80f933bea6717567c00010d8bed767b859270d`|
|release-layout-verify.log|0|`49cd3f731468688641e011940106b130f3b5a2f48a74a93ff7543964c6bc3e88`|
|engine.log|0|`1bd2ebc18e61e4f6f8718c5f5c9bed2809075f52d14fa3c54ead62bfb9bbbb6a`|
|preview-decode-all.log|0|`74a25ae40f93f375c7def5656c5e5b0724b67e3026b8ff73359456481d36b55e`|
|f1.log|101|`b29ae81de7416d47a8f8f330523118dc4a65b274699922abb4de73ed379eeadb`|
|f1b.log|101|`790e3c09f94ed92197e23052c50161ca7fdc20186490be7edb5733f35e533979`|
|f2.log|101|`bee1d966731422ec418b4e9e898e52ba4f96e4433742e487737e61d54c44b1ed`|
|f2-bound.log|101|`6a92e29ce9008baa46afae0246b0ce220d720199b1d709ea1bf1108b229aac62`|
|selftest.log|0|`e7cf50ebc15a4eaa475e0879e9dc5f02acb200aa43a9bc4987c4f0fe4c487af1`|
|pre.log|0|`520f34c0df5fe55c5c7abd5de8ec7954a61bb4222282956c924ebc13bb632369`|
|afterengine.log|0|`ef9a425bbc9b3b65f64c1b948aff9e032614150144ecdb4bd862849bb780e755`|
|post.log|1|`2dcbb3820f24c2d568eb214c73d132b00a48484072f283b9633056fdba821c3a`|
|full.log|1|`068336890c40b142167a7ab67aee3191c5b4eed2d25b1c9e4e3772383e4f4bc5`|

其他观察器、构建驱动、原失败和实物校验共32项：`5e24a4b740454111a5f279fea425d98e76194560778a7cb2d8221e5bd1c6bb9e`（.local/fix13/gate-index.json）。

## B 复验（2026-12-27；待最后 G1 与正式 F1b）

B 产品507项 `713c2890f795bde6202306d443a08d1d888f73f838936dd285927c99f77d17d6`，HEAD d87085cd；候选114路径增量由调度固定 `59ea0dfaf20a9bbd808ed0d167b44e5b92c2ba0cf0c0eec410dccdd4e4e31190`。独立根 `.local/fix13-B`，原 A 日志和污染运行时均未覆盖。G0 原门完整 0；G1 第一次 Rust 用例后 rustdoc E0463（独立探针与产品在同一隔离缓存构建；未在用户主仓运行），保留首错，待探针全结束后串行仅复跑原门一次。独立默认并发前端 254/255（1失败，0跳过）：workspace-purpose.test.ts:85 对 late stage 只许 discard，实际同 token 两次 discard_diagnostic 及 discard(stage)。需按正式清理语义回卡，不能删撤权保护补绿。UI browser 1/1，不是 WebView2 实机启动。

从 A 已验独立布局逐项验证实际核准 SHA 复制 27,363 项到 B 新 layout，仅从 B 取新 launch.cmd 与清单。正常使用 `launch.cmd selftest` 原入口退出0（CPU、模型本地、socket连接阻断、downloads=0）。自检前后官方完整检查均27,363/0，报告位于隔离应用数据的 Studio/diagnostics；组合核验也27,363/0。未把 A 污染目录就地删除改成通过。

普通 B Release 35,983,872 B，0.1.0，SHA `8195bee393f885a4feb0beca1a0024782d6f8fcd46f3db509fcb826a4959413c`；描述符 SHA `8c134b7ac989a60138812df1da63f73c5bd8ef2afa647f26da07caeefd70f43e`。与 B layout 真实文件组合核验成功。GUI、N/N-1 实装升级回退和人工签收缺口不变。四实验关闭。

B F2 原句真实硬拒136.02s，却从本次 producer 的 `synthesize_standalone_diagnosed` 取出独立故障诊断真实 PCM，校验 WAV SHA 与诊断一致并解码；原文/送读“丙段保存结果。”、识别“頂斷保存結果”，`.local/fix13-B/f2/first.wav` SHA `3b34e0ae8587b2f6ac0b1956e3c26a0cd84b33939c1245ab10caba0680621242`。同次授权、源键只改第三段“丙段，保存结果。”，57.00s，2段真实合成/对齐复用、1段新合成；仍硬拒，诊断另取实际 PCM `.local/fix13-B/f2/retry.wav` SHA `71dc2a77413f831439d77ca0ec3ec8e40fe15f4d125a1358524f3414cb59739d`，识别“頂斷 保存結果”。101（生产拒绝）且无正式导出。它们来自 B producer，不是 A 拷音；本人只听过 A 另外一次 d2a… 开头。独立诊断 Tauri GUI 访问/撤回动作未作真人操作，此为 native core producer 及音频证据。

B F1 原三页真实导入，本轮首错回到第一页 u1/u0002：原文“第1页第二句：等待6分钟。”、送读“第一页第二句：等待六分钟。”、识别“第一夜第二句 等待六分鐘”。原严格页/夜 pending 通路，不是新诊断，也不是音频确认可用；实际 native list/play 返回原音 SHA `8875cf5dcd88bcc273910bcd34641fcbcf66d1b09c62094750a2f8d4e9554c93` 且对照 SHA、PCM 解码均过。观察器预期 A 的后移硬拒而误断言 diagnostic (实际 pending)，退出101，未保存其 WAV；不冒称该音可转给本人，也未签署或放行。原真实 pending 回执保留 .local/fix13-B/f1/diagnostics.json。新题硬拒需在实际允许继续的条件下验证；不为到第三页重复昂贵生成或机器模拟签署。B 旧六专项的 media/motion、native_render、quiz_card、native_delivery 测试、render_inputs 和 S02/engine_suite 文件逐字同 A；voice.rs 有变化，B 未重新跑旧预览整体，不把 A 的 6项/26秒预览计为 B 本轮成绩（逐项指纹 .local/fix13-B/component-compare.log）。

**B 末次真实结果**：初次 G1 E0463 已保留；等待普通 Release、全部探针和诊断实测退出后串行重跑完整原门一次。Rust 172通过/0失败、15 ignored，rustdoc 0、Clippy 0，唯前端 workspace-purpose 原同一失败：254/255、0 skipped，故 G1 总退出1。确认先前 E0463 不再发生。初次 F2 探针自身 SHA helper 不在 dependency，编译101；更正外加驱动后实际原生运行，未改产品。保留原测试驱动失败。B 全部诊断后再次官方完整只读校验 27,363/0，507项源码终态同开工。B 未更改源码/STATUS、未暂存未提交，原用户仓只读不触及。
 
**B F1b**：原四页正式导入实际4页，首讲解过，首张题 u0001 硬拒。原文/实际送读“哪项应先核对？”，识别“哪像陰仙河队”；正式 native list/play 读出 decision=diagnostic、无批准票据，PCM 实际解码，返回 WAV SHA 与诊断一致。B 独立原音 .local/fix13-B/s07/diagnostic.wav，SHA-256 b970ea9202fb093f294f8c23525178dca69e01da324294ca9d5c2c162d856314（真实重新生成，恰与 A 该输入 SHA 相同；非复制）。正式拒绝 101，不能签收或续做；实际失败前未生成6秒思考成片，也未达⑤退回重制、登记、重开。无真人签收，没有再跑原题。新只读诊断解决 A 的没有获取该 F1b 硬拒原音的路径，但不等于解决实际 TTS/ASR 的质量问题。F1 仍为另一类 pending 门，不越过。
 
**B 结论**：G0、运行时入口及正常自检后完整性、普通工程 Release、真实 F1b 的原音诊断和 F2 同授权纠读诊断得到实物证据。G1 唯一剩余可回卡为前端旧 late-stage 丢弃断言与新诊断取消动作冲突。B 媒体过程未修改输入/放宽阈值/代签；应用原生 GUI、正式完整课程、最终导出及 N/N−1 双版安装和长课/真人独立验收均未通过或未具备现场条件。不要把 A 原音或 A 预览成绩列作 B。
 
|B日志（相对 .local/fix13-B）|退出码|SHA-256|
|---|---:|---|
|assemble.log|0|`2664a1fd09c732b4c0647f490b3ab4626eadd5f70743619c8280ff49c7d2e284`|
|course-build.log|0|`4258cd1e5abf4d968d499b06426df80bf5494f4d3c9387540674d4f4a88a0371`|
|f1.log|101|`da2ce0c19158979562a3721cf3df21bc7d1cc4c8aa276e1536425b6cfac3e4cd`|
|f1b.log|101|`ab4643ff795ec4ad453af8ec9247a12cc0d132ba1a897ab9a63456f7e9de5eb2`|
|f2-build.log|101|`c793bc58ce85cbdd6376e148b01506d1082ab29ce8802418aa903710eb7466e6`|
|f2.log|101|`bab2be31aa4c74dea28fe91af61493b12365d546e719088c04a9b205e00d2ba6`|
|fixture.log|0|`04d97c0c18240420f69dd3662c1838a74ef0f6a064f6eb68d33dd493c3c9bbb2`|
|frontend-default.log|1|`4c5c464545e04894fc5a94c2bcc5047d587cc261e99c5b63fa2208d3c5072b78`|
|g0.log|0|`73c74dad73fe537f1d2cc51174d728ff689b37678ab0cc143281a523de0eb3d3`|
|g1-final.log|1|`7571f53095497ab18c85d5d5a9d10b5e36a5c0cc4b2ba23ff2db2a774e79e576`|
|g1.log|1|`39538a3f96c4eef5e10127d92b74dbb475ae46ddd2834126a4859b148221a6df`|
|post.log|0|`2cc1fc41f47db8882db06606ef6f6c4c38f4288474c1e0c01f91a1961e1bc161`|
|postmedia.log|0|`bba025262d1a659a0c5c5beea33efea034dc09a4ef497d96a3485e7c7bfe92d0`|
|pre.log|0|`57ea8d70f90ac791b7011dc1d43924fe1d991f6b656d701da2245552111bf9e0`|
|prepare.log|0|`3966a77b72c8dc986a6269597c2a1ebf58258e4bae849b64bb97b18cfadb7be8`|
|py.log|0|`23d2fb46d20025465dabccdef3f506c579d9b98be5bda39982f39cc2ddf9a3a6`|
|release-layout-verify.log|0|`54c9ed3993d69b98c2ae5584d474eb97779aa8af4ab33100ea41e7472f7f3d18`|
|release.log|0|`197aee733ac8ce992ea15b895d5cbc04ff2e596f7cf8b347a5772797d0c233f0`|
|selftest.log|0|`f9dae33d3afb171421de2f119c248d8e165a708114caa7258084df68360134b9`|
|ui.log|0|`e14a5396e8d2cb895ab007fa65d6efee8cee4a55403c38678ddbc15b27359253`|

B 独立结果索引 SHA-256 `c226e191d366d2c0313cda7ca4bcf0b3bb1bf34c63433cb902fe6e8c34632231`。

## C 最终短收口（2026-12-27）

冻结源507项 SHA-256 `ca470f7c96fbf721dc6896d4c20e5da4c422f5e88a42fb22827167be038901f9`，开工至结束一致。实际比较 B 探针目录的505个原始产品路径（暂排除探针代替的两个原测试），唯一不同文件为 desktop/src/__tests__/workspace-purpose.test.ts。进一步从当前完整507项摘要只换这一个文件为 B 真实 hash，重新计算结果精确恢复历史 B 树 713c2890…，从而证明所有其余产品源，包括执行路径、运行时清单、锁、脚本和原测试保持一致。清单 pin 与 B layout 实际文件逐字节相同。本次只在隔离仓执行。

- 原 G0 全门实际0；原 G1 全门实际0：Rust 172过、0败、15 ignored，rustdoc 0、Clippy 0；Vitest 默认并发33文件255/255、0 skip，含原 F1b 运行的有效夹具。本轮不存在尚未修复的已知工程门失败。
- C 新普通 Release 0.1.0、非调试、35,983,872 B，SHA-256 `c57644a688b22a84ba603ef70971b0ecbc669a09d3ee3a38571526652230ab98`；新描述符 SHA-256 `5ad900806eb5071031e495172f3d1fb2db83130cc02c2a20935487d3e73189f0`。当前新 EXE、当前产品源、版本与受信资源布局组合只读验证实际0，运行时27,363项0差异；实验四开关为false，外部服务列表为空。
- C EXE 与 B EXE 尺寸相同但摘要不同。实际 PE 段逐段比较显示 .rsrc 相合，.text/.rdata/.data/.pdata/.reloc 不同；差异并非可认定仅时间戳，未证明两份二进制等价。C 为真实重新构建产物，未在安全隔离 Windows 用户下完整 GUI 启动；不能称 C 的 EXE 已实际执行媒体原题。
- B 原生实物依据只在不变源码、相同运行时组件范围复用，明确属于 B：正常出厂 selftest 前后无污染、F2 原稿与同授权纠读真实诊断及2段复用/1段新增、F1b 首题只读诊断；C 未重跑昂贵模型或将 B 原音误作 C 生成。A 的旧 preview 专项同样只属于 A。
- 总结：工程门可交还，不代表离线产品整体通过。正式 F1 pending 仍缺本人对原音明确复听；F1b、F2 原题仍实际质量拒绝，不能自动改判、进入签收或最终课程/独立配音导出。真实安装 N/N−1、原生 GUI 隔离验证、真人逐场核听、长课 35+1 及现场三人验收仍缺。C EXE 与实际 B 诊断产物不等同的边界必须保留。

C 原始退出码及 SHA：

|日志（相对 .local/fix13-C）|退出码|SHA-256|
|---|---:|---|
|compare.log|0|`d3b9b487aeccb54c9f10d94bc4ac7951d0cdead2342521dcc8b67e09879610a5`|
|exe-compare.log|0|`9ce2d99a79a0338bf5e0453749f683b17c7ce4b9ae5a5ef0d7f5f38c4e4b966a`|
|g0.log|0|`733edbaee1c2f8de06afb5355403c8faeef5d46acf58815a7476d38865bef90b`|
|g1.log|0|`aa763509c2c5e01ce2cc932c04e54fcef4cbe2480378e8496c78f8a3f2279ec3`|
|reconstruct.log|0|`6723b76ebbcf9f0e8f638127c5620d393fd79f5c51f98ef0455ec38e1aa8c423`|
|release-layout-verify.log|0|`49c35e8201d184732a2352579ebd934147d6d69bfafda59847e4499ece648fc0`|
|release.log|0|`cf8acb5b0f8b111ad62336515478e79d9912572beff54039e6fdd98a81281055`|

C 索引 SHA-256 `06f4efb8f32ad9edfe0115bdcadb8058bb13bc364dd308062254ad4162545601`。
未暂存、提交、推送、安装或代签。

## 勘误（FIX-14 独立交叉核对）

旧回执第9行 F1 三页原件摘要手抄少了一个 a，原错误63位文本保留作为历史记录。FIX-13 从隔离仓原实物 .local/evidence/S01/F1.pptx 及 B 资源布局实际输入 .local/fix13-B/layout/.local/evidence/S01/F1.pptx 独立读回，两者均为37,262 B，SHA-256 均为 `4ef14edc773ad8ccc2384d6ad41746f8e9348fcdcfc84b49b211baa35382b1c1`（64位），与总调度及 FIX-14 独审直接复算一致。仅纠正书写错误，A/B 原虚构原料未换、实际执行结果不变；未重跑模型、未改产品。
