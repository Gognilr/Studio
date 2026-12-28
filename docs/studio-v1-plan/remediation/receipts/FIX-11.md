# FIX-11 · 交付文件、回执与历史登记（R14 / S09）

工程修复已交还；**非全课、真人 W09 或整体验收通过**。派发配置 GPT-6.2 Astra / medium；Windows 隔离开发副本，无本机 Codex CLI/模型。HEAD `d87085cd395235f4e487dfd0e42bc94093b3a2b1`，保留 FIX-01～10 全部未提交变化。12 个生产/测试文件前后摘要 `.local/fix11/source.json`（696089db840efb16b2a8bfc54282047dcb5556f01d86bc5f43059a28fae23189）；独立差异 `delta.patch`（68f5d51256bca44874edabb53e922922ac05c33f113fc387dbb9ec710bd16fff）。未改 STATUS、未暂存/提交/推送/部署。

## 复现与结果
虚构项目走任务预检、机检、受控播放、逐段勾选、受控主审、选择目录 A 和二次确认。复用异常 IPC：j-1/qc-1 签收 course.mp4 / course.srt；返回 B、仅 lesson.mp4、未登记。改前错误完成；改后拒绝、提示核对，不重复写出。**不证明原生曾写错文件。**

|条件|实际行为与层级|
|---|---|
|签收、实物、历史|项目/修订/草稿、任务、QC、审阅人、媒体摘要、预检目录和实际另存名、时间、文件集合逐层匹配。必要 course.mp4 / course.srt、签收的对应分章、字节与 SHA-256 一一核对；另加 review.json，delivery-index.json 不纳入自身。原生必须明确 files_verified；完成前独立查实际历史，核对稿件、另存名、时间、媒体摘要与文件。缺失、重复、错误或迟到都不显示完成。前端受控，实盘另测。|
|选择与另存|A 或 B 各自作为有效选择、Windows 分隔符和扩展路径前缀、常规名称、_v2 / _v22、分章/合法回执与次序差异通过。返回另一个父目录即使同名也拒绝。已有目录原生不覆盖。|
|已写出但历史失败|最终移动前本机库先保存原范围和不可逆的目标/索引指纹，不写路径，不登记交付。移动后重读索引原始字节及所有文件，未经核实不宣称完成。实物正确但历史失败提供单独补记；重开项目可从“查看导出历史”选原交付目录核对补记，不写媒体，不恢复签收、任务或声音权限。|
|错目录、缺失、同名、中断、重复|真实临时目录 / SQLite：移动前中断无实物拒绝恢复；发布后注入真实表错误、关闭并重开，错父目录即使完整复制也拒绝，错稿/改变或缺失文件拒绝。还原正确目录后补两次仅 1 行，主文件字节及修改时间不变。|
|签后换稿/许可|保留发布前两阶段原生签署、机检、声音用途与版本审查。已签源文件变化/旧审批拒绝。前端版本切换屏蔽迟到登记；本卡没有独立重复真人撤权全流程，不能继承 S09 现场签收。|

## 证据
命令及输出摘要 `.local/fix11/evidence.json`（6d57a6eb633f98582e0fd8d3373915af163beecbcb3209c528d789c3f6c34500）；日志与退出码均在该目录 `<标识>.log/.exit`。真实媒体专测的 FFmpeg/FFprobe 为本机现有二进制，均逐一比对候选清单（09948d4c… / a6618e99…），不使用私人材料。

