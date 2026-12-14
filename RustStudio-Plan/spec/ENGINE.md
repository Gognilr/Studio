# 开发契约　Rust 桌面端与本地制作引擎

本文件是待实现接口。现有命令行在第 5 节单列，不要假定已经支持 RPC、并行写、原生取消或实时百分比。代码路径以拟建 Studio/ 为根。协议版本 1，Rust 内部强类型，跨进程 JSON 使用 snake_case，UTF-8，无 NaN/Infinity，禁止未知控制字段。时间戳 UTC RFC3339，界面按本机时区显示；持久进度和编辑时间整数毫秒，传旧引擎才换秒。所有摘要 SHA-256 小写十六进制。

## 1　项目、版本和迁移

- 应用数据位于 Windows 当前用户 LocalAppData 下的独立目录，存 library.sqlite、脱敏日志、配置和版本化运行环境索引。数据根首次可改，课程目录用随机 UUID。不得写安装目录或原件同级路径。引擎、讲师、工程、导出各自授权，不跨根引用私人文件。
- `<id>/project.json` 保存 schema_version、id、title、active_revision、last_good_revision、source_sha256、时间和相对路径。`sources/<sha>/` 为只读原件。`versions/<rev>/` 存 draft.json、由 Rust 映射的 course.json、inventory.json、source/training.pptx、slides/、voice/、subtitle/、render/、report/、output/、director.json、manifest.json。`jobs/<job_id>/` 记录快照、诊断和日志。`exports/<export_id>/` 只含可交付文件与清单。引擎副本路径尽量短。
- 草稿编辑带 base_revision 与 draft_seq 递增，写同卷临时文件、同步、原子替换后更新索引。文字输入防抖 500ms，切页、运行、关闭前显式 flush。撤销在当前草稿内，切换历史版另建副本。冻结计划后任何改动建立新草稿。已完成版本不可原地覆盖。外部 changed 文件或旧 UI 递交返回 REVISION_CONFLICT。多窗口至多一写，其余只读。生产锁以项目+版本区分，旧版正在执行时可编辑新稿，迟到事件不覆盖新稿。
- 计划工程与运行状态分离。draft.json 为可编辑事实，输出给引擎的 course.json 为最终字节快照。SQLite 事务保存命令、作业、事件和当前指针；真实文件和摘要决定产物可用性。跨文件与 DB 不假定原子提交，先落 staging，写 receipt，再提交索引。崩溃后核验 staging 与 journal，回滚指针或接续最后合法版本。不要用硬链接共用可能被 FFmpeg 覆写的结果。
- 启动检查 DB 版本、文件清单及中断作业。迁移前备份 DB 与项目索引，失败回滚并只读打开，遇到更高版本拒绝降级写。导入旧课只读扫描，拒绝使用导入的程序路径、密钥或旧权限。新目录重绑本机讲师、runtime、字体，显示可迁移范围。识别 v3 旧网安专用结构和通用 course.json 两条路径，前者优先只读归档。原始课不运行 validate。

### 最小表与约束

| 表 | 主键、字段与关键约束 |
|---|---|
| projects | id PK，title，root_ref UNIQUE，source_sha，active_rev，last_good_rev，last_step，last_unit，updated_at，archived_at |
| revisions | (project_id,rev) PK，parent_rev，draft_seq，source_sha，plan_sha，speaker_rev，engine_sha，state，created_at |
| speakers / speaker_revs | speaker_id，rev，identity_ref，consent_state，consent_source_ref，reference_manifest_sha，updated_at；文件权限归当前用户，撤权保留审计标记 |
| services | id，provider，base_url，model_id，capabilities_json，credential_ref，rate_limit，budget_config，enabled。禁止明文 Key |
| jobs | id PK，project_id，rev，kind，state，attempt，dedup_key UNIQUE，cancel_mode，last_seq，error_code，started_at，ended_at |
| job_units | (job_id,stage,unit_id,attempt) PK，ord，input_sha，output_sha，state，relative_receipt，reason |
| events | (job_id,seq) PK，revision，event_type，safe_payload，created_at。索引项目、状态、时间，终态只提交一次 |
| artifacts | id，project_id，rev，role，unit_id，input_sha，file_sha，relative_path，bytes，state。外键约束版本 |
| reviews | id，project_id，rev，kind，target_id，target_sha，coverage_json，basis，outcome，listened，watched，created_at。历史不可改写 |
| calls | id，service_id，project_id，rev，scope_sha，prompt_rev，request_sha，provider_request_id，attempt，usage_json，cost_micros，currency，status。未知费用为 NULL |
| exports | id，project_id，rev，manifest_sha，dest_ref，state，finished_at；索引 job/rev，写时检查文件冲突 |

