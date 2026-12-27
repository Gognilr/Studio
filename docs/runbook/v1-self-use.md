# 自用候选：先看状态，再核实物

**适用范围：本人离线使用。** 外部服务默认关闭，没有实单费用；客户分发权和外发数字签名在本轮不适用，并非已经核准。内部正式发布路径保留既有签名／权利检查。现场明确区分：工程可重开 → 媒体已生成 → 本人逐段已核 → 当前材料可签 → 已写出 → 已登记。生成成功不替代后四步；改稿、换声或变更已核材料后不继承旧签收。

|以往容易误解的说法|代码或实物依据|当前正确操作、状态|未证明|
|---|---|---|---|
|每个项目都要导入 PPT、看完样片|IntakeView、NativeSamplePanel；[S08](../studio-v1-plan/receipts/S08.md)|独立配音可直接编辑；代表片可跳过，会标「已跳过，未核听」。试听不属于正式交付。|原 F2 第三句曾硬拒，不能说已成功导出整稿。|
|第二步可让系统自行发材料、自动签|[S07](../studio-v1-plan/receipts/S07.md)、[S11](../studio-v1-plan/receipts/S11.md)|可手动分章、采纳或撤销建议、按来源回原页原句。不使用在线服务也可继续；需要外发时，材料/范围/预算与实际准入各自核对，报价不代表账单。|真实付费服务关闭，不为本机流程开通。四页 F1b 曾遇正式语音硬拒。|
|全课显示进度就代表已核|[S06](../studio-v1-plan/receipts/S06.md)、[S09](../studio-v1-plan/receipts/S09.md)|未知总量不补假 ETA；章节、分段和定位来自当前稿；机检、人听、独立确认、写文件与登记分别看。拒签、旧稿或漏核不继续交付。|虚构录音或自动测试不是本人听看；旧课真实生产验收仍缺。|
|开启常驻后所有试听／全课都会快|[S12](../studio-v1-plan/receipts/S12.md)|四个实验开关默认关闭。三对真实 F1 冷制中位 683.660→369.399 秒；热命中无新增合成反而 63.651→69.769 秒。只比较同候选、同授权的对应输入。|点击至可听、长课峰值、真实讲师音质均不从该数字推出。|
|现有 EXE＝安装版，依赖齐全就能回退|[S03](../studio-v1-plan/receipts/S03.md)、[S10](../studio-v1-plan/receipts/S10.md)、[恢复说明](install.md)|S10 普通 Release 编译非安装；独立恢复目录只能核对副本。缺现版、前版、注册记录或证据即停止。|无真实两版安装／回退实物；不要操作活动安装。|

## 识别界面证据

小／中／大指目标视口 1024×640／1280×720／1440×900。窗口外框、CSS 视口、物理屏幕和系统 DPI 不是同一尺寸。以下是历史局部证据，**不是新冻结候选的前后全量像素验收**。

|组|改前 → 改后可回查|仍缺|
|---|---|---|
|B0 外壳、首页、项目库|[S04](../studio-v1-plan/receipts/S04.md) 的 windows-base → win-visual-v4 为嵌入 WebView2 三档首页/库；另有原生 Tauri Ctrl+S 重开记录。|实体 200%／跨屏、读屏、完整长库。|
|B1 生产与恢复|[S06](../studio-v1-plan/receipts/S06.md) 真实事件、故障路径与受控视口；部分失败状态借助测试显示，不证明成功制造。|新普通 Release 同状态改前／后、长课 ETA、实体低盘。|
|B2 导入、声音与设置|[S05](../studio-v1-plan/receipts/S05.md) 真实嵌入改前三张、改后六张；[S11](../studio-v1-plan/receipts/S11.md) 另验 Office、环回，不能当三个真实服务截图。|所有导入/设置子态和标准用户三档实拍未齐。|
|B3 审稿、样片、配音|[S07](../studio-v1-plan/receipts/S07.md) 三档真实外框对应 999×625、1252×705、1410×883 的编排页面；[S08](../studio-v1-plan/receipts/S08.md) native-old02 → native-after01 是配音态非成功签收。|190 段、实体 IME、完整真实有声 F2 链。|
|B4 复核与交付|[S09](../studio-v1-plan/receipts/S09.md) native-before01 → native-after02 无合格候选；after01 三张同尺寸作废。|本人连续视听、正式签收及全部交付状态新版本实拍。|

## 三种入口不得互换

从获准的隔离工作树根运行，PowerShell 7。只读命令不写安装目录；不要把模拟回执、仓库里的旧日志或现场 DryRun 作为批准。不在真实账户上为测试改用户配置。

1. **源码指纹（只读）**：`python -I -B scripts/candidate_identity.py source`。工作树实际产品源码、未跟踪产品文件、工具链、锁、运行时策略、脚本和测试进入计算；回写文档和历史个人声音文件不作为产品输入。只识别源码，不算构建。
2. **本人普通 Release**：只在获准测试目录、离线依赖已就位、`CARGO_TARGET_DIR` 指向隔离绝对路径时运行 `pwsh -NoProfile -File scripts/build-private-candidate.ps1 -NewOutput <全新目录>`。脚本先后分别取源指纹，保存 EXE 和描述符，打印描述符摘要。接收方从**独立交接记录**取得摘要，再执行 `pwsh -NoProfile -File scripts/private-candidate.ps1 -Descriptor <描述符> -ExpectedSha <交接摘要> -Exe <实际程序> -RuntimeRoot <已就位运行时的安装根>`。复查程序 Windows 版本/字节、独立运行时清单和摘要；不安装、试启、签名、发布或自动信任同目录自报的摘要。未建立独立试启身份时，不启动写入正式用户目录的程序。
3. **完整安装门**：`pwsh -NoProfile -File scripts/verify.ps1 -Gate Full -Fixture Synthetic`。须在准入、断网的隔离 Windows，上游提供安装根、真实前版／现版安装件及独立审查的安装实测摘要；缺任何一项直接非零，不为伪候选启动重型测试。各字段使用 `STUDIO_S13_INSTALL_ROOT/PREVIOUS_INSTALLER/CURRENT_INSTALLER/HANDOFF/HANDOFF_SHA`（分别以 `STUDIO_S13_` 开头）。先只读核安装登记、版本、字节与两版试验日志，再单向执行 G0、G1、UI、Engine、S03 安装实物反查，直接用已核的安装内 FFmpeg 完整解码绑定的虚构 F1 音轨/画面，最后核版；不执行外部 Field。既有签名路径不因为自用范围而放行。Field Approved DryRun 只预演。无安装件时本门不可能通过；不要把第 2 项的 EXE 当成第 3 项的 MSI。

供 S14 只读检查的 `scripts/installed-candidate.ps1` 不构建、不重签、不执行安装器。其独立交接 JSON（schema 1，scope=installed-windows-internal）记录 head/tree，current/previous 的 version/bytes/sha256，exe 的 bytes/sha256；trials 的 clean-install、standard-user-launch、short-course-full-decode、upgrade、rollback、restored-current 各带 exit、current/previous/exe/tree 指纹、同名 .log 与摘要。shortCourse 固定 name=synthetic-short-course.mp4、fixture=F1、实际 bytes/sha256 与 tree/exe；同目录仅提供虚构 F1，不接受真实课件。解码、真实终止、用户交互等结果必须由独立执行者核实，而非仅写 PASS；脚本核实实际注册与实物、验收人的绑定回执，不代签亦不声称重新执行了这些安装交互。正式缺件保留 BLOCKED；S14 原 F2 只针对实际冻结候选另验。
