# 审核复现输入与单变量对照

下文仅记录历史取样与命令。不得把排除一个测试的旧命令用作新门禁。新执行使用 [规则](RULES.md) 和 [媒体卡](tasks/M02.md)。

~~~text
智课工坊 Windows 审计复现条件
2026-12-26    cf91e592eb51150f78c83bd6bb4365d59101e870

程序均在仓库外的独立副本运行，Git 受控源码未编辑。不读取用户课程、录音或密钥。以下为审计记录，未包含用户计算机的运行包、音频、模型、编译产物和用户信息。日志中的审计根目录与用户主目录以短名代替。
windows-cpu.json SHA256 926F964D10E01A361F4B345721956259799EB15C7E150A68A528F151B5B3ACCB
skills.json SHA256 CC449A4F0AEF295E3B20E2248CBDB35AC6F780B2CA0732B37EBFF74E0008ED51
测试信号 SHA256 97DA66761D88B2A0C398BFFED4BFA6A5C8CCF790C1E6D081CD6FE6865430ED23

1 运行环境
Windows i5-13400 10C/16T，版本见 doctor.json。完整性检查 python -B scripts/verify_runtime.py。未使用 --stage。隔离运行包按两个现行清单复制后重新逐文件验证，未携带工程目录、声音 WAV 或自检缓存。语音驱动使用独立的新数据目录。媒体用例使用以下环境变量
STUDIO_TEST_PYTHON = 隔离包/runtime/python/python.exe
STUDIO_TEST_FFMPEG = 隔离包/runtime/ffmpeg/bin/ffmpeg.exe
STUDIO_TEST_FFPROBE = 隔离包/runtime/ffmpeg/bin/ffprobe.exe
STUDIO_TEST_FONT = Windows/Fonts/msyh.ttc
STUDIO_TEST_BOLD_FONT = Windows/Fonts/msyhbd.ttc

2 自动化
cargo test --workspace --locked --offline --no-fail-fast
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked --offline -- -D warnings
cargo test --locked --offline -p studio-export -p studio-desktop -p studio-media --no-fail-fast -- --ignored --skip source_timed_mark_and_board_change_actual_frames --test-threads=1
上条明确排除写死 Linux 资源路径的 1 项。Windows 适配前不得计通过。
pwsh -NoProfile -File adapters/office/tests/slide_plan.ps1
pwsh -NoProfile -File scripts/package.ps1 -VerifyOnly
NODE_ENV=development，CARGO_NET_OFFLINE=true，pwsh -NoProfile -File scripts/verify.ps1 -Gate G1
重复项使用同一 studio_models 测试二进制，dispatch::tests::window_cache_survives_database_reopen_but_not_changed_material_or_permission --exact 共 10 次。
首次构建宿主 NODE_ENV=production，deps、test-unit、build、typecheck 为首轮原件。
复跑前端使用 NODE_ENV=development，CI=true，pnpm install --prod=false --frozen-lockfile --offline --ignore-scripts。其后 pnpm run test:unit、typecheck、build、test:e2e 对应 v- 前缀日志。

3 语音及媒体
独立测试驱动链接上述 cargo test 产出的 studio_engine、studio_media 库。32 kHz 单声道 PCM16，九个合成元音，三种元音循环三遍，每个 480 毫秒，以共振峰和谐波计算，无真人参考。参考文字“啊，咿，乌，啊，咿，乌，啊，咿，乌。”。按当前公开接口导入这份自制测试信号。使用 synthesize_course_unit，mode=Preview 但有 CourseVoiceControls，速度 1，温度 0.7，种子 100 加序号。前两个只验拒绝，后面各段独立尝试，不接受失败结果。
0 字幕和朗读“第一行。”换行再接“第二行。”
1 字幕 121 个“甲”，朗读“甲。”
2 今天我们学习如何整理文件，先按日期排序，再检查文件名称。
3 打开项目列表，选择一份需要修改的讲稿。
4 修改完成后，请核对字幕和画面，确认每页的内容都正确。
bench.exit 为记录器正常完成的退出码。每段的实际结论看 bench.log，不等于全部生成成功。复演驱动重新登记相同信号，使用原数据目录和相同参数，只对首次成功的 2、4 再调用，使用 800×600 两张纯色测试 PNG、450 毫秒停顿及返回的原始语音和字幕，两章以 render_course 处理。replay.exit 为本次调用错误后驱动停止的退出码。

4 单变量验证
isolate.log 的 quiz 直接读取 quiz_card.rs 中的内嵌渲染器，配其测试第 237–244、283–288 行的题目及答案。相同 UTF-8 JSON 字节，管道，随包 Python 的 -I -B 对比额外 -X utf8。
concat 使用含中文、空格、单引号的隔离路径。400 毫秒 FFV1 MKV，清单只含 file 'unit-000000.mkv' 及 duration 0.400。工作目录为该文件夹。固定 -nostdin -v error -xerror -f concat -safe 1 -i，比较 Windows 扩展绝对路径、常规绝对路径和相对清单文件名，均解码到 null。仅此对照使用不同输入参数，仓库测试及正式驱动未改。isolate.exit 表示对照执行完毕，逐项状态见日志。
~~~