启用外键、事务和 busy timeout。本机库可用 WAL。写入经单一应用服务，不允许 UI 直接发 SQL。按已提交事件重建视图，重建不产生外部调用。应用日志默认只存 ID、耗时、错误码和摘要，不写备注、请求正文、声音提示文字、凭据与绝对私有路径。

## 2　Tauri 边界

前端只能调用具名命令。系统文件选择或拖放在 Rust 侧注册短时、限用途的 file_ref。将外部路径规范化后校验目录权、重解析点、文件类型与大小。UI 只看显示名、项目内相对资源 ID，不能直接给出可执行文件名、任意读写路径、原始 SQL、shell 或任意 URL。仅本地打包资源可用 IPC。设置 CSP，关闭不必要插件和远程导航。导入的文字当纯文本显示。正式构建不启用测试桥。

```json
{"v":1,"request_id":"id-1","project_id":"project-1","base_revision":3,"draft_seq":8,"body":{"unit_id":"p02_02","changes":{"tts_input":"诶爱"}}}
```

上述 ID 为示例简写，工程、作业和请求使用 UUID。响应 `{ok:true,data,revision,draft_seq}` 或 `{ok:false,error:{code,stage,retryable,page,unit_id,message,action,trace_id}}`，可空字段明确为 null。长任务立即返回 job_id 和快照。命令去重键为调用者本次 request_id，重放同请求返回原结果，不二次运行。同一 ID 不同内容返回冲突。读取命令省略版本写锁字段。

| 命令 | 入参 body | 主要结果 |
|---|---|---|
| runtime_probe / choose_resource | kind 或 purpose，文件选择在 Rust 层 | 版本、可用能力与修复入口 / file_ref |
| project_list / project_open / project_create / project_fork | filter / id / input_ref、root_ref / from_revision | 项目摘要或带版本的快照，导入 job |
| deck_inspect / slides_import | source_ref / image_refs、expected_pages | inventory、缺口、页图和哈希 |
| draft_patch / draft_flush / draft_freeze | unit_id、白名单 changes / seq / reviewed_digest | 新 seq 或不可变 rev；冲突不得覆盖 |
| speaker_list / speaker_enrol / speaker_approve / speaker_revoke | refs、权属依据 / speaker_id、参考摘要、核文 / id | 可用角色、状态与版本，未核准不可生成 |
| service_save / service_probe / scope_preview / scope_confirm | provider、凭据操作 / service_id / pages、mode / scope_sha、budget | 脱敏配置、测试结果、实际发送预览、一次任务授权 |
| director_propose / proposal_apply | scope_id、stage、page_ids / suggestion_id、hunk_ids、base_digest | 只读建议、差异和受影响单元 |
| review_record / review_list | kind、target_id、target_sha、basis、coverage、flags / filters | 最新有效审阅与缺口 |
| job_start / job_control / job_snapshot / job_events | kind、unit_ids、revision / job_id、action / id / id、after_seq | 接收的 job、当前状态、缺失事件 |
| media_open / issue_locate | artifact_id / issue_id | 本机只读资源句柄、时长、波形，或 page、unit、time_ms |
| export_preview / export_write | revision、roles、dest_ref、rename_policy | 清单预览 / 独立导出 job 与 receipt |

