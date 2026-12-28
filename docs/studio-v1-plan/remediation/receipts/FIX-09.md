# FIX-09 · 本机代表片与窄窗原句工作台

R10；对应 S04/S08。2026-12-27，调度指定云端 GPT-6.2 Astra / medium；Windows 隔离副本，未调用本机 Codex。HEAD `d87085cd395235f4e487dfd0e42bc94093b3a2b1`，继承 FIX-01～08 的工作树；未暂存、提交、推送或改 STATUS。本卡结论：**真实 Edge 受控工作台交互通过，不等于 WebView2 / 系统 DPI / 现场核听通过**。

## 原因、行为与保护范围

③的独立中栏曾在高度 ≥700 时强制隐藏溢出；固定视频高度、摘要和操作排挤字幕和名单。现将抽查说明与操作折叠，高度随可用视口调整，视频等比 contain；中栏可滚动，字幕按 14px／22px 至多两行，可聚焦滚动阅读全文。语段名单独滚动并保持原字幕时间定位。没有伪造频谱或更新媒体授权、解码、校验和覆盖规则。无字幕轨仍拒绝内嵌，单纯处于字幕间隙则显示“该时间位置没有字幕”。播放和生成绝不等于人工核听或签收。跳过现在来自本稿状态，回到首页、切项目或改稿均不能继承旧跳过结论。

②窄窗默认原句，画面切换保留原组件及正在编辑的内容；可固定两者并排，用 320px 原生模态抽屉操作同一份教学属性（问答、板书、分章），Esc/关闭返回触发按钮。标题仍可读全；长标题的文字替代页可滚动，画面工具能换行。不改变实际课件或已经构建的媒体。不更改后端、凭据、回执、数据库或任何保留期。修改文件及最终 SHA 详见 `.local/fix09/source.json`（SHA-256 `d3712ed6ca340547943dc7e980abeb8e9b285ad1819ca686976e6757c52ed652`）；紧急撤回只反向应用本卡前端与测试差异，不回退先前岗位修复、草稿或撤权。

## 同输入实测

真实 Edge 159.0.4402.78、100% / DPR 1，应用窗口标题“智课工坊”，同一完整应用和真实 LessonDesk/NativeSamplePanel/Video；页面为“③ 预览样片 → 本机代表片”。夹具先经示例入口建立外壳，再注入隔离三段已保存稿、复用受控授权回执及 IPC 字节，非实际导入、授权或生成路径。H.264 合成彩条 384×216、6.0 秒，无音轨/人声，夹具仅用零峰值；MP4 SHA-256 `4406317ae565ae17894ec0ea99935423a1c65371a42ff48832a7f925e536d87a`。每档独立加载，未主动聚焦，初始焦点 BODY、滚动 0；未使用自动滚动定位或 DOM click 作为命中依据。

|逻辑像素|改前中栏底／首个播放键 top；失败|改后播放／字幕／首句 top（px，约）|
|---|---|---|
|1024×700|649／626，播放下缘遮挡，字幕和首句不可点|453／529／564|
|1280×720|669／695，三项都不可点；中栏 622／1017，滚 680 后仍为 0|477／553／588|
|1366×768|717／696，字幕和首句不可点|526／602／637|
|1440×900|849／697，首句不可点|625／701／736|
|1920×1080|1029／659，对照组三项均可见|625／701／736|
|1024×640|589／626，三项均在首屏外|393／469／504|

改后六档，三个目标均在中栏内、中心位置由 elementFromPoint 命中；每档用鼠标坐标播放并看到时间推进、暂停、滚语段名单、点第三句跳至 4 秒，在第三句 Shift+Tab 返回第二句、回车跳至 2 秒。五档名单可滚动，一档（1920）无需滚动；实际滚动量分别 38、37、31、17、0、38 px。无播放即确认。另按实际按钮操作“返回改讲稿”、画面／原句、固定／取消固定、属性抽屉与分章、Escape 返回焦点、改动原文使旧播放器失效、添加额外抽查句后使旧回执失效、主动跳过；执行虚构撤权使旧视频消失。另验 220 字页标题、40 次重复长字幕的实际滚轮全文、无当前字幕、完全缺字幕、损坏视频解码失败、重新加载和发起系统播放器备用请求（**未真的启动外部播放器**）。