|标识|退出|执行/失败/忽略|日志 SHA-256|
|---|---:|---|---|
| before | 1 | 旧版 1 失败、9 未选（错误完成 true） | 61220b2b053a858040b008e479a2e07df12ded29207f8ce5f8db7cd43a2eb7a9 |
| matrix-final | 0 | 33+3+5 = 41 通过，0 失败/忽略 | a626c97300e0dc935b58c2cfd099475b3918dc4c214d6da89b35d84871dacd56 |
| type-final | 0 | vue-tsc 通过 | 54a57627efd86b3a64ec47927e5109d2837b3f0e820459f3775ce36b1a04b9ec |
| native-final | 0 | 5 通过、1 原定忽略的 155 段文件租约基准、28 过滤 | 441d21e4a3bee4830ce118ce31aa8bab142a9e59b434faee3ff2dfd67010b1b8 |
| store | 0 | 1 通过，5 过滤 | dac4db07ecb7f465d38fa2824158cd7deb60dc4f215a3754c7c4e8d16cda230d |
| export | 0 | 6 通过，0 失败/忽略 | e828d682919ae9dc8e0052dc07e8110134e200459d9d576ec029f9635119ff6d |
| media | 0 | 实际 FFmpeg 输出、测试回执和文件写出 1 通过，不是真人签收 | 6374b08b03550ea8bb5b2dfd61d819114f8401b231fdaaea601beb82de0cae8a |
| frozen-before | 0 | Edge 异常目录 B/仅 lesson.mp4 仍错误完成 | db17c9a7d12f97acef026dce1987fdb4b82599ca0ec771b211207e7fc554f9c6 |
| frozen-after | 0 | Edge 不完成，提示核对，只有关闭按钮 | 5f4594dcabde0087cf87a28bf71e9bc8d2c789db02478443f2b3b30578d6ca29 |
| allfront | 1 | 阶段全量 234 过、3 败、1 跳过；10 未处理异常。之后增加本卡案例及原生文件复核分层，不宣称全量绿 | 15dbf4ef00a4509f024851346e4f049766006e4ac131d297bc357fcbb2c52670 |
| baseline-complete | 1 | 改前对照独跑 17 过、3 败；10 未处理异常 | 0d7802edb72dee71a3fca64162fb8e289a672802725acda57daf1b75eee39e2a |
| resume-after | 1 | 改后独跑也为 17 过、3 败；10 未处理异常 | df0ab69ac7dfc02285c04ba963a4590fd0c2f5f31f3e4bc1426925cd8ed6056b |
| reverse-final | 0 | 仅检查可逆，不实际撤回 | e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855 |
| check-final | 0 | 空白检查通过 | 246344eb3fe730c7c2cbb9c37bb19d0ba48b92ae73ac5bbc7c4c2c5cc30f2a52 |

界面证据：同一“导出真实交付包”弹窗、同一步二次确认，Edge 1280×720、DPR 1，原生目录/播放/主审 IPC 为测试夹具。`before-dialog.png` ba2915ac66c2504f16ac0bd1b4d2b59a820373cddd0abf9c01fdf53f0aba4b62；`after-dialog.png` 9e0c060cbb47b9dce7037fbd9629814864b6834410ed1f1e111e4414fa9a6223。旧图显示错误目录 B 和 lesson.mp4，新图“写出结果待核对”，仅关闭。非 WebView2、非真人、未验证实体 DPI/屏幕阅读器/完整键盘路径。采集曾因 Python 缺 Playwright、并行 Vite 端口/缓存及导航超时而失败；有效证据仅为 frozen-before/after 串行、独立缓存对照。

## 未验与交接
- 阶段全量保留 3 个 resume 失败。用 FIX-10 后 / FIX-11 前真实文件对照（四个被本卡修改的前端生产文件从 HEAD + 已冻结增量还原，对清单 SHA），改前独跑和改后独跑完全相同：17 过/3 败、10 未处理。首条 Vue 告警为紧凑讲稿 CueEditor 装载找不到 Teleport 目标 #lesson-property-body，随后更新报 emitsOptions 为 null；三个失败分别为打开原稿后排队保存、冲突保稿、仅重试编辑器元信息。不是并发特有，也不是新增补登记 IPC。交总调度回开所属界面卡 / FIX-13；原日志不覆盖。搭建对照时两次缺策略 JSON 导致零用例收集，不作测试证据。
- 未验真实完整课、现场真人连续听看后的 W09 和实际签收再交付，未制造真实断电/物理磁盘耗尽。恢复实测是临时真实文件、真实 SQLite 错误、关闭重开；未保存恢复指纹的旧版本目录不凭其名称或索引直接登记。历史不是当前版本的签收或授权。
- 撤回仅按本卡独立差异/逐文件摘要复核，保留前十卡工作、项目、媒体、授权与历史。新增本地核对表不授予任何制作/签署能力，不删除数据库或旧交付。

