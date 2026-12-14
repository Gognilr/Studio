# 智课工坊 · Windows 项目根

先打开 [开工提示词](开工提示词.md) 和 [交互原型](RustStudio-Plan/design/Studio.html)。[整体方案](RustStudio-Plan/PLAN.md) · [任务清单](RustStudio-Plan/LIST.md) · [首卡](RustStudio-Plan/tasks/ZK-01.md) · [技能核对](RustStudio-Plan/spec/SKILLS.md)

## 本目录约定优先于旧交接快照中的机器路径

当前目录已经是 Studio 独立 Git 仓库。原交接包按原样保留，原文 `Studio/` 指本目录，`RustStudio-Plan/` 指本目录中的交接资料。客户端尚未编码，首卡从检查和搭建工作空间开始。`.gitignore` 已排除 `/engines/TrainingVoiceOffline/runtime/`（约 3.84 GB 离线运行时）、`.local/` 及私人素材目录，请勿将上级培训资料或数 GB 运行时加入源码版本控制。

| 位置 | 用途 |
|---|---|
| RustStudio-Plan/ | 原版设计文档、30 张任务卡、五步样稿、7 张图、测试、Schema、技能快照。原 SHA 文件只证明初始状态，更新任务进度后会改变 |
| engines/TrainingVoiceOffline/runtime/python/ | Windows x64 私有 Python 和推理依赖（需从离线包就位，不入 Git） |
| runtime/GPT-SoVITS/（相对引擎根） | GPT-SoVITS v2、中文 RoBERTa、HuBERT、G2PW 及推理代码 |
| runtime/asr_models/、runtime/nltk_data/、runtime/ffmpeg/bin/ | 本机 Whisper-small、语言数据、ffmpeg 和 ffprobe |
| 引擎根 app/、launch.cmd、licenses/ | 原离线语音入口、许可与来源说明。原说明中有关旧版小 ZIP 的文字仅作历史参考 |
| 引擎根 skill/ | 当前两套 v1.1 技能、导页和视频执行器、讲师转换、回执核对、字库及许可 |
| resources/runtime-manifest/ | 运行时和技能的逐文件清单。只按清单装配，不要整体复制开发目录到安装包 |
| .local/ | 仅本机验证结果，不分发 |

没有放入个人声音、照片、原课程、讲师身份配置、API Key、历史生成物、数字人实验模型和整包备份。原型使用虚构课件。首次使用需独立授权和导入讲师。技能文档中旧个人电脑的绝对路径均不用于此工程。生成视频时使用本项目 `skill/training-video-producer/scripts/make_profile.py` 的 `--package` 参数指向本地引擎根。高保真自动导页仍依赖 Office，手动导入逐页 PNG 为替代。系统字体、WebView2 和 Rust 开发工具按目标电脑检查。离线资料随项目准备不代表第三方软件已获得对外分发许可。

## 新机克隆后就位离线运行时

克隆本仓后，`engines/TrainingVoiceOffline/runtime/` 默认为空目录（未随 Git 分发）。请将离线 CPU 运行时包中的 `runtime/` 目录复制到 `engines/TrainingVoiceOffline/runtime/`（若原机同级存在 `../TrainingVoiceOffline_Windows_CPU_v1.0/TrainingVoiceOffline`，也可运行 `python scripts/verify_runtime.py --stage` 补齐），再执行下方只读核对。

## 从项目根复核

```powershell
$b = 'engines/TrainingVoiceOffline'
$py = "$b/runtime/python/python.exe"
& $py -I -B -X utf8 scripts/verify_runtime.py
& $py -I -B -X utf8 "$b/app/cli.py" selftest
& $py -I -B -X utf8 RustStudio-Plan/checks/plan_test.py
& $py -I -B -X utf8 RustStudio-Plan/checks/skills_test.py --root "$b/skill"
& $py -I -B -X utf8 RustStudio-Plan/checks/flow_test.py "$b/skill/training-video-producer/scripts" "$b/skill/training-voice-producer/scripts"
```

只读核对用不带参数的 `verify_runtime.py`。`--stage` 仅供原机从旧清单补齐缺件，切勿用作安装命令。`selftest` 会在引擎根写本次自检记录，按白名单打包时排除。完整目录迁移请保留路径结构；跨电脑运行需另测。
