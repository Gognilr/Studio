# 课程文件约定

`init`创建独立source/slides/voice/subtitle/render/output/report目录、inventory.json和course.json。inventory按presentation关系解析真实页序，保留全部正文、表格文本、备注、源大小和哈希。export只操作快照。

course.json字段：

- title、audience、source_sha256（必须等于inventory）；profile绝对路径指向讲师/环境配置。
- chapters：任意非空顺序列表，`id`正整数、`title`。
- core_items：代理语义整理的备注核心清单，`id`、`page`、`text`。每页至少一个；来源不足的页使用明确“来源缺口”说明并补足后才生产。
- units：时间顺序列表，`id`仅小写字母数字下划线连字符；`page`、`chapter`、`narration`、`tts_input`、`core_ids`、`reference`（neutral/explanation/question/closing等）、`speed`（默认.98）、`seed`、`temperature`、`pause_after`（默认.4）。一个单元为完整语义段，不按字幕行切TTS。章节和页序不能倒退，互动同一页可多单元。
- kind：lecture、question、answer、summary。question/answer有相同question_id；题目单元可用thinking_seconds留白。可用card：`question`、`options`列表、answer才加`answer`与`takeaway`。每题恰好一问一答且顺序正确。
- visual：可选image为课目录内生成的图片；marks列表的`target`是页内被强调文字，`box`为1920×1080参考图[x,y,w,h]，kind=circle/underline/bracket/check、color为6位RGB；`anchor`为该段讲稿里出现的短语，按真实对齐开始；或明确start秒；draw_seconds默认1；end可省略。
- visual.board：title、flow布尔（并列false）、items（最多4个）的text（短中文或支持符号）、anchor或start。绘制字库需已提供，没有字库时报具体缺字；不要静默替换成假笔顺。每个item的draw_seconds默认按字数；画板期间原页缩到左侧，标注同步变换。
- presenter：可选文件路径（课目录内）、audio_sha256（必须匹配该单元当前克隆WAV）、x/y/w/h默认1320/630/360/450、verified_sync=true。必须是本单元已确认的同步视频；不会自动生成新口型。
- protected_terms：字幕避免拆开的词；critical_phrases：转写筛查重点，按本课制定。

不可用caption/ASR文字覆盖narration。align基于source文本出字幕，ASR只提供时间与疑点。

稿件审阅文件 `report/content_review.json`：`status=PASSED`、`source_sha256`、`reviewed_pages`完整页号列表、`core_ids_reviewed`完整编号列表、`basis`说明实际核对工作、`corrections`列表。工具只核对覆盖完整，不能证明审阅者的语义结论。

配音对齐报告存在疑点时，可局部重试或听取本单元实际音频并记录 `report/voice_review.json`，结构为`units`映射，id对应`status=PASSED`、`audio_sha256`、`reason`。不要以“ASR误报”空话批准未听/未核对的片段，音频变更使该记录失效。

画面审阅 `report/primary_review.json`：status=PASSED、full_video_sha256、reviewed_scene_ids覆盖全部单元、basis具体截图和播放范围、continuous_human_listening_performed/continuous_motion_watch_performed事实布尔值。deliver验证文件对应实际输出。题目答案泄露和动画自然度仍需代理实际检查。

所有路径均落入本课目录，profile可以外置。工具返回非零代表尚有需要处理的问题；报告可供定位。相同单元变化时保留旧音频和报告，缓存由源内容、参数和文件哈希决定。

## v1.1 增量约束

新 init 在 inventory.json 写 review_binding=1。审阅通过后，content_review.json 同时写入 course_plan_sha256，等于最终 course.json 原文件字节的 SHA-256 小写十六进制。PowerShell 可用 `(Get-FileHash -LiteralPath (Join-Path $dir 'course.json') -Algorithm SHA256).Hash.ToLowerInvariant()`。保存后不要再格式化。旧版未绑定的审阅在原工程仅警告 LEGACY_UNBOUND_CONTENT_REVIEW。导入客户端、修订或再交付时应按新规范实际复核再升级，不能删除字段降级。

标注和每项板书必须提供可定位的 anchor 或非负 start（秒），draw_seconds 大于零。题卡至少两个非空选项，问答题干和选项顺序一致。ID 不使用 Windows 保留设备名。渲染、质检和交付前复核当前语音与对齐回执，读法或词表过期时局部修复，不能手工改回执。
