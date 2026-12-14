# 给WorkBuddy的操作说明：本人声音离线培训配音

你是执行本地任务的WorkBuddy。目标是帮助当前使用者导入自己的录音，保存专属讲师配置，把培训讲稿生成WAV/MP3。不要生成人物、口型或视频。本包包含声音引擎和运行环境，不需要使用者访问国外站点，不需要pip安装、不需要显卡驱动。

## 先判断收到的是什么

完整包为TrainingVoiceOffline目录或对应大ZIP，目录下有launch.cmd、app、runtime、skill和本说明。约4GB解压空间，操作时建议至少留12GB可用空间。Windows x64、CPU版。另有小文件training-voice-producer技能ZIP，只有技能说明，不包含大模型。两者一起使用。

收到ZIP时，在使用者工作目录解压，保持目录结构完整。不要用大模型ZIP代替小技能ZIP进行技能上传；WorkBuddy只需能够读写本地解压目录和执行本地入口。若希望安装为常用技能，从完整包内skill/training-voice-producer导入，或导入提供的小技能ZIP。具体安装入口以当前WorkBuddy版本为准；不因尚未安装技能而阻塞按本说明执行。

不得引用制作者E盘或其他使用者的声音。所有路径从本包当前位置和当前使用者工作目录获得；仅使用runtime/python/python.exe，避免系统Python或其他软件环境。不要修改全局PATH、注册表或外部工具配置。

## 1. 自检

在PowerShell中把本包绝对路径存为taskBundle变量（不是HOME/CODEX_HOME），执行：

```powershell
& (Join-Path $taskBundle 'launch.cmd') selftest
```

确认退出码为0并读取本包selftest_result.json，status必须是PASSED。它会核对本地模型、中文分词依赖、离线ASR、FFmpeg和CPU环境。运行过程中Python网络连接被禁止，依赖缺失就报具体错误，不会悄悄下载。错误日志保存到使用者工作目录。若包不完整，重新解压现有完整包；若系统非Windows x64，明确说明不匹配，不要求下载安装显卡或改系统安全策略。

此包仅让配音程序离线；WorkBuddy自己的大模型会话是否联网由其配置决定。本包不调用配音云API、不上传录音、不启动对外服务。

## 2. 采集录音

已有自己的录音先使用，不要求重复录制。没有时请用户用手机在安静房间录正常讲解、解释举例、提问、重点强调和总结，各20–60秒，总共约3–5分钟。这是获得多种语境参考的建议，不是硬性门槛。至少一段清晰正常讲解neutral；专业词可另录terms。WAV、M4A、MP3都可导入，最终转换为本地单声道WAV。

单一说话人、无背景音乐、无明显回声，距离稳定，像平时讲课一样自然说，不用美声。确认录音属于本人或明确获授权；用户说“我的录音”可作为本人使用意图，别再要求多余承诺。若来源身份不清，先询问来源。不要共享别人的speaker目录。

在使用者独立目录建立recordings.json，示例结构如下。下列路径仅说明格式，实际写入用户提供的绝对路径。id用neutral/explanation/question/emphasis/closing/terms。每种一个主参考即可。

```json
{"recordings":[
  {"id":"neutral","file":"D:/我的配音/正常讲解.m4a"},
  {"id":"question","file":"D:/我的配音/提问.wav"}
]}
```

已有准确文本时加text；确认确实与选取片段匹配时才加text_confirmed:true。精确截取时提供start/end秒，不切断词。否则enrol会离线转写并从长录音挑选完整3–10秒句子。找不到适用完整句时，结合ASR时间重新选择；最后才请用户补一条清晰短句。

```powershell
& (Join-Path $taskBundle 'launch.cmd') enrol --recordings $taskRecordings --out $taskSpeakerDir --speaker-id $taskSpeakerId --consented
```

