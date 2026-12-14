# 本地运行与迁移

已配置机器使用 `E:/GitHub/培训PPT/project/runtime/voice_env/Scripts/python.exe`；统一入口：

```powershell
& 'E:/GitHub/培训PPT/project/runtime/voice_env/Scripts/python.exe' 'C:/Users/Administrator/.codex/skills/training-video-producer/scripts/course.py' preflight --profile 'E:/GitHub/培训PPT/project/profiles/training-video-speaker.json'
```

其余子命令 `init --ppt <PPT绝对路径> --out <全新课目录> --profile <配置路径>`、`validate/voice/align/render/qc/deliver --out <课目录>`。尖括号是说明参数，执行时替换为实际路径。render支持`--ids`逗号分隔的代表单元，样片不会替代全课；全课render不带ids。voice/align支持ids进行局部修复，仍保留其余已有单元。

导出：PowerShell调用 `scripts/export_slides.ps1 -Course <课目录>`，本机需Microsoft PowerPoint COM。导出保持原页宽高比，居中到1920×1080；若PowerPoint不可用，可用经核对的同规格页图放入slides/slide_001.png等；不可用纯文字代替源页面。执行器不自动安装软件。

讲师配置字段：python、ffmpeg、ffprobe、gpt_sovits_root、asr_root、nltk_data、font、bold_font、references。references各项file（绝对WAV）、prompt_text（准确匹配片段）、sha256。可选model_paths的t2s/vits/bert/hubert，默认本次已用v2预训练路径；voice_threads、auxiliary_reference默认neutral。预训练模型加参考推理不等于专属训练。相同speaker_id身份配置才复用缓存。

异机需要Python和已有兼容的torch/numpy/soundfile/scipy/Pillow/faster-whisper/pypinyin/PyYAML，以及FFmpeg带libass/libx264、中文字体；GPT-SoVITS v2代码和权重、离线Whisper-small缓存及中文文本依赖。版本与许可由部署者核实，包不携带或自动下载这些依赖。复制讲师资料需本人授权，绝对路径在新配置中重新绑定。参考文件更新必须更新sha256并重新试音。Windows路径参数单独传递，不拼接外部文本成为shell命令。

字库位于assets/handwriting，来源为HanziWriter Data/MakeMeaHanzi，许可ARPHICPL.TXT。只打包本次已有公共字形数据；新词缺字时获取相应合法字形并保留来源许可，或改成语义等价的已有短语。不可机械复用课内容。

这是通用工作流技能及本地执行器，不是容器镜像或免依赖应用。SKILL.md可由支持该格式的宿主读取；WorkBuddy兼容性未实测，需要它能读取文件、执行本地程序并访问同一讲师配置。云端技能宿主不能直接访问E盘。

## 从离线声音包衔接

可用本技能的 `scripts/make_profile.py --package <TrainingVoiceOffline绝对目录> --speaker <已确认speaker.json> --out <新profile.json>`。只接收已授权、READY、逐条核文、参考在该讲师目录内且哈希一致的资料。保留原讲师配置，移动目录后重新生成，再 `preflight --profile <新profile.json>`。不得使用 -O。便携包依赖和本机环境是否匹配需分别验证。旧版包内同名脚本与本技能可能不同，整套使用同一目录的 course、pen 和 receipt_guard。声学模型和引用文件应使用绝对路径。局部修改与复核见[恢复说明](recovery.md)。
