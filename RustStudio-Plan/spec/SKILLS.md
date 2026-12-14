# 技能链实查、修订与移交

2026-12-13　·　本次工作区维护版 v1.1。现有课程和旧包保留，新增 [两套技能快照](../skills-v1.1.zip)。该 ZIP 只含技能、辅助代码和公开字库，不含模型权重、完整配音引擎、录音、人物、课件或成片，不能当 Windows 安装包。

## 入口与版本

| 范围 | 本机位置 | 实际处理 |
|---|---|---|
| 视频维护源 | `project/skills/training-video-producer` | SKILL、恢复说明、运行文档、schema、course、导页、profile 转换、回执检查及包装检查 |
| 配音维护源 | `project/skills/training-voice-producer` | 技能路由、导出步骤和独立的回执核对脚本 |
| 本机 Codex 安装 | `%USERPROFILE%\.codex\skills\` 下两套同名技能 | 修改前比对；本次 11 个新增或变化文件同步，两份目录按 200 个分发文件逐一核对。下次调用使用新目录，已加载旧会话需重新读取 |
| 改前备份与分发摘要 | `project/report/skills_20261213/before/source`、`before/portable-video`、`installed.json` | 含旧版维护源、原通用视频实现副本和当前校验清单。回退按旧目录恢复被改文件；新增脚本先移到备份区，勿删除其它改动 |
| 声音 CLI 源 | `project/offline_voice_app/cli.py`、`project/tools/build_offline_voice_app.py` | 只读核对。前者依赖生成的 speech_engine，后者从视频脚本抽取指定函数且写历史交付位置。勿直接在原目录重跑打包脚本 |
| 历史便携目录和 ZIP | `TrainingVoiceOffline_Windows_CPU_v1.0/TrainingVoiceOffline/`、`project/output/` | 不覆写。便携目录还有同名通用版视频技能和单独 make_profile，逻辑与个人版不同。历史脚本不会自动获得修订 |

**旧包使用提醒**。不要从旧便携包随手复制 make_profile.py，旧实现会把授权写成 true。以本次维护版 scripts 为准。视频用本版 make_profile.py，明确指定 --package 指向实际离线运行环境，输出到全新路径并执行 preflight。原 speaker 与引用应当在授权范围，迁移后重新生成 profile。纯配音仍由原 launch.cmd 提供能力，正式 export 前按新配音技能运行 receipt_guard；绕开此步骤直接用旧包不会得到新增保护。后续产品在 ZK-11、13、21、24 把这些检查固化到 Rust 调度。

## 从用户输入到交付的核对

| 环节 | 发现或风险 | 本轮修订和限制 |
|---|---|---|
| 分流 | 审稿、样片、完整课与纯音频容易混用 | 两套 SKILL 明确输出与停止点。视频/音频工程隔离，未授权不外发 |
| 盘点和导页 | 旧 COM 导出最终退出整个 PowerPoint，可能干扰共享实例；读图未及时关闭 | 维护版只关闭自己打开的快照，去掉全局 Quit，读取页图关闭文件。模拟正常与失败分支通过；真实 Office 共存另验 |
| 讲师桥接 | 旧通用版不检查 READY、逐段核文与实际授权，配置会脱离原始授权状态 | 新脚本核身份、授权、READY、引用归属、核文和 SHA，拒绝覆盖配置。绑定原 speaker.json 路径与摘要。预检与交付重新核对，移动或撤回后拒绝。历史手工配置不带此绑定，仍须核对本人授权 |
| 教学计划 | 在页码和要点 ID 不变时改变讲稿，旧内容审批仍可复用 | 新 init 增加 review_binding=1；新审核需 course_plan_sha256。旧课未绑定记录兼容并警告。不可在旧课上直接删字段降级 |
| 互动和分镜 | 同题两次选项可颠倒；遗漏笔迹触发或缺失时间到渲染才报错 | 提前检查题干、顺序、非空选项、start/anchor、时长和 Windows 设备名。实际位置、答案正确性和教学语义仍需人看 |
| 局部修订 | 空 --ids 可能跑全量，拼错或重复可能静默忽略 | 视频入口拒绝空、重复、未知 ID 和不支持局部的命令。配音旧 CLI 依靠新技能先核对清单，产品需统一强制 |
| 声音与字幕 | 只改读法、参考、语速、词表或讲师，单看 narration 会漏掉过期结果 | 新脚本核对请求缓存键、参考哈希、t2s/vits、音频和对齐键。音频保存完整输入稿，导出前比对 speaker、script 与运行目录，不漏掉其它旧段。两份脚本同字节，更新时必须同步 |
| 渲染与恢复 | 改配音后 director 仍指向旧 WAV。长视频哈希一次读入会占用过多内存 | qc 和 deliver 核对场景顺序及每个音频的实际摘要。文件哈希改分块读。不能由当前 WAV 合格推出旧视频仍有效 |
| 主审与交付 | 仅对报告里出现的媒体逐一比较会漏掉缺章，缺少字幕文件绑定 | 要求媒体覆盖完整、全量解码、SRT 摘要与主审范围、两项连续检查布尔值。拒绝 -O 命令。v1.0 报告没有字幕摘要时必须在副本核对字幕、重跑 qc 并核实主审。对哈希的绑定不等同于内容正确 |
| 技能分发 | 重跑旧脚本可能覆盖个人配置或冲突已安装目录 | 按改前摘要核对后有选择同步，独立打新 ZIP；用 skill-creator quick_validate、包检查、行为测试与安装后复验 |

## 本次验证

- 本机日志 [skills-result](../checks/skills-result.txt)，[源技能场景](../checks/flow-result.txt)。[12 个单元测试](../checks/skills_test.py)、[独立场景回放](../checks/flow_test.py)、[Office 替身](../checks/office_test.ps1) 均可复跑。改前已有错误行为和缺失新模块的输出保留在 `project/report/skills_20261213/before.log`。
- 独立测试使用虚构的 1 页 3 句、合成 PCM、占位模型与手工构造回执。正负样本检查授权、换读法、只重做 s2、词表、参考、模型变化、章节缺失、字幕变化、导演音频和授权撤回。日志内 exit 1 OK 表示该负样本按预期拒绝。只在隔离夹具内制造测试记录。
- 真实 FFmpeg 使用虚构画面、合成测试信号和模拟对齐，渲染代表片与 13.32 秒全片（含标注、板书），实际执行 qc，旧主审被拒绝。未对该测试片签署真实验收。未跑真人克隆、真实 ASR 或实际音频包完整导出。
- 只读回检三页虚构旧课 5 段和 WorkBuddy 进阶 155 段的语音、对齐与导演逐段摘要，通过。没有修改课程或把原本待主审状态改为已完成。未重听这 160 段。
- 两套已安装技能 quick_validate、视频包装检查、环境 preflight、12 测试和集成脚本各自退出 0。新客户端尚未实现。未调用外部模型、未签名或分发。
- 兼容限制：老引擎历史回执缺 BERT、HuBERT、Whisper 全目录内容指纹，默认路径原地替换无法追溯。音频检查拒绝非默认 BERT/HuBERT 路径，更换组件应当用新工程。客户端按 ENGINE 的分层摘要进一步解决。语义审阅、来源真实性、准确发音与主观自然度不能用本轮机械检查证明。

## 在当前开发机复跑

在 RustStudio-Plan 目录运行，Python 使用本机现有环境；加 STUDIO_MEDIA_TEST=1 时需要 FFmpeg、ffprobe、微软雅黑与相应 Python 依赖。脚本使用临时虚构目录，不调用模型和 Office。

```powershell
$py = '../project/runtime/voice_env/Scripts/python.exe'
& $py -B -I -X utf8 checks/skills_test.py
if ($LASTEXITCODE -ne 0) { throw 'skill regression' }
$env:STUDIO_MEDIA_TEST = '1'
& $py -B -I -X utf8 checks/flow_test.py
if ($LASTEXITCODE -ne 0) { throw 'engine regression' }
& ./checks/office_test.ps1
```

解压到其他工作区后，skills_test.py 可传 --root 指向两个技能的共同上级；flow_test.py 接受两个位置参数，依次是视频与配音的 scripts 目录；office_test.ps1 接受 -Scripts 指向视频 scripts。不得将虚构回执带入真实课程。

`skills-v1.1.zip` SHA-256　`D31B6F70EB2295F95A0D73C767048587B361922AB2F8D61301FEAB3B3483CD96`