taskSpeakerDir必须是新空目录；speaker-id为当前用户的独立标识。脚本保留源录音只读，把参考存入speaker目录。speaker.json记录文字、片段哈希、归属和READY/REFERENCE_TEXT_REVIEW_PENDING状态。长录音原文件不会复制进公共引擎。

## 3. 核对参考文字和试音

显示speaker目录中核对录音文字.txt，并让用户核对所选片段是否说了这些话。自动转写不是人工确认。补正文字后，对每个有疑点/未确认角色执行：

```powershell
& (Join-Path $taskBundle 'launch.cmd') approve --speaker $taskSpeakerJson --id neutral --text $taskConfirmedText
```

taskConfirmedText必须是用户确认或已有逐字稿直接支持的文字，作为单独参数传递，不拼接执行表达式。所有角色文字核对完成后，speaker.json状态READY。

生成3–5条短试音，包含解释、提问、强调和总结，输出给用户听。使用者选定后继续正式配音；已有本人配置和风格已确认时不重复要求批准。不保证每个人仅靠几秒声音达到相同自然度，按真实试听改进。当前是预训练引擎加个人参考，不是每个人重新训练模型。

## 4. 处理讲稿并生成

接受文本、Word/PPT备注等任务输入。用户明确要照稿配音时保持原文；要求通俗改写时沿主线讲清核心概念，陌生词先说用途再给名称，配短例子，清单和条件不能漏，段落有承接，不凑时长，不擅自写成企业制度。

写script.json：

```json
{"title":"培训配音","units":[
  {"id":"u001","narration":"大家好。今天我们用一个简单的例子，把这个问题说清楚。","reference":"neutral","pause_after":0.4},
  {"id":"u002","narration":"遇到同样的情况，你会怎样处理呢？可以先想一想。","reference":"question","pause_after":0.6}
]}
```

reference必须在当前speaker配置存在，只有neutral时暂时都用neutral，不能假装已采集其他语气。可加tts_input记录缩写读法和语义承接标点，narration保留正式讲稿；可加speed（默认.98）、seed（默认42）、temperature（默认.85）。不要把每行字幕当独立语义段，不全局替换句号、不强行压尾音。

```powershell
& (Join-Path $taskBundle 'launch.cmd') generate --speaker $taskSpeakerJson --script $taskScriptJson --out $taskJobDir
```

生成后每段声音在voice、转写对照在subtitle、当前执行参数在course.json。subtitle JSON是机器筛查数据，不是视频输出。查看needs_speech_review和signal_ok。参考字音、关键否定词、数字和新术语要核对，不把音素相似度当自然度评分。

对需修复的段调整完整语义、种子或同讲师参考，再用--ids u001局部生成。同一段最多三次，不无限循环；先缩短完整语义或更换同讲师参考。旧音频会进history。若经过实际核对确认是ASR误报，在report/voice_review.json记录对应units:id的status=PASSED、audio_sha256和reason；音频变更使旧记录失效。不得靠空写“已通过”绕过真实问题。

## 5. 导出和交付

```powershell
& (Join-Path $taskBundle 'launch.cmd') export --out $taskJobDir
```

只有全部声音筛查/信号检查通过才导出output/完整配音.wav（48kHz单声道）、完整配音.mp3（192kbps）、讲稿.txt和report/audio_qc.json。交付实际音频链接或播放入口、讲稿及检查范围。不能声称完成真人连续试听或“完全等同本人”，听感最终由用户反馈。后续新讲稿复用此人的speaker目录，换人则新建。

## 维护与停机条件

原始录音只读；公共引擎不放个人资料。包内版本已经配套，别自动升级代码、模型或库。用户暂停就保存位置并停止。离线运行失败时保存错误，按缺文件或输入问题修复；没有必要输入才询问，不要求用户自行研究代码。此包做过Windows同机换目录、隔离Python路径和禁止Python网络连接的测试；其他电脑与WorkBuddy客户端尚需用户环境实际自检，不冒称所有硬件都通过。
