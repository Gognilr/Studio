# 智课工坊五步流水线核查附表

审查对象为 [Gognilr/Studio 的 cf91e592](https://github.com/Gognilr/Studio/tree/cf91e592eb51150f78c83bd6bb4365d59101e870)。以下为源码调用链与已有测试断言的静态复核。各项验收操作是建议的复验步骤，未据此签署 Windows、人声、费用或媒体交付验收。

## 状态与凭证分别证明什么

| 环节 | 当前机制与能证明的内容 | 边界与复验 |
|---|---|---|
| ① 导入 | `desktop/src/stores/session.ts:349–387,424–444` 对文件取摘要，同内容先问是否另建。`desktop/src-tauri/src/project/images.rs:54–65,109–145` 分目录保留源文件，手工 PNG 绑定来源、页和 slide ID。 | 图片可解码、页号和摘要一致，仍需人工核对是否选错画面。重排逻辑页并加入孤立页，确认备注、缩略图、原页、成片对应。 |
| ①→② 外发 | `desktop/src/stores/session.ts:131–172,584–606` 范围仅限本次会话，A→B→A 也撤回。实际收费在 `desktop/src/components/ModelAssistant.vue:58–109,154–170` 二次预览，`desktop/src-tauri/src/model_flow.rs:188–231` 消费一次性票据，`crates/models/src/dispatch/ledger.rs:29–68` 先查当前稿，再按项目累计预留，缺少真实用量时仍占预算。 | 重新打开的缓存结果不授予重复发送权。回环服务先完成两个窗口，再中断第三个，重开只恢复匹配窗口。已发送的字节不能借“撤回”收回。检查 `crates/models/src/dispatch/tests.rs:212–255`。 |
| ② 审稿和存盘 | `desktop/src/stores/editor.ts:383–433,677–716,893–905` 正文改动清旧发音、试听、来源与逐段核对，先存草稿，再存编排。后端 `desktop/src-tauri/src/project.rs:269–323,399–446` 对项目、修订、序号、讲稿摘要和已核 ID 集合做校验。 | 这是当前稿的编辑核对记录。渲染入口检查这一集合，未调用持久化冻结接口。断在两次保存之间应恢复可编辑草稿、全部待核，禁止据前一编排签发。正文和编排的恢复能力不同。 |
| ③ 代表片 | `crates/media/src/sample.rs:22–84` 按开场、难词、问答与自选补齐成对语段。`desktop/src-tauri/src/sample_preview.rs:132–151` 生成独立媒体，`desktop/src-tauri/src/render_inputs.rs:285–329,373–393` 同时绑定完整快照和选段。 | 仍先检查全稿和全部已核状态，只有页图、动作、音频生产按选段缩小。补充 `desktop/src-tauri/src/project.rs:725–756` 中“选中页可用、未选页损坏”的原生场景。 |
| ④ 全课 | `crates/jobs/src/preflight.rs:58–115,177–203` 同输入活动任务去重。进程内暂停靠 `desktop/src-tauri/src/render_worker.rs:50–86` 的条件变量。进程消失后把旧任务置为失败，新建任务可利用校验通过的缓存。 | 重开后只接管存活的工作器或校验完成的候选，见 `desktop/src-tauri/src/native_checkpoint.rs:318–330`。同时试暂停恢复、杀进程、断电三种路径，核对旧任务终态、新旧任务 ID、每段复用原因。已有 SQLite 断言见 `crates/jobs/tests/ipc_jobs.rs:266–346`。 |
| ④→⑤ 候选机检 | `crates/media/src/native_render.rs:323–357,520–538` 初次制作会检查实际媒体。`desktop/src-tauri/src/render_worker.rs:282–328` 只有原生生成器成功后才创建机检记录。`desktop/src-tauri/src/delivery.rs:122–143,193–224` 复检复算产物摘要，检查 SRT 和原有探测结果，同时清除主审、打开标志并换回执号。 | “重新机检”当前是复核已探测内容与文件一致性。没有再次对 MP4 执行完整 FFmpeg 解码。验收时应区分两种检查，替换任一章、整片或 SRT 均应拒签。 |
| ⑤ 主审与交付 | `desktop/src-tauri/src/review_delivery.rs:172–267` 要求已发起打开、逐段集合吻合、听看声明、姓名和独立系统确认，二次核对当前输入。`crates/export/src/lib.rs:182–219,432–505` 白名单、临时目录、读回哈希、签收摘要复查、发布。`desktop/src/stores/production.ts:414–420` 真实界面默认另存版本。 | 系统播放器启动成功只证明发起打开。完整观看依赖人签。选择目录后改素材、取消系统确认、导出目录重名、模拟磁盘满，都要验证未误发、未覆盖。 |
| 重开、重绑、复制 | `desktop/src-tauri/src/native_checkpoint.rs:204–226,247–290` 只恢复机器候选，重开清人签。`desktop/src-tauri/src/project/migration.rs:21–38,79–95,144–165,180–196` 复制及重绑均清审稿和声音绑定，重绑还清补图。`crates/store/src/delivery_history.rs:72–103` 历史跨版本可见。 | 旧版可查历史与当前可交付是两项状态。复验原片与历史不变、新版无逐段核对、声音选择、主审和外发批准。保留来源标记不等于批准。 |

## 需要补测和修复的跨层断点

以下按发布风险排序。P1 应在相应生产或分发场景放行前解决，P2 是可达的功能缺陷或一致性缺口，P3 是效率和表达优化。

### P1 多段备注直接进入正式生成会被拒绝

`crates/engine/src/deck/ooxml.rs:190–203,281–295` 把多段备注、正文用换行拼接。`desktop/src/stores/session.ts:252–265` 保留原文。`desktop/src/stores/editor.ts:61–87,570–590` 以 600 字为上限分段，短稿内换行留在语段中。`crates/domain/src/validate.rs:609–626` 和 `desktop/src-tauri/src/render_inputs.rs:83–103` 不能提前发现。正式路径 `desktop/src-tauri/src/render_inputs.rs:555–574` 把原讲稿作为字幕，`crates/engine/src/voice.rs:857–873` 对换行直接报错。自定义读音与原文不同时还要求朗读块只有一个且原字幕最多 120 字。

**影响**　两段普通备注就可能走到审稿结束才发现无法制作。已有 `desktop/src/__tests__/resume.test.ts:318–348` 确实用多段 Unicode 备注证明了原文保存，未接入此正式路径。

**建议与验收**　原文单独保存，段落边界与发音块建立可逆映射，导入、手改、模型采纳和正式渲染共用预检。覆盖双段备注、标题加两条正文、手输 CRLF、120/121 字自定义读音、1800/1801 字和非 BMP 字符。允许的内容生成实际代表片和全片，逐段比对字幕。拒绝的输入应在启动耗时任务前定位并可拆段，不能静默截断。

### P1 声音许可的用途与生命周期未统一

`desktop/src/views/SpeakerSheet.vue:166–178,208–213` 隐藏预置音色撤销入口，个人导入仅声明本机配音。`desktop/src-tauri/src/lib.rs:811–868,1312–1313` 搜寻资源和上级目录，用固定真值及角色文字登记预置音色。音频能解码与授权证明是两个条件。`crates/engine/src/speaker.rs:74–140,144–157` 个人导入忽略外来布尔标志，撤销会通知当前记录，但没有跨重启的预置撤销策略。

`desktop/src-tauri/src/native_checkpoint.rs:80–121` 的回放记录含声音指纹和版本。`desktop/src-tauri/src/render_inputs.rs:268–282,357–368` 在当前注册表找不到声音时允许凭此查验旧片。`desktop/src-tauri/src/review_delivery.rs:26–46,214–223,270–287` 和 `desktop/src-tauri/src/lib.rs:1112–1121` 让主审、选目录、导出共用这个检查。受保护回放记录可使重启后旧候选经重新人签后导出。旧人签和新合成权没有一起恢复，但分发权未单独建模。

**建议与验收**　每份预置声音绑定明确的权利文件、音频摘要和撤销状态。生产只认受信任安装资源。对个人录音区分本机合成、旧片查看、可交付范围和撤销后处理。对每种权限执行重启、复制、跨账户、撤销后重开、替换引用、换讲师和等待中撤销。只获回放许可时可看旧片，不能新制或新交付。

### P2 样片页能改整篇朗读稿而保留已核状态

`desktop/src/components/CueEditor/CueEditor.vue:402–406,639–647,693–706` 样片模式正文只读，“发音”接受整段文本并传入 `keepReviewed`。`desktop/src/stores/editor.ts:677–689,721–738` 清旧音频和产物状态，保留讲稿已核标志。`desktop/src-tauri/src/render_inputs.rs:562–574` 说的是替代稿，字幕为正文。`engines/TrainingVoiceOffline/app/speech_engine.py:118–127` 发音一致性和关键短语检查依据实际朗读稿。机器比对无法据此保证替代稿与正文语义相同。

**建议与验收**　把“发音”分为术语替读和完整替代稿，后一种须重新核对该段。在已核短句把“不得”改成“可以”、把 10 改成 100，核对标记必须失效。改速、停顿应更新媒体而不强迫重核无变化的文字。确认原音频和旧机检均不能交付。

### P2 凭证和审核断言在界面、原生和导出库之间宽严不同

`desktop/src/stores/production.ts:308–324` 校验机检数量及场景列表非空、不重复，未与当前稿逐项比对。`desktop/src/__tests__/production-receipts.test.ts:114–143` 的成功样例机检三段，场景却只列两项。真正的 Rust 生产路径在 `desktop/src-tauri/src/delivery.rs:125–143` 仍逐项比对。

`desktop/src-tauri/src/review_delivery.rs:93–108,194–211,247–266` 检查双声明和独立确认，播放器仅确认成功发起。`crates/export/src/lib.rs:288–309,403–415` 导出库未独立拒绝双声明为假。`crates/export/tests/native_delivery.rs:149–169` 使用合成夹具，只把 approved 改为真即可生成交付包。此处不能推断桌面 UI 已能跳过签收。

**建议与验收**　收据界面核对当前稿有序 ID。导出库也要求双声明，测试用虚构、明确标记的操作记录。漏一段、重一段、错版本、换摘要、任一声明为假或拒绝系统确认时不落盘。无默认播放程序时应明确提示未证实播放，不把系统进程启动当作完整观看。

### P2 预览看见页图不保证成片接受，且已存在页图不能更换

`desktop/src-tauri/src/project/images.rs:71–105,189–211,225–252` 重开显示 Office 图只验证格式及预算，生产另外验证导入索引、页标识与摘要。`desktop/src/stores/session.ts:448–451,463–480` 只接收缺图页，单页 8 MiB、合计 64 MiB。可解码但与原摘要不同的图会出现“可见、不能出片、无法补图”的分歧。超过预算的长课也无法在原工作区缩小已用页图。

**建议与验收**　缩略图和正式源图分开，显示时就核对索引。允许按页替换并展示原图、候选图及页码，确认后清相应审核并使旧片失效。覆盖索引缺失、同尺寸不同内容、明显错页、64 MiB 边界与替换后重开。

### P2 新课分章和复核返回原句缺少真实入口

`README.md:16–17`、`docs/progress/STUDIO-V1-CLOUD-INTEGRATION.md:12–13` 对终端操作的描述范围偏宽。`desktop/src/stores/editor.ts:287–315,580–607` 新建课每段归第一章。`desktop/src/components/TeachingPlan.vue:39` 说明分章仅供参考，`desktop/src/stores/teachingActions.ts:55` 采纳时沿用当前页章节。多章媒体渲染确有实现，见 `crates/media/src/native_render.rs:839–886`。`desktop/src/views/ReviewView.vue:102–153,154–235` 把问题队列、前后两秒和回原句放在演示分支。

**建议与验收**　给新导入的四页 PPT 增加章节起点与标题编辑。在原生复核行提供“回到本句”，保留修订前时间点和问题状态。用真实入口建两章，回第 3 页改一段，核对章节、两套字幕、成片章节时间和旧签收失效。演示按钮不能计作验收。

### P2 样片范围、后台试听和全课任务互相脱节

`desktop/src/components/PreviewPlayer/NativeSamplePanel.vue:7–14,24–39` 新增自选段不会撤下旧片确认状态。`desktop/src/stores/sample.ts:13–20,32–55` 在提交时才比对 extras。原生已校验的是旧片原范围。另见 `desktop/src/views/LessonDesk.vue:264–275`、`desktop/src/App.vue:346–352,438–443`，代表片是可选项，而 `desktop/src/components/shell/StepHeader.vue:103–107` 按最远访问步骤给之前步骤记完成。

`desktop/src/stores/previewAudio.ts:54–56,164–178` 允许试听跨步骤运行。`desktop/src/App.vue:139–141,351–352` 进入全课只检查原生代表片忙碌。正式与试听共用 `crates/engine/src/voice.rs:847–857` 的非等待锁，后台试听未完可导致新任务立即失败。

**建议与验收**　分开“未抽查、待重新制作、可播放、已跳过”。增减自选后显示新旧差异。试听未完启动全课应能选择排队或停止试听。改稿后返回旧页面不能显示旧媒体满足新范围。

### P2 长课缺磁盘保护，成片复核开销按片长和抽帧次数相乘

`docs/progress/ZK-21.md:4–7` 提到磁盘估算和 CPU 并发限制。`crates/jobs/src/graph.rs:34–50,63–90` 提供函数，`desktop/src-tauri/src/render_worker.rs:151–191,251–283` 启动路径没有接入。“低磁盘”演示见 `desktop/src/stores/production.ts:507–512`。成功路径保留原生输入图和音频，见 `desktop/src-tauri/src/render_inputs.rs:507–515,597–598,689–693`。正式音频缓存保护回执，WAV 单独明文存储，见 `crates/engine/src/voice.rs:803–844`。这些是生成物，不能据此声称保存了原始讲师参考录音。

`desktop/src-tauri/src/review_delivery.rs:348–355,365–389` 每次打开一段实帧前后检查整包。`desktop/src-tauri/src/delivery.rs:122–143` 调用 `crates/export/src/lib.rs:226–253,265–277` 流式读取所有章节和全片。逐一展开 155 段就触发 310 遍全包逻辑读取，尚未计入原件、页图、工具核验和实际抽帧。这是代码路径计数，不能换算成物理读盘量或分钟数。

**建议与验收**　区分工作卷与输出卷，按阶段预留并监测余量，增加可清理列表、缓存限额和撤销清理策略。复核候选使用受保护的只读文件句柄、身份检查和隔离读任务，进入复核与签署、发布前保留全量验证。两批 155/190 段记录峰值磁盘、残留文件、抽帧延迟及哈希读取量。故障注入后不生成成功回执，不清掉既有交付。

### P2 重开与关闭保护缺少失败反馈

`desktop/src-tauri/src/native_checkpoint.rs:52–69,212–226` 检查点保存返回布尔值，调用没有处理失败。`desktop/src-tauri/src/render_worker.rs:373–386` 先登记任务完成，再尝试持久化。前端恢复异常时 `desktop/src/App.vue:174–187` 直接留在编辑页。生成成功与下次能恢复是两种结果。课程页仅见 `desktop/src/App.vue:458–467` 的浏览器离开保护，`desktop/src/components/shell/StepHeader.vue:73–78` 直接请求关闭原生窗口。独立配音草稿另有 `desktop/src/views/AudioOnlyView.vue:33–48` 的原生关闭回调。

**建议与验收**　把“本次可用、重启可恢复、保存检查点失败”分开显示。统一处理标题栏关闭、Alt+F4 与保存重试。700 毫秒自动保存前退出、两次保存之间退出、DPAPI 不可用或工作卷满时，核对恢复内容和签收状态。关闭保护的 Windows 实际结果仍须实测。

### P3 不必要的重算和被误解的设置

`desktop/src-tauri/src/render_inputs.rs:551–574` 将整个语段序列化进语音缓存范围。`crates/domain/src/models.rs:248–279` 含锁定、画面、章节、停顿等字段。`crates/engine/src/voice.rs:697–724,895–912` 即使命中正式语音缓存也先验证运行时。仅切锁也可能重做语音。`desktop/src/views/IntakeView.vue:262–281` 的保护术语和目录仅当前会话可见。术语经 `desktop/src/stores/session.ts:147–152` 参与云端材料，正式语音的 glossary 为空。新课 `desktop/src/stores/editor.ts:303–310` 默认保护词集为空。目录文字用于 `desktop/src/views/ExportSheet.vue:67–80` 演示，正式导出另开原生选择器。

**建议与验收**　按语音、字幕、画面、拼接区分依赖，保留授权与输入完整性校验。做单变量试验，记录切锁、改语速、改声音、增标注、换页图、仅改章节各自的推理数和变化产物。将术语标为“发给模型的参考术语”或接通正式词表。隐藏无实际效果的目录输入，正式交付继续使用系统授权位置。
