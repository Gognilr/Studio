# A　生产与分发审计

> 本文保留 2026-12-26 审核时的观察、数据与目标。原始日志、图册与本机产物未复制到项目。复现条件见 [REPRO](REPRO.md)，新执行结果以 [任务台账](STATUS.md) 及对应回执为准。

**决定　保留源码候选，暂缓生产验收和外发。** 先做内部修复复验。用既有 Windows 运行包真实测试时，章节拼接、中文题卡和发布门禁均已出现可复现失败。优先打通一份有多段备注、有中文题卡的短课，再谈长课体验。当前版本连无题两章路径也在合成阶段失败。

**范围**　2026-12-26，远端 [Gognilr/Studio main](https://github.com/Gognilr/Studio/tree/cf91e592eb51150f78c83bd6bb4365d59101e870) 为 `cf91e592eb51150f78c83bd6bb4365d59101e870`。本地 `f8664dc615124be359244c14aee2b2199f12c266` 仅少 README 更新。远端隔离克隆、Git 跟踪 525 文件，含 desktop 100、crates 78、docs 37（progress 34）。全树建立文件、行数、散列和定义索引，以源码、测试断言、实际执行结果交叉核对。二进制按清单、文件头和哈希检查，未试听预置声音。历史方案只作为期望对照。未覆盖所有操作系统、所有分支或商业合同。

下文 `T/` 代表 `desktop/src-tauri/src/`，`V/` 代表 `desktop/src/`，`C/包名/` 代表 `crates/包名/src/`，`E/` 代表 `engines/TrainingVoiceOffline/`。文件行号均指以上完整 SHA。实测为隔离 Windows 运行记录，静查指代码可达性或风险，未据此签署现场验收。每项的“通过”是未来修复验收标准。

## P1　进入生产或分发前必须处理

### 01　Windows 章节拼接失败，代表片与全课共用该路径　｜实测

**影响**　两章测试、跨版本复用、真实交付三项都在首章失败。在另外两段真实推理结果上调用 `render_course` 也在首章失败，无法形成供复核的 MP4。交付测试尚未走到签收断言，不能把失败归因于签收算法。

**证据**　`C/media/native_render.rs:158–193,448–478,839–882` 把目录规范化后，以相对片段名写拼接清单，再把带 Windows 扩展前缀的绝对清单名交给 FFmpeg。`T/sample_preview.rs:139–145` 和 `T/render_worker.rs:256–282` 汇入该实现。见 原始专项、两段复演、单变量对照。同一程序、中文空格和单引号目录、相同 MKV、相同清单和 `-safe 1`，传入 `\\?\` 前缀时 FFmpeg 查找 `\\unit-000000.mkv`，返回 4294967294。普通绝对路径和清单 basename 均为 0。

**修复**　保留原生侧规范化、重解析点拦截、固定片段名和安全模式。外部进程已设置工作目录，优先传自己生成的相对清单文件名，逐项验证字幕、元数据、输出路径。在包内 FFmpeg 上核对长路径、Unicode 和网络路径策略。

**通过**　同哈希 FFmpeg，原三项和两段复演全过。真实 UI 验证代表片、两章和全片全解码、字幕、章节时间、取消续作和签收拒绝。不能关闭安全模式或跳过媒体测试。

### 02　中文题卡经 Windows 管道解码错误　｜实测

**影响**　普通中文题面在本机直接失败，其他文本还可能解成可显示的错字。含问答的代表片、全课都受影响。

**证据**　`T/render_inputs.rs:525–546` 调用 `C/media/quiz_card.rs:32–47,68–83,175–199,237–245,258–290`。Rust 写 UTF-8 JSON，内嵌 Python 读文本标准输入。本机隔离 Python 默认管道为 GBK。用同一段内嵌渲染器、同字节输入与系统雅黑，题面和答案均返回 1。只加 `-X utf8` 后两者返回 0，分别产生 40,155 和 59,767 字节的 1920×1080 PNG。对照记录

**修复**　显式锁定 UTF-8，或从字节流按 UTF-8 严格读入。保持字符、字体和答案隔离校验，给出题号、具体不支持字符和处理动作。

**通过**　GBK、UTF-8 及另一非中文系统区域重跑原测试。以人工对照或可靠图像基准核对题面、答案、思考停顿、讲评和稀有字。缺字、过密仍须拒绝。

### 03　导入与正式配音的文本契约不一致　｜入口实测＋静查

**影响**　两段普通备注可以保存和核对，制作时才拒绝。较长稿的整句发音替换也可能走到这里才被拦。

**证据**　`C/engine/deck/ooxml.rs:281–295` 以换行合并段落，`V/stores/editor.ts:61–87,570–590` 按 600 字切段保留内部换行。`V/__tests__/resume.test.ts:318–348` 只证明保存。`T/render_inputs.rs:555–575` 把原文交给正式入口，`C/engine/voice.rs:857–878` 拒绝 CR/LF、替读多块或原文超过 120 字。直接调用原函数，双行 9 字与 121 字配短替读均在推理前拒绝。记录

**修复与通过**　原文和来源独立保存，生成时按段落与语义切分，字幕和替读有明确对应，前后端同一预检。覆盖 CRLF、短多段、无备注多行正文、120/121、1800/1801、非基本平面字符和中英文术语。允许的稿从 PPTX 到 SRT 逐段无丢失，拒绝时可就地拆分。

### 04　验收脚本会把真实失败标为通过　｜实测

**影响**　目前绿色回执不能作为放行依据。当前提交未跟踪 `.github/workflows`，外部 CI 状态未知。

**证据**　`scripts/verify.ps1:14–52` 未逐条验证原生命令退出码。实际 G1 内 Rust 清理文件失败、Clippy 两错，最后仍打印 G1 PASS，脚本退出 0。日志 · 退出码。`desktop/package.json:7–11` 的 E2E 仅打印 NOT_RUN 并退出 0。UI、Engine、Full 返回 2，Field 只能演练或拒绝。`Cargo.toml:3–23` 默认成员排除了原生壳。`package.json:5–11` 和 `desktop/package.json:6–11` 的 dev 最终只启动 Vite。

**修复与通过**　每个原生命令即检退出码。未执行必须独立标记且不能合成通过。Windows CI 固定工具链、完整工作区、类型、单测、真实媒体、交互、安装验证分层执行，许可受限资产只在受控机加载。故意让第一、中间、最后一步各失败一次，任何失败均导致总门禁非零且不能产生发布标志。复验 [测试矩阵](WINDOWS.md)。

### 05　缺少可交付安装、升级、回退链　｜实测＋静查

**影响**　空运行时也能收到“核验通过”。仅拷 EXE 或按开发目录复制不能保证在安装版定位到引擎和模型。安装文档中升级、卸载结果目前没有产物证明。

**证据**　`desktop/src-tauri/tauri.conf.json:6–11,28–33` 禁用打包，未声明分包资源映射。`scripts/package.ps1:14–42` 仅查清单与声明是否存在，再提示手动构建。缺运行时对照。`scripts/verify_runtime.py:9–26` 逐行校验清单内文件，未穷举多余文件。`T/lib.rs:258–267,1294–1313` 探测依赖启动目录。生产 `C/engine/voice.rs:38–49,87–133,153–164` 走资源目录及调试回退，仅固定十项，未覆盖 HuBERT、RoBERTa、G2PW、Whisper 等全部权重。`E/app/cli.py:30–45` 正式自检还写引擎根目录。`docs/runbook/install.md:3–15` 的 6 GB 与 `scripts/doctor.ps1:112–124` 工作盘 10 GB 不是双版本容量证明。

**修复与通过**　改为安装根唯一解析、程序包和不可变版本化引擎包分别签名、按版本兼容表切换。完整性、许可证、额外文件、工作卷空间、离线 WebView2 均作为独立门。自检写用户数据区。见 [安装回滚脚本化验收步骤](WINDOWS.md)。无网、无管理员、干净机和受限写权限环境均完成离线首启，升级中断保持旧版可用，有可核验的回退证据。

### 06　预置声音与个人声音的权利范围没有独立落实　｜静查，分发阻断

**影响**　预置项跨进程重新登记，缺少客户分发与撤回凭据。个人旧片经过重新人签可以按回放检查继续交付，若授权仅限内部查看就会越过许可范围。没有证据说明预置音色必然侵权，也未证明桌面能继承旧人签。

**证据**　`resources/voices/presets/presets.json:1–39` 及同目录五个 WAV 共 2,811,236 字节。`T/lib.rs:811–868,950–973,1311–1313` 从资源、启动位置及上级目录找文件，使用 true 和角色标签登记。`V/views/SpeakerSheet.vue:166–178,208–213` 排除预置撤销，个人授权文案为本机用途。`C/engine/speaker.rs:74–140,144–157` 忽略外部授权布尔值且当前进程可撤销。`T/render_inputs.rs:268–282,357–367`、`T/review_delivery.rs:26–46,214–287`、`T/lib.rs:1112–1121` 复核和导出共用回放校验。`V/stores/session.ts:308–313,616–638` 列表迟到还有自动选第一项的时序风险。

**修复与通过**　每个声音分别核对参考音复制、合成、商业输出、再分发、期限和撤回处置，生产只认受信资源清单。无凭据先排除。未匹配时保持未选，持久化撤回标记。普通导入、预置、旧工程、仅回放、延迟列表、在途撤销、跨账户、应用重启、复制和缓存命中组合复验。旧回放无交付权时须拒签发，换声后原片可查范围按合同执行。见 [权利核查](LICENSE-BASELINE.md)。

### 07　模型、编解码器与附带数据的分发证据不能闭合　｜原文核对

**影响**　整包暂不向客户分发。`resources/licenses/THIRD_PARTY_NOTICES.md:3–7` 只要求另行核实，不能代替履约材料。以下均为交付决策，具体渠道及商业许可由权利责任人确认。[逐件许可、原文、版本、文件行号与复验](LICENSE-BASELINE.md)。

| 组件 | 已确认的许可和交付条件 |
|---|---|
| GPT-SoVITS v2 | 代码与两个匹配权重均有 MIT 依据，可附条件分发，保留适用版权和许可。[代码正文](https://raw.githubusercontent.com/RVC-Boss/GPT-SoVITS/main/LICENSE) · [权重卡](https://huggingface.co/lj1995/GPT-SoVITS) |
| 中文 RoBERTa large | 发布者标 Apache-2.0。包内转换件来历未闭合，须补转换记录与变更告知。[发布卡](https://huggingface.co/hfl/chinese-roberta-wwm-ext-large) · [正文](https://raw.githubusercontent.com/ymcui/Chinese-BERT-wwm/master/LICENSE) |
| 中文 HuBERT base | 卡标 MIT，`E/licenses/sources.json:13–16` 为 404。缺对应版权告知和转换件出处，不能放行。[发布卡](https://huggingface.co/TencentGameMate/chinese-hubert-base) · [项目](https://github.com/TencentGameMate/chinese_speech_pretrain) |
| G2PW | 代码与作者模型标 Apache-2.0。还需验证发布 ZIP 解包后的 ONNX 与字典。[代码许可](https://raw.githubusercontent.com/GitYCC/g2pW/master/LICENCE) · [模型卡](https://huggingface.co/YC-Chen/g2pW) |
| Whisper-small | OpenAI 仓和 SYSTRAN 转换卡标 MIT，转换来源 HF 卡标 Apache-2.0。转换权重 SHA 匹配，双轨归属和变更记录齐备后有条件分发。[OpenAI](https://github.com/openai/whisper#license) · [原模型卡](https://huggingface.co/openai/whisper-small) · [SYSTRAN](https://huggingface.co/Systran/faster-whisper-small) |
| Gyan FFmpeg、PyAV | 前者需满足 GPLv3 对应源码义务，后者含 x264/x265，单独查构建与许可依据。分包并不能解决这两项。[FFmpeg 条款](https://github.com/FFmpeg/FFmpeg/blob/master/LICENSE.md) · [GPLv3 第 6 条](https://www.gnu.org/licenses/gpl-3.0.html#section6) |

**修复与通过**　用成品反查逐件来源、版本、哈希、转换、署名、NOTICE、适用源码与音色授权，补齐或剔除未清算项目，另核 fastText、VAD、NLTK、LPIPS、笔画、Python 依赖和系统字库。故意缺一个告知、加入额外 DLL、替换模型、撤销一个声音，交付门均须失败。此轮没有替全部传递依赖或目标市场专利作法律确认。

## P2　功能与一致性缺陷

| 编号与影响 | 文件行号及判定 | 修复与通过标准 |
|---|---|---|
| 08 读音改了语义仍显示已核 | `V/components/CueEditor/CueEditor.vue:402–406,693–706`、`V/stores/editor.ts:677–689,721–738` 允许替读整句仍保留核对。`T/render_inputs.rs:562–574`、`E/app/speech_engine.py:118–127` 按替读比音，原文出字幕。旧媒体本身会失效。 | 对语义替换重新核对。将“不得”改“可以”、10 改 100 均须阻断该段，改速仅重做媒体。 |
| 09 发出后仍可显示“未发送”，取消和过期不透明 | `V/views/IntakeView.vue:190–195`、`V/components/ModelAssistant.vue:45–49,74–111`、`T/model_flow.rs:157–176,193–199,225–267`。先建票再串行发送，票期 300 秒，慢窗可使后续票到期。 | 分别显示授权和账单。先反馈请求中止中，按真实状态更新。慢请求跨 300 秒、取消已送达、缺 usage 后返回①，已发和未知均不能写未发。仅对缺窗重新预览，重试再确认。 |
| 10 无修改保存也可能废掉媒体 | `V/views/LessonDesk.vue:103–110`、`V/stores/editor.ts:383–417,440–457`、`C/store/lib.rs:486–495,517–523` 无改稿快捷保存仍可增序号。`V/stores/production.ts:90–122`、`V/stores/sample.ts:13–30` 依序号失效。 | 稳定且无待补编排时直接返回。连续保存三次序号不变，真实修改照常失效，编排失败仍能补存。 |
| 11 代表片状态和音轨互相误导 | `V/App.vue:319–352,425–443`、`V/views/LessonDesk.vue:249–277,346`、`V/components/PreviewPlayer/NativeSamplePanel.vue:7–39`。生成按钮实际切页，能跳过，改自选范围旧片仍可见。`V/stores/previewAudio.ts:54–56,164–178` 与 `C/engine/voice.rs:854–856` 有并发争用。 | 先明确生成或跳过，后者不记完成。改变抽样范围标旧片，后端仍验原范围。试听未完启动全课时排队或明确停止。只试听第二句应播第二句。 |
| 12 真实新课分章和回原句入口不足 | `V/stores/editor.ts:570–595` 新稿 chapter=1，`V/components/TeachingPlan.vue:39` 为建议，`V/stores/teachingActions.ts:55` 沿用已有分章。`V/views/ReviewView.vue:102–155,189–235` 回原句在演示分支。 | 提供章节起点与真实复核回跳。四页课从 UI 建两章，第 3 页回句修订，核对新字幕、原交付不变和旧签收失效。 |
| 13 Office 导页失败原因丢失，PNG 补错难回退 | `T/lib.rs:624–681` 丢弃标准错误，120 秒超时。`T/project/images.rs:14–15,71–105,117–139,189–252` 预览和制作取信不同。`V/stores/session.ts:448–495` 只让缺图页补图。 | 预览先验索引，按页可替换、回退、重审。真实错页、损坏、超限和缺 Office 均可恢复，见下节。 |
| 14 进度失真，失败段易误判 | `V/views/ProductionView.vue:148–219,372–381` 未知时绘约 28% 圆弧，阻塞固定 10%。`T/render_worker.rs:263–282,345–375` 阶段重计，失败统一 completion、无段 ID。 | 禁止伪造占比。阶段、段号、百分比、ETA 使用同一事件源。语音失败不能显示视频完成，质检未通过不得报全课 100%。见 [B](UI-ACCEPTANCE.md)。 |
| 15 崩溃可重开，但恢复能力可静默丢失 | `T/native_checkpoint.rs:52–68,204–226` 保存返回布尔而调用未处理，`T/render_worker.rs:371–388` 在成功事件后持久化。`V/App.vue:458–468` 依赖 beforeunload，`V/views/AudioOnlyView.vue:33–49` 单独有原生关闭保护。 | 明确区分本次可用和可重开，失败给重试。禁止写检查点、窗口关闭、任务管理器结束、关机重开均不冒认已续作。课程编辑与独立配音共用原生关闭确认。 |
| 16 复核契约分层不齐 | `V/__tests__/production-receipts.test.ts:114–143` 三段与两 ID 仍过模拟。`T/delivery.rs:122–143` 真机更严。`T/review_delivery.rs:194–211,247–266` 双声明为真，`C/export/lib.rs:288–309,403–415` 库未独立要求。 | 三层统一有序场景、姓名、连续听看与媒体摘要。漏段、重复、撤回声明均不得落盘。没有证据显示当前桌面可以直接跳签。 |
| 17 长课盘满、残留和卡死 | `C/jobs/graph.rs:34–50,63–90` 估算未接入 `T/render_worker.rs:151–191,251–283`。`T/render_inputs.rs:507–515,597–598,689–693` 留原生中间件。`C/engine/voice.rs:803–844` 保护回执但 WAV 明文。`C/media/native_render.rs:213–232` 同步等外部工具，无该调用级超时。 | 按实际卷预留空间、限额、清理与故障超时。满盘、进程挂起和撤权时保留原交付、不给成功，能清未交付音频。先定保留策略再用私人课。 |
| 18 真实桌面默认门禁不稳定 | `crates/models/src/dispatch/tests.rs:269–278` 在关池后删测试库，Windows 错误 32。G1 复现，同一二进制单项重跑 10 次有 1 次同处失败。证据 | 查清句柄释放，限定等待并保留失败证据。冷、热与并发各连续跑，残留锁必须可诊断。该错误发生在清理阶段，不能据此判账本错误。 |

## P3　效率与日常操作

| 编号与影响 | 证据 | 修复与通过标准 |
|---|---|---|
| 19 复核读取量随段数放大 | `T/review_delivery.rs:348–355,365–389`、`T/delivery.rs:122–143`、`C/export/lib.rs:226–253,265–277` 每次取帧前后读取整包。155 段依次展开至少触发 310 次逻辑全包校验，不能等同物理磁盘读取。 | 以本机只读句柄和文件身份维护稳定候选，切段只读取必要片段，签收和交付前再全验。测首帧和 P95，替换文件仍拒签。 |
| 20 复用代价高 | `T/render_inputs.rs:551–574` 将整单元作为语音缓存范围。`C/engine/voice.rs:697–724,774–801,895–912` 先核运行时再扫最多一万个缓存项。 | TTS、字幕、画面和封装分层建键。安装后受保护的文件身份租约和索引替代反复遍历。逐一改锁、语速、图片、章节，记录每段推理次数和命中原因。 |
| 21 诊断和设置不能帮助定位 | `C/export/diagnostics.rs:10–43` 状态白名单值得保留。`T/render_worker.rs:396–404` 常把详细错误压成泛化文案。`V/views/IntakeView.vue:262–281` 术语、目录与 `T/render_inputs.rs:562–574`、`V/stores/production.ts:406–425` 实际行为有差距。 | 保留白名单，附错误码、组件版本、阶段、匿名关联号、修复动作。区分模型参考术语和本地发音词表，正式导出显示原生选择位置。检查压缩包无原稿、密钥、录音、绝对路径。 |

## Office 的决策

**保留 PowerPoint 作为首选静态导页器。** 原件先经 `C/engine/deck.rs:110–136,179–209,223–295` 验证与快照，再按 `C/engine/deck/ooxml.rs:275–298` 解析文字。`adapters/office/export_slides.ps1:17–39,52–68` 核对总页、逻辑顺序和 SlideID，按比例约束在 1920×1080 内。4∶3 输出 1440×1080，保留隐藏页，只关闭本次文稿。`T/project/images.rs:231–232` 明确静态化。预检仅查 COM 注册，不能证明许可激活、字体、受保护视图、弹窗、动画或 OLE 呈现。[Microsoft 的 Slide.Export 定义](https://learn.microsoft.com/en-us/office/vba/api/powerpoint.slide.export)

**替代路径分层。** 同版 PowerPoint 预先导出的逐页 PNG 可以有相同像素质量。落差在页序、隐藏页、来源、比例、批量替换和人工成本。普通 PNG 不能还原动画、备注或语义。目前仍须先有 PPTX，8 MiB／页和 64 MiB／课限制大课。优先新增受信设备制作的页图包，绑定原件 SHA、逻辑页、SlideID、尺寸、渲染器版本、缺字体告警和逐图 SHA，导入前看差异。无 Office 时再评估教师确认的 PDF 静态快照。LibreOffice 仅作为可选离线备选，先做独立配置、超时和金样差异试验。其命令行支持无界面转换，保真度需要产品自行证明。[官方参数](https://help.libreoffice.org/latest/en-US/text/shared/guide/start_parameters.html)

**验收**　按 [W03](WINDOWS.md) 跑新旧版 Office、无 Office、繁简字体、复杂图表、SmartArt、分组、透明、公式、隐藏页、动画与空备注。每页比对原应用静态基准，关键字、数字、图例和裁切零误差为我的放行要求。任何不确定页显式人工核对。