## FIX-13 A 门禁反馈后二轮（后续集成候选）
原始 G0/G1 负证据原样保留，SHA-256 分别 592b45b407b5bf042339f59159fe4ccef53d5dd0f4572aa9d9af161e627b7788 / 34ba3f0fc056fe795dec99e1247f1f624b46d7ddf71f1c4b3ea95454d1ce754d，原门禁均 exit 1；原 G1 Clippy 子项 exit 101。二轮开始时 FIX-06 新诊断已经交接，原 G0 七个文件中 lib.rs 已规范化。重新观察 cargo fmt check 六个文件不通过。cargo fmt --all 实际只规范化六个已动文件，包括模块声明排序、换行、空白、格式器合法逗号；review_delivery::register_verified 将已借用的 proof 直接传 publication_prepared，不改变检查。首次同 G1 Clippy 原命令另发现新集成的 synthesize_controlled 私有函数 8/7 参数：将独立配音专属 readings/diagnostic 合并为 StandaloneControls，两字段及五个调用点逐项保持原值，默认均 None；未改请求、审核、护栏、授权、作用域或错误诊断行为，也未使用 allow/减弱 -D warnings。六个格式路径另加 voice.rs，合计七个 Rust 源文件，未修改其他产品输入；逐文件原始/现有字节摘要与规范化前后独立差异分别在 .local/fix11/round2/format-files.json (68e3afce8b5a17d5c9de6c43506e304bed4a4e5485f8e548945ebaf4915b80a4) 与 format-delta.patch (a3c398080df12cf9e0712981472ed8223076bb4ba706c770aec2924a6c6f0e28)。

候选 HEAD d87085cd395235f4e487dfd0e42bc94093b3a2b1，507 项产品输入 tree SHA-256 713c2890f795bde6202306d443a08d1d888f73f838936dd285927c99f77d17d6。原始日志与 .exit 均在 .local/fix11/round2，逐条完整命令见 commands.json（5a3e4c9c64782741b614eff55b4ffb44dc84a38b4ed566a989359bf894a99717）。

|标识|退出|范围|日志 SHA-256|
|---|---:|---|---|
| fmt-before | 1 | 当前集成前置候选六个源文件格式未通过 | fbe88349b78c4fc5743900f4a00c2b5ad27a89af9b7fa4d643045b221548235a |
| fmt | 0 | 规范化；未触碰其他路径 | e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855 |
| fmt-after | 0 | 通过 | e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855 |
| clippy | 101 | 修复原 needless_borrow 后发现 FIX-06 新 too_many_arguments（8/7） | 6e909d0901ea54594f1a68b27d7c657313e77dffb892cc8a496b3c04a70cd06d |
| fmt2 | 0 | 新局部参数归组后格式化 | e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855 |
| fmt-final | 0 | 通过 | e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855 |
| clippy-final | 0 | 通过，不屏蔽规则 | 966c104e89d8d3a11853bccb31f786a5b51af09c2ce19a60aaf1b56ab8743ed2 |
| recovery | 0 | 真实文件+SQLite 恢复专项 | 4882f9db18fdc5f0ba81fdad4434163472864d2bc92b8707aec810c6253824f3 |
| diagnostic | 0 | FIX-06 诊断守卫专项 | d2f4ec02245fdd9f71574f375c0bb742ef05121fbd8a631bf95103b8e2a7b1fe |

不冒称 G0/G1 整套、Engine、模型运行或最终验收重新通过；只交回已解除的门禁子项与专项回归。未改 STATUS，未暂存、提交、推送。
