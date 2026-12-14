---
name: training-voice-producer
description: 使用 Windows 离线 GPT-SoVITS 导入本人或已授权录音，建立讲师参考、试音、修正指定语段，生成培训 WAV 和 MP3。只做音频，制作 PPT 授课视频时用 training-video-producer。
---

# 本人声音培训配音

先读取随完整包提供的 `给WorkBuddy的操作说明.md`，在用户提供的工作目录中定位 `TrainingVoiceOffline/launch.cmd`。若未找到，让用户提供完整离线包的解压目录；不得默认连接制作者电脑，也不得要求用户访问GitHub或Hugging Face下载模型。小技能ZIP仅包含说明，完整离线包才包含引擎和模型。

默认使用自己的录音，在本机CPU生成中文配音。配套包含Python、GPT-SoVITS v2、中文文本模型、Whisper-small和FFmpeg，入口禁止Python网络连接。WorkBuddy自身的大模型连接不属于离线配音引擎。

1. 先运行launch.cmd selftest，读取selftest_result.json；失败按实际缺文件或系统错误定位，不声称完成。无需pip、显卡驱动、系统Python或PowerPoint。
2. 原始录音保持只读。正常讲解、解释举例、提问、重点和总结等录音各20–60秒是采集建议。已有清晰短句也能使用。至少一段neutral；录音含单一说话人，无音乐。依据用户直接说明“我的录音”或已有明确授权确认使用；不把上传任意他人媒体默认为获得克隆授权。
3. 制作recordings.json（路径单独传给工具）：recordings列表各项id=neutral/explanation/question/emphasis/closing/terms、file绝对路径，可选start/end秒、text、text_confirmed。enrol转换、筛选3–10秒参考，长录音先离线转写挑完整句。自动转写只作草稿：显示片段和对应文字，用户确认或按实际核对证据修订后用approve保存。没有可用完整句时先按ASR边界重选，不机械截10秒。每个用户独立speaker目录。
4. 先为本人生成少量解释/提问/总结试音。按用户反馈保留参考与语气方向，再生产正式讲稿。不要把每行文字独立成TTS片段；按完整语义分段。正常结束保留句号，真正承接才用冒号/分号，不全局压尾音或修改音高。专业缩写可另存tts_input读法，讲稿保留正式术语。
5. script.json包含title、units（id、narration、可选tts_input、reference、speed默认.98、seed默认42、pause_after默认.4），可选本课critical_phrases/protected_terms。如果用户提供PPT备注，先读取全部备注、沿主线改写通俗讲稿，不编造制度或凑时长；仅给文本则按其任务配音。
6. generate执行本地声音生成和转写筛查。出现疑点时局部修复（--ids），不要无限重试；实际核对误报时保留audio_sha256匹配的report/voice_review.json（units:id→status=PASSED,reason,audio_sha256）。最多同一段三次后先缩短完整语义段或换同讲师参考。export只有声音筛查和信号检查通过才输出完整WAV/MP3、讲稿和检查报告；自然度最终以试听为准。

### 局部重做与导出前的一致性检查

使用纯音频专用目录，不与视频课共用 course.json。新讲师、新课用新目录。先核对全部单元 id 唯一、仅小写字母数字下划线连字符、非 Windows 设备名，--ids 只能从当前清单取非空子集。局部生成仍传完整 script.json，确认每个目标有新回执或有效缓存。更换参考、语速、实际读法、模型后补做受影响单元。变更全局词表须更新所有对齐。局部重做不会自动刷新其它单元。

正式 export 之前，用本技能自带的只读脚本核对当前 speaker、完整输入稿、输出目录及每段配音与对齐回执。传绝对路径，使用同一版本配套运行时。示例中的变量分别是完整包、此技能目录、当前讲师文件、全稿文件与音频工程目录。

```powershell
& "$bundle/runtime/python/python.exe" -I "$skill/scripts/receipt_guard.py" --speaker $speaker --script $scriptFile --out $audioRoot
if ($LASTEXITCODE -ne 0) { throw '先修复未更新的语段，保留上版输出' }
& "$bundle/launch.cmd" export --out $audioRoot
if ($LASTEXITCODE -ne 0) { throw '导出未完成，核对本次报告' }
```

核验成功只代表输入与回执一致。仍须由 export 核查声音信号和疑点，复读 audio_qc.json，并核对两份输出哈希。不要把旧文件当作本次成功。只试音时不必走整课导出。v1.0 小技能包无该脚本，使用当前技能目录。若交给视频技能，用已核准的 speaker.json 转换配置，不能手填授权或凭空造 READY。

纯音频只用配套包默认 BERT、HuBERT 路径。旧引擎未对 BERT、HuBERT、Whisper 全目录留摘要，更换组件、同路径覆盖或迁移包后用新空目录全做，不复用旧回执。所有个人录音、参考、讲稿和输出放用户独立工作目录，不写入公共离线引擎。换人只换 speaker 配置，不默认重新训练模型。包不含制作者声音。禁止新下载、自动云端上传、启动外部服务或生成人物视频。用户明确另选云端方案时才处理对应接口。

已有本人声音配置和风格被接受时可内部试音后继续，不额外要求重复确认。分享此技能不等于宿主兼容性已实测；Windows x64 CPU离线引擎的自检和音频测试证据见随包检查记录。Mac/ARM使用不同运行环境，不能用本包冒称兼容。