## 日志与复核

以下文件均相对 `.local/fix09/`，对应 `.exit` 已读回；15 项单测（12+3，零跳过）；相邻 S07 浏览器专项三档、六视图及空题拦截。首次类型检查发现错误调用未导出的重置动作，已改为明确的 store.reset() 并补回归。中间失败日志保留，不作为通过证据。原快照复放硬断言退出 1，明确列出五个失败尺寸。

|命令或操作|日志与 SHA-256|退出码|
|---|---|---:|
|改前实际工作树／同态采集（观察模式）|before.log · `6c905a79c618e4a12f0ad7f823df651dce8a30f0c29927076946849633e57236`|0|
|上卡保留源码重放／同一输入、硬断言|red-assert.log · `5400522c0aeb0bbb64a15e86f972d1121f4e0b7520e31d9eaa0d2295483454da`|1|
|py -3.11 -X utf8 desktop/e2e/native-sample-layout.py after|accepted-browser.log · `196c04a63127fe95aa09434daa89f2c7ab8ba5300c11e570f19b1a67664fc01f`|0|
|vitest run native-sample.test.ts sample-stream.test.ts|unit-final.log · `56ae6c84b2f4e4eb8c939988672f8d7d2cc8fc4b95816ccfdd91f61810644433`|0|
|pnpm --filter @studio/desktop typecheck|final-type.log · `54a57627efd86b3a64ec47927e5109d2837b3f0e820459f3775ce36b1a04b9ec`|0|
|pnpm --filter @studio/desktop exec node e2e/s07-workbench.mjs|s07-browser.log · `34e0a41ad5d6c91ffa92afd9843d5b86771038e6a235162501ab7eb5bb5afdf5`|0|

同态全窗图 `before-宽x高.png` / `after-宽x高.png`；窄窗讲稿 `before-narrow-script.png` / `after-narrow-script.png`，附 `after-fixed-compare.png`、`after-properties.png`、`after-long.png`、`after-gap.png`、`after-empty.png`、`after-broken.png`。低高度真实交互录屏在 `recordings/`。逐图、录屏、原始视频及日志 SHA 清单：`evidence-sha256.txt`，SHA-256 `fc660d6312bd370b21bf3c58e92617e8ca612f70a897ff9965f3bc8a0405d890`。

未跑 W06 真实桌面 WebView2、系统 125%/150%/200% DPI、原生文件关联/系统播放器、真实课件、人工听看与签收；本卡不改变这些结论。续验用同版自用候选及同一无声夹具，先从 1024×640 在 WebView2 确认首屏命中和属性抽屉，再按 W06 逐档记录逻辑/物理尺寸与系统缩放。

---

## 返工第2轮 / 取代关系（FIX-11 交接后的 R10 定向修复）

2026-12-27；原执行配置、HEAD 和隔离环境不变。本轮仅改 `LessonDesk.vue`、`CueEditor.vue`、新增 `property-drawer.test.ts`、扩展 `desktop/e2e/native-sample-layout.py`。保护 FIX-01～11 全部其他修改，未暂存/提交/推送，未改 STATUS。原回执记录历史实测；**本节替代初报的窄窗挂载实现及对应复验结论**，六档代表片功能仍有效且已重跑。

FIX-11 交接发现：既有 resume.test.ts 在 FIX-11 前后均 17/20，其中 Ctrl+S 队列保存、冲突本稿保留、断点重试元信息三个失败，另10个未处理异常；原始日志 `.local/fix09-return/prior-resume.log`（SHA `df0ab69ac7dfc02285c04ba963a4590fd0c2f5f31f3e4bc1426925cd8ed6056b`）。首个警告是 CueEditor 通过 document 查询找不到 Teleport 目标；尤其在内存 DOM 脱离页面、同一渲染周期首次进入讲稿、切换挂载或多个实例时，该 ID 不是可靠的宿主。后续 Vue 更新触及未挂载组件而出现 emitsOptions null。