WebView 媒体按授权资源 ID 映射，校验版本与类型，支持 byte-range、seek 和吊销。禁止开放整个素材目录，禁止经 IPC 传整部视频的 Base64。保存 Key 为单向写入，编辑时只返回是否已配置。禁止把供应商命令数据变成本地路径。诊断包由用户选择保存。

## 3　作业与恢复

课程主阶段为 intake → script → sample → produce → review → delivered。draft、sample、export 是不同产物。回看 UI 不改变课程状态。任务状态机如下。

```text
queued → running → succeeded
              ↘ waiting_review → queued（实际复核或修复）
              ↘ pausing → paused → queued
              ↘ cancelling → cancelled
              ↘ failed / interrupted → queued（新 attempt）
```

- UI 订阅 `studio://job`。例 `{"v":1,"job_id":"j1","project_id":"p1","revision":3,"seq":17,"stage":"voice","status":"running","unit_id":"p02_02","done":4,"total":15,"event":"unit_ready","at_ms":4200}`。seq 单调递增，先持久化再发送。重复丢弃，有缺口调 job_events，重开调 snapshot。阶段聚合只计已验证的不同单元，未知总量显示阶段。用户取消后迟到结果进隔离区，不改变有效版本。
- 一个版本同时仅一个引擎写者。初始 CPU 重任务全局并发 1，Office 串行，模型网络每服务默认 1，轻量 UI 不受限。先按完整阶段或小批次串行；若旧 CLI 不支持单段安全停，明确「本批完成后暂停」。不得用挂起线程伪装暂停。子进程按 Windows Job Object 或等效受控进程组回收，只管自己创建的进程。Office 可能共用进程，绝不按进程名结束。
- 收到暂停不再派新批；取消先请求协作退出，超时后仅收回自有子树，隔离半成品。关机或崩溃后 running 转 interrupted，核对每个输入指纹、产物摘要、锁所有权及磁盘空间后重排。未决云端消耗标为 unknown，不自动重发。子进程 stderr 限长、脱敏，stdout 独立读，避免管道阻塞。所有异常统一返回可恢复操作。
- 生产固定执行图：环境检查 → 快照与导页 → 完整计划与真实内容复核 → validate → 所选 voice → 所选 align → 语音疑点 → 样片 render --ids → 全课 voice/align 补齐 → 疑点复核 → 全量 render → qc → 成片主审 → deliver → 独立导出。纯配音单独执行，见第 5 节。空集合不得转换成全量运行。严重错误终止所属作业，独立项目可以继续。

## 4　缓存与失效

产品外层为每层构造版本化稳定序列化输入摘要。源文件和旧引擎的 course_plan_sha256 永远按实际字节计算。外层缓存未命中时在新的 staging 中只放有效上游，不能让旧引擎命中内部过期文件。无可信基线视为待重做。引擎所有产物经文件存在、长度、格式、哈希和回执关联检查后才能复用。

| 输入变化 | 最早重算 | 后续失效 |
|---|---|---|
| 原 PPT、导页、字体与版式 | intake 或该页坐标审阅 | 受影响内容、图片、标注、成片和审核 |
| 仅章节名、顺序 | 计划核验、章节元数据 | 重组章节、完整视频、质检、交付 |
| 核心点、讲稿、读法 | 复核差异。配音比较实际 tts_input 或 narration | 语音、对齐、标注时间和选择性重画、重组、复核 |
| 讲师、授权、参考、种子、语速、TTS 参数或组件 | 授权撤回阻断；其他按受影响段 voice | 对齐、听审、相关镜头、合成及验收 |
| Whisper、对齐器、重点词与保护词 | align，旧实现全局词表要全课对齐 | 相关字幕、画面及下游 |
| 笔迹、板书、停顿或思考时长 | scene 预检与局部重画 | 全局时间轴、章节及完整视频、机检与主审，保留有效音频 |
| 只改导出目录 | export | 不重新调用模型或合成 |
| 重做后 WAV 字节变化而稿相同 | 核对 director 场景摘要 | 过期镜头及合成、机检和主审失效 |

