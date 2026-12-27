# 复现、回归和同版验收

[调度入口](README.md) · [台账](STATUS.md) · [原工程规则](../RULES.md) · [自用候选说明](../../runbook/v1-self-use.md)

## 对照基线与证据范围

|独立审核记录|复验时如何使用|
|---|---|
|2026-12-27 的 1549fb4，493 项源码树摘要 f82f093d73244c00701cbefa1e43697339164baebdba00e41db99c618178a819|改后重新取身份。旧普通 EXE 的源码记录与此处只有 .gitattributes 内容不同，旧描述符仍绑定先前 HEAD。|
|G1 退出 0，Rust 155 过、14 忽略，前端 160 过、1 跳过。另补齐 F1b 后前端 161/161，Python 25 过、1 跳过|保留忽略项和测试清单，新增测试后总数应随真实代码变化。两次前端结果不能相加。UI Synthetic 仅有一条首页到独立配音用例。|
|本机工作区运行时校验退出 1。27,363 条清单外有 1,649 个 pyc 和 selftest_result.json|先确认实际根目录和差异。保留原目录，按已审清单在隔离副本装配并复核。禁止为通过检查信任目录现状。先前另一份隔离运行时的结果不能转用。|
|历史 F1 在 u0002，F1b 在第一页手工题 u0001，F2 首次及纠读后均在 u0003 受阻|曾有六个真实媒体专项成功。正式原题需在新版本验证。区分识别拒绝、实际读错及判定规则错误。|
|Full 退出 1，缺实装根、N 和 N−1 安装件及独立回执摘要，后续重型步骤未启动|单列门禁先决条件和已执行步骤。旧 36 项长课与三人观察均未跑，严禁将未跑写成通过。|

以上为审核时事实，不能作为本轮修复证明。审核原件仅在原机的 `.local/evidence/review-1549fb4/20261227-0919/`，独立审核报告 SHA-256 为 `26533d0f62744cba849a9c2ee807673fc124e5cac07b73bbf77d57b0f087b2b7`。原件和媒体不随仓库分发。新环境按卡内数据生成虚构夹具，命令在仓库根执行。

## 单卡先做小范围回归

固定失败输入、环境、旧行为、正确断言和验证层级。对修改点复跑相同输入及相邻路径。已有缺陷复现脚本可能因“观察到错误”返回 0，加入仓库时须转换为断言正确行为的测试。无需为一张局部卡轮流重跑所有重型测试。

下列为入口示例，按卡选用。聚焦前端测试时将文件名换成当前卡对应测试文件，Rust 过滤器必须命中用例。每条命令立即保留输出、原始退出码、日志摘要和计数，写入后重新读取退出码。不要以最后一条命令成功代表前面成功。

~~~powershell
git status --short --branch
git rev-parse HEAD
git diff --stat
git diff --cached --stat
python -I -B scripts/candidate_identity.py source
pnpm --filter '@studio/desktop' exec vitest run src/__tests__/resume.test.ts
cargo test --locked -p studio-desktop project::
cargo test --locked -p studio-store --test storage --test legacy_migration
python -B -X utf8 -m unittest discover -s scripts/tests -p 'test_upgrade_snapshot.py'
~~~

## 准备可复现的 F1b

在隔离工作区新开 PowerShell 7 会话，使用已就位的 Python 3.11+、python-pptx 1.0.2、Pillow 和锁定的前端依赖。默认 Python 若缺依赖，可将环境变量 STUDIO_FIXTURE_PYTHON 指向已装这些包的解释器。该选择只用于生成夹具，不改动产品引擎。保留同一次生成的 manifest.json 和虚构课件。重复生成的 PPTX 需同时核对内部成员与预期内容。

~~~powershell
$run = Join-Path (Get-Location).Path ('.local/evidence/remediation/' + [guid]::NewGuid().ToString('N'))
$fixtures = Join-Path $run 'fixtures'
$fixturePython = if ($env:STUDIO_FIXTURE_PYTHON) { $env:STUDIO_FIXTURE_PYTHON } else { 'python' }
& $fixturePython -B -X utf8 scripts/tests/s01-fixtures.py $fixtures
if ($LASTEXITCODE -ne 0) { throw 'Fixture generation failed' }
$env:STUDIO_S07_F1B = Join-Path $fixtures 'F1b'
$env:STUDIO_S07_EVIDENCE = Join-Path $run 's07'
New-Item -ItemType Directory -Path $env:STUDIO_S07_EVIDENCE | Out-Null
pnpm --filter '@studio/desktop' exec vitest run src/__tests__/s07-fixture.test.ts
if ($LASTEXITCODE -ne 0) { throw 'F1b construction failed' }
Get-FileHash -LiteralPath (Join-Path $env:STUDIO_S07_EVIDENCE 'f1b-draft.json')
~~~

确认实际执行了一条夹具测试且没有跳过。后续 G1 或另一轮 F1b 要换新的空证据目录，原始夹具仍可复用。真实运行另按 [S07](../receipts/S07.md) 与 [S08](../receipts/S08.md) 核对测试声用途、环境与独立目录，不能仅设置许可变量视为已授权。

## FIX-13 和 FIX-14 的判定

1. 选定验收工作树后固定源码、未提交差异、锁文件、开关和运行时。仅在依赖已准备好的隔离目录跑 G0，该门会执行安装依赖。采用 [verify.ps1](../../../scripts/verify.ps1) 的真实入口，分别记录 G0、G1、UI、Engine。运行时受信根及工具路径按脚本实况核对。原生工程、当前网页、普通 EXE 和安装件分开判定。
2. Windows 上的 Engine 使用该仓库下的引擎目录。先核验清单与受信工具。使用有明确用途的虚构输入，分别按卡跑 F2、F1、F1b。不能无差别执行全部 ignored。F2 的原生测试止于暂存，F1b 的 Rust 测试止于夹具流程，实际 UI 导出仍须另验。
3. 产品代码、运行时、配置或打包方式变化要更新受影响候选身份。未受影响的通过项引用原日志、输入和复用理由。涉及签收、运行时绑定、实际安装和同版五步的结论须来自相符实物。实际启动、签收或安装条件不足时，说明具体缺口并继续独立项。
4. 按[准入说明](../../runbook/v1-self-use.md)区分个人使用、真实安装和外部服务。Full 需要真实安装件与独立回执，不伪造安装根，不拿 Field 预演或普通 PE 抵扣。新手、人工听看或外部授权缺失不得由机器代填。

~~~powershell
pwsh -NoProfile -File scripts/verify.ps1 -Gate G0
pwsh -NoProfile -File scripts/verify.ps1 -Gate G1
python -B -X utf8 -m unittest discover -s scripts/tests -p 'test_*.py'
pwsh -NoProfile -File scripts/verify.ps1 -Gate UI -Fixture Synthetic
python -I -B scripts/verify_runtime.py
~~~

以下命令仅在各自前提满足时逐条使用，不能整段无条件执行。

~~~powershell
cargo test --locked --offline -j1 -p studio-engine --test s08_native_f2 -- --ignored --test-threads=1
pwsh -NoProfile -File scripts/verify.ps1 -Gate Engine -Fixture Synthetic
cargo test --locked -p studio-desktop --features s02-native-f1 persisted_f1b_manual_teaching -- --nocapture --test-threads=1
pwsh -NoProfile -File scripts/verify.ps1 -Gate Full -Fixture Synthetic
~~~