修复：每个 LessonDesk 实例保持一个真实 dialog 和本实例模板 ref，传实际 HTMLElement 给 CueEditor。ref 未解析时定位至私有、脱离文档的 anchor 并禁用 Teleport（正常 inline）；打开窄窗时转移同一个 Inspector 实例，不重复挂载或查找全局 ID。闭合 dialog 保持 DOM 宿主稳定，取消静态 aria-labelledby ID，保留中文可访问名。宽窄切换及退出原工作台不改变已有稿件。既有 resume.test.ts 未改，不增加任意等待、不 mock Teleport、不跳过测试。对新增的两个同时存在的 detached CueEditor，分别在 ref 初次解析、宽窄来回、一个卸载、第三个重建时断言准确节点归属和同一实例身份。

复验：原 resume.test.ts 20/20、0未处理；六文件联合44/44。受控真实 Edge 用同 SHA 无声6秒夹具、六档同态重新实测18/18初始目标可命中、播放暂停、滚轮切句和键盘同初报；此外实际1024→1280→1024切换，语段属性 Inspector DOM 身份及选中的“分章”页签保持；实际头栏去导入再返回讲稿，旧 Inspector 从 DOM 卸载、创建新的本实例宿主，Esc 恢复当前触发按钮焦点。长字幕、缺轨、损坏视频、抽查范围、跳过、撤权等同初报全过。S07 三档六视图回归通过。

额外完整并行前端未完全通过：241过/1失败/1跳过，唯一失败在 audio-pipeline 的 IPC 调用次数，额外一次 voice_draft_save（非本卡路径）; 同文件单跑12/12，完整串行复验实际为 `Tests  242 passed | 1 skipped (243)`。保留首次并行失败原始日志而不抹掉。未修改 audio-pipeline 断言或保存行为，不能以重跑结果掩盖并发下的额外保存。

|命令或操作|相对 .local/fix09-return/ 日志及 SHA-256|读回退出码|
|---|---|---:|
|原 resume.test.ts（不改断言）|resume.log · `8968166a50b0080167fa7a10f5111d61bacae7653b4175a4abf8e58b4098bd62`|0|
|property-drawer + resume + m1-flow + cue-follow + native-sample + sample-stream|targeted.log · `55e09bcf7a2d71d14c56f21916ca16075bbba9f9f3374ce5eeb8ac608cdc9d8a`|0|
|同上轮6档 Edge，补缩放移动、卸载重挂及焦点|browser.log · `65e8cb14d8c83c562379d66a8b579a3bbdab9c428acda68f95687b2c5bb84d74`|0|
|S07 三档实际页面|s07-browser.log · `ae7a03276b5c09585cc3a73a2cf607dd022c7a01ee42fdfcb469b509f29e9bb7`|0|
|vue-tsc --noEmit|typecheck-final.log · `54a57627efd86b3a64ec47927e5109d2837b3f0e820459f3775ce36b1a04b9ec`|0|
|vitest run（默认并行）|full-front.log · `304668b43625662987db68591f8d9193e14ac0d9d5377d1548efd034b717f11d`|1|
|audio-pipeline.test.ts 单跑|audio-isolated.log · `82ad4463d04ab57326883fc9881ab839e11d39c769c98998b67d06c43a4d1508`|0|
|vitest run --maxWorkers=1 --minWorkers=1|full-front-serial.log · `f2fb6a6c8ea192e1cc2eaf5e37245f839aaaaf6be707ddcafa3a67d2417f73c1`|0|

源码变化及前后 SHA 清单 `.local/fix09-return/source.json`，SHA `cb240918e92c265acdab78e4263df41d4cb8e7f3e270769ae3954b5fe3b2abd8`；六档截图、低宽度录屏、命中和焦点日志、全部原始证据 SHA 清单 `.local/fix09-return/evidence-sha256.txt`，SHA `899f7edc97686ad77e20bde8f60bc298b4370aabf9bc7d706da8a1d6db495874`。未跑真实 WebView2 / 高DPI / 人工核听 / 系统播放器实启，仍按原回执 W06 分层，不补绿。