外层 engine_sha 按配音、对齐、渲染三个子指纹分开计算，包括脚本版本、完整运行时/依赖锁、权重清单（t2s、vits、BERT、HuBERT、Whisper）、参考音频和核文、字体/字库、FFmpeg、参数及版本。manifest 缺失、文件被替换均不得凭旧报表直接继续。

## 5　引擎适配与现有命令

本机维护源是 `project/skills/training-video-producer/scripts/`。开发机可使用 `project/runtime/voice_env/Scripts/python.exe`，安装版经引擎清单解析，不能硬编码 E 盘。视频执行器与独立音频包不是同一个 CLI。视频运行 `python -B -X utf8 course.py <command> ...`，不使用 -O。参数始终分开传进程，cwd 指定本次隔离目录。路径和课件素材只来自受信元数据。无 Python 系统依赖的目标需要验证私有运行时能够加载 pen、PIL、FFmpeg 等。

| 入口及实参 | 可认定的结果 | 风险与适配动作 |
|---|---|---|
| preflight --profile P | JSON preflight=PASSED，检查路径、授权、参考文件和字幕滤镜 | 未证明能跑推理/编码，另做小样。首次尚未录音可先读 PPT 文本 |
| init --ppt F --out R --profile P | COURSE_INITIALIZED，inventory.json，source/training.pptx，初始 course.json，report/source_readback.md | 仅新空目录。此时 chapters/core_items/units 为空。先用本机受管 profile 路径，绑定后再冻结。无讲师时仅做读取或用独立解析器 |
| export_slides.ps1 -Course R 或导入图片后 normalize-slides --out R | slides/slide_001.png 起，1920×1080，每页一张，核对联系图 | v1.0 导出脚本 finally 会 Quit，维护版已移除这条调用。新适配器只关闭自建文档，验证共享实例，回退手动导页。手动小图不要假定会被放大 |
| validate --out R | report/plan_validation.json 为 PASSED | 会写报告。新工程必须有 content_review.json 和相符计划摘要。输出和退出码都验 |
| voice --out R [--ids a,b] | VOICE_READY / VOICE_CACHED，voice/id.wav 与 id.json | 旧引擎加载模型后逐段，按回执计数，缺失参考不替换讲师 |
| align --out R [--ids a,b] | ALIGN_READY / ALIGN_CACHED，subtitle/id.json | signal_ok=false 硬失败；needs_speech_review 转待听，不允许按相似度批量放行 |
| render --out R --ids a,b | output/代表检查片.mp4、subtitle/sample.srt、report/sample_manifest.json | 独立样片状态，不能覆盖全片标记。实际顺序为课程顺序 |
| render --out R | SCENE_READY、FULL_VIDEO_READY，director.json、完整及章节 MP4 与 SRT | 单元视频可静音，最终 mux 才合并声音。全量调用利用内部镜头缓存，仍重组全课 |
| qc --out R | report/media_qc.json、解码日志、actual_contact_*.jpg | 读取完整文件清单。director 仍可能是 RENDERED_PENDING_QC，应综合报告和摘要推导 |
| deliver --out R | 交付索引.md、全课讲稿.md、director.status=DELIVERED_WITH_QC | 需真实 primary_review.json。索引是本机绝对链接，外发包必须重写为本包相对链接并清除隐私 |
| 离线包私有 Python -I app/cli.py，或使用其 launch.cmd 的固定动作 | selftest、enrol、approve、generate、export | 运行参数按配音技能。避免从模型拼接 cmd 字符串。selftest 会写包根，安装只读时在用户可写、受控的独立引擎目录适配。generate 会写同名 course.json，必须另建音频工程 |

