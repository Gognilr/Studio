# FIX-UI｜最终工程复核后的界面窄修

**结论：B1/B3 本次呈现缺陷已修；B4 真实交付页未验。** 这不是安装版、五步现场、人听或发布签收。云端 GPT‑6.2 Astra medium 执行。未动原主仓、暂存、提交、推送、发布、真实配音、签收或权限。没有调用本机 Codex。

## 来源与交接

独立树 HEAD `f2e72f582ae8f028ef7d22e572512ee8c2dd2bee`。开工逐件核对 642 项交接文件，清单 SHA `d8fa33ee3be1ebfb1bf057b1f20e9df65e3affb1adbe34382757eac693116385`；五份旧 WAV 与历史 ZIP 路径均不存在且不在清单，未读取、复制。基线为 490 项产品源 `bc4c22bca6e75fcad5cce9fba89d3f07f8bc7f9b4df977bf30493c7beb09bc66`。最终 493 项产品源 `fd4b7096bda44cdec9b277f36e7785839bc64b5a040826ab23c2a3cb71ba90a0`。新增三个产品/测试路径。与这一交接基线的逐路径 SHA 在独立树 `.local/evidence/FIX-UI/delta.json`，SHA `60f8997f25b5334d48aeddf83110788e1009f64b0ffa8feb287035f97ae5e864`；`changes.patch` SHA `0290ebf9b9367b9f153b99b88187427c10ad26817275f07ba3b2228baa29810c`，在原合体 git apply --check 退出 0。不得用普通 git diff HEAD 覆盖此前并行卡源码。

|文件（相对 desktop/src）|改动|
|---|---|
|views/ProductionView.vue、App.vue、productionDisplay.ts|去活跃制作面板玻璃/渐变、未知分母伪条与低透明度，突出显示不伪称实际筛除；按键选择/焦点和真实事件不变。统一“需处理”，真实失败原因仍见警告/日志；已知阶段和状态中文显示。未知事件/日志状态不额外显示自由文本，不改诊断包。|
|components/PreviewPlayer/PreviewPlayer.vue、components/PreviewPlayer/pcmPeak.ts、views/LessonDesk.vue|去伪声谱和合成提示扫光；只对当前 WAV 合法 RIFF PCM16 源计算整段绝对峰值（正负采样最大幅度/32768），非扬声器瞬时音量或频谱。源改变立即失效，同源不逐帧重解；静音测得零，演示无音源/坏源/仅有旧相对峰值时“暂无数据”。真实 WaveRail、播放和时码不变。|
|views/AudioOnlyView.vue|中文“选择文本文件”，仍由真正 file input 负责原生选取，取消不改稿，受原 accept/disabled/UTF-8 限制，键盘焦点可见，用户选中并成功后显示上次导入文件名。|
|__tests__/ui-source-peak.test.ts|测静音、±半幅、负满幅、坏头/格式/对齐/截断、样例旧峰值与源切换、暂停和请求播放不产生假值，以及未知日志码的安全显示。|

## 实际验证

- 离线云端 `vue-tsc --noEmit`、`vite build` 最终均 **0**，后者日志 SHA `27508ef867553869e66b92a4b18fbcaf9738266d352223a57dd5f2293f8ce764`。不涉及 Rust/Python 或模型。
- 首轮双 worker Vitest **1**，158 过、2 失败、1 缺夹具跳过。首个失败是独立配音旧测试多观察到一次自动保存；未改草稿存储或其断言，不能断言具体根因。另一项是旧断言要求“实时事件流”，恢复原有效标题，不修改测试。
- 指定 S01 虚构 F1b 与独立输出位置，`vitest run --maxWorkers 1 --minWorkers 1` **0，30 套 161/161，零跳过**，日志 SHA `7227da0da03b7a2f137be688838cd206689e21c6e89c4c605388f8170baa779d`。随后仅收紧未知事件/阶段/状态显示，重作类型/构建及 `vitest run src/__tests__/{ui-source-peak,production-receipts,console-and-waveform}.test.ts --maxWorkers 1 --minWorkers 1` **0，21/21**，日志 SHA `484d06ea4418038e96a81b0975f08c502df5bcb61e26d7e5f34bb49565006dae`。完整161是文字收紧前，未冒称全部最终字节复跑。
- 云机只有失效 Chromium 启动器，没有浏览器实际文件，未把原 `desktop/e2e/workbench.mjs` 报通过。Windows 独立 Edge 真运行：同一虚构数据的前后两份真实 Vue 构建，三档 1024×640、1280×720、1440×900，5种状态（封装失败、未知分母、已知1/4、真实数学PCM半幅样片、首页→独立配音），共 **30 幅**。取证先断言当前标题、状态与可见目标。真实前端组件加受控制作状态，并非真实后端故障或安装版。对未知日志字段的最后收紧不影响这些全部为已知值的样本。没有把旧 S06/S08 截图改标为本轮。
- 本机新目录 `{ISOLATED_FIX_UI}\site\evidence`，`screens.json` SHA `ed8a29ca9e13c2168b152e63a378279a05d47fb0222c59d5051adefc35f9d21c`，逐图记录标题/窗口/摘要。浏览器 Edg/159.0.4402.78 独立临时配置、仅回环静态资源；已退出，临时 profile 数为零。本轮生成的 B1 after-1280-failed.png 经肉眼核对：第2段显示“需处理”、封装失败行具体可见，其他段仍可点。非匹配选择、未知不报数、已知25%、PCM 50% 满幅均经 DOM 断言。45处选定B1文本/背景实际计算，最低对比 **5.49:1**；样本非全产品各状态。contrast.json SHA `06fa2d626472a8e66a0504505de8dd3086d7012a84e40416a1724efa8a3cc487`。
- 首页真实指针命中、鼠标按下/抬起→独立配音；选择器真实键盘焦点、Space产生原生选择器事件、取消不改稿、导入本轮虚构 UTF-8 文件并显示文件名。首轮 simplified Enter CDP 事件未观察到选择器，返回1；后用完整 Space 序列与显式 chooser 事件报告开关返回0。不能据此声称 Enter 或实体键盘实测通过。targeted-v2.mjs SHA `9c90c23b7402518aea66295a0eb78568e506373219bc722b25faa66344b074ba`；日志用的静态文字“Enter”不正确，代码与本回执指明实际按键为 **Space**。
- B4：S09 三幅 real-gated 图实际是“课程工作台/正在读取或保存项目”，不是⑤，且1280改前后同SHA。**证据错页，不据此推断产品坏，也不判通过**。本轮无新合格成片，不绕守卫导航或模拟人工签收。完整⑤、正式安装件现场、实体DPI/读屏、真音频输出、人签均不在本轮。保留S14原F2两次拒绝、机器门禁、其他段复用和正式文件0，不为截图重跑。