纯音频流程：selftest → 使用者本人或授权确认 → enrol --recordings M --out S --speaker-id ID --consented → 核对被选中的 3–10 秒语句 → approve --speaker S/speaker.json --id neutral --text T（逐角色）→ 试听 → generate --speaker S/speaker.json --script A --out O [--ids a,b] → **当前配音技能** scripts/receipt_guard.py --speaker S/speaker.json --script A --out O → 疑点审阅 → export --out O。核对 output/完整配音.wav、完整配音.mp3、讲稿.txt、report/audio_qc.json 与实际哈希。音频脚本按完整稿提交。小技能包不含引擎。Windows 非 ASCII 路径统一 UTF-8 管道。旧 CLI 的原文参数可能出现在进程列表，产品适配器改用受限本机 JSON 文件或 stdin 传文字，禁止原始命令行日志。

视频从讲师导入走本版 make_profile.py --package B --speaker S/speaker.json --out NEW。输出必须新文件。与旧本机配置不同，新转换配置绑定原讲师文件及摘要。针对个人已有 profile 核对讲师身份和来源，不伪造 READY。离线包屏蔽 Python socket 不等于客户端全局离线，服务授权另设。

## 6　引擎文件结构与放行判定

以 [课程约定](course-schema.md) 和本版执行器为准。`examples/lesson.json` 是教学建议样本，先映射和校验再组装，不含真实授权。不得直接把模型返回写成 course.json。

- inventory.pages：page 正整数从 1 连续，paragraphs、notes、tables、shapes.approx_box。OOXML 组合变换和文字行落点只是近似，实际导页图优先。制作画面 1920×1080 基准。输入框转坐标先扣掉 contain 留白，再除以显示比例；普通渲染层缩放 .9，偏移 (96,0)，板书页缩放 .7，偏移 (32,130)。保存原始基准框，不重复缩放。边界框为 [x,y,w,h]。实际帧抽检像素误差目标 ≤3px。
- chapters.id 为正整数且唯一；core_items.id 独立，page 匹配；units.id 用 `p0001_u001` 形式，稳定不复用删除 ID，页章顺序不倒退。每页和章节非空，每要点至少一处覆盖。narration 为正式字幕原文，tts_input 为读法，未自定义时同步更新。kind 为 lecture/question/answer/summary。卡片成对，题目与选项相同，答案只在讲评。读法、参考和种子可追溯，明确默认 speed=.98、temperature=.85、pause_after=.4、seed=42。speed 0.5–1.5，temperature 0.05–1.5，停顿 0–10 秒，思考 0–120 秒（非零应足够实际抽检且只放问题段）。
- visual.marks 元素含 target、box、kind（circle/underline/bracket/check）、六位 RGB、anchor 或 start、draw_seconds、可选 end。触发词重复时使用明确时间。board 含 title、flow、items，1–4 项，每项 text ≤12 个字，合法字库或支持符号；串行落笔，板书写完 ≤语音结束前 0.25s，不能跨布局保持标注。时长不足拆段或减少动作。复杂场景先在真实样片确认。
- 审阅证据不可由模型直接写。report/content_review.json 存 status=PASSED、source_sha256、course_plan_sha256（最终 course.json 字节）、reviewed_pages、core_ids_reviewed、basis、corrections。逐项有证据后才汇总。旧版缺计划绑定的审阅仅用于历史展示。report/voice_review.json 为 units[id] → status、audio_sha256、reason；外层再绑对齐、词表版本。硬失败不可覆盖。report/primary_review.json 存 status、full_video_sha256、reviewed_scene_ids、basis、continuous_human_listening_performed 和 continuous_motion_watch_performed，两布尔按实际情况填。全量帧检查与连续试听分别记录。
- deliver 之前 Rust 独立核对计划、语音、字幕、导演、完整及分章文件、报告中每个文件和主审覆盖。原脚本部分检查用 assert，产品不得依赖 Python 优化开关。主审摘要相符仍须复查所有单元对应 WAV 与场景音频。外发包只含选定成品和已清洗报告，不带原始 director/profile/runtime、讲师引用、Key、完整日志或个人路径。完整工程仅供本机持有人。
