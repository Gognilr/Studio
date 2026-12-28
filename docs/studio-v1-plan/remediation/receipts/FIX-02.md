# FIX-02：升级前备份与独立核对（R03 / S10）

**结果：通过本卡的隔离工程验证；不是整机恢复或 W10 通过。** 调度配置 6.2 Astra medium；Windows，同账户普通 Git、Python、Rust、FFmpeg 进程；未启动本机 Codex。HEAD 为 d87085cd395235f4e487dfd0e42bc94093b3a2b1。接卡时工作区含 FIX-01 / 调度台账未提交改动，本卡未回退、暂存、提交、推送或修改台账。没有操作原仓、真实课程、真实声音、生产库或人签。

**缺陷及边界**：旧 capture / inspect 同查 projects，双方一起遗漏 decks、受当前用户保护的检查点及其所指的媒体，返回成功。v2 保留 SQLite 写入互斥与在线备份，按各修订的已提交序号、稿件、已绑定课件及原生/手补页图生成清单；只认本项目样片/制作检查点及原生约定的输出集合，按 Studio 导出契约验整包 SHA，再从独立副本重查。缺件、错摘要、未知库版本、无可用检查点却残留对应项目媒体等均拒绝。没有当前编排、缺图或没有样片按实际范围列出，不宣称已恢复。旧 v1 只能核对原有范围。数据库、检查点和副本只作历史核对，不恢复运行时授权、不承认该副本有任何人签或再交付资格。外部已交付文件须单独保全；无需回写活动库，撤销本次工具变化也不得把旧库改回去。

**改动**：scripts/upgrade_snapshot.py、scripts/snapshot_references.py、scripts/tests/test_upgrade_snapshot.py、docs/runbook/install.md；desktop/src-tauri/src/project.rs 只新加两行 cfg 测试模块声明，测试体在 project/snapshot_inspection_test.rs。其他 product/测试变更保持 FIX-01 原状。

| 场景 | 改前 | 改后及证据范围 |
|---|---|---|
| 原审核路径夹具 | capture 与 inspect 均成功、0/5；原脚本返回 0 是观察到缺陷，不是通过 | 原审核见证只是占位符；未冒充有效课程 |
| 冻结的有效虚构 F1b（4 页） | 对同一份原生序列化稿，HEAD 仍为 0/5；正向断言退出 1 | 五条路径逐件字节匹配：PPTX、索引、手补图、真实 Windows DPAPI 检查点、章节 MP4。输入见证清单 replay/witness.json，SHA 276fe672b239d623e85f969bf0a63c65e96b1f17535e236bf175231197fba79f |
| 源目录隔离后核对 | 历史检查只读到编排 | CLI capture 后改名隔离来源，运行 CLI inspect、原生读取和 FFmpeg 解码直至全部结束。Rust 实际载入有效 DraftCourse、验证编排绑定、两张已绑定的图、页 3/4 原本缺图、同账户生产检查点；重算四件媒体包摘要 57d0c7a52c1e0402c580bc5607460728b36ab664baaa036947275243f8752546。此 1 章 4 文件是短媒体恢复夹具，不是 F1b 全课制作或 QC 签收。SQLite immutable 读回 seq=1 和稿摘要。未启动 GUI/个人活动库。 |
| 故障 | 原测试只在 projects 内放图片 | 五个源见证逐件缺失、逐件损坏全部拒绝；真实 Windows 禁共享文件句柄拒绝；真实 SQLite 写锁拒绝。空间不足和复制中断为故障注入，无封存标志；非真实耗尽磁盘/断电。丢失快照内引用单独检查。不可变目标不允许覆盖。 |
| 旧交付、新稿、撤权 | 无法证明生产产物引用 | 同一历史快照向两个新目录重复检查；外部合成短片字节不变，历史交付台账可读，活动库 seq=2 及最新 revoked 状态未回退。历史授权不成为活动授权；测试没有生成合成授权或人签。 |
| 相邻回归 | — | 最终 Python 15/15、store 19+3=22/22 本卡实跑（没有转记 FIX-01 的通过），原生定向 1/1。 |

**证据与纠偏**：日志及退出码均在 .local/fix02/。首次工作区夹具由 Python 序列化，增加 Rust 原生绑定断言后发现实际哈希不符，不作为最终验收。改用已编译的域模型原生 pretty/compact 输出重新冻结输入，重跑 HEAD 证明同输入失败；中途错误的空白匹配表达式拒绝了有效稿，无输出路径的原生检查也失败，均保留；修正后按同份虚构库复验。未访问真实声音，亦未导出账户秘密；未做跨真实账户/换机、另一份真实样片检查点、UI 激活、安装或双版本 W10。DPAPI 损坏拒绝有实测，不冒充跨账户成功。历史样片或生产检查点要在原 Windows 用户可验证，不能跨账户强行解封。产品不递归备份未关联的其他任务或声音目录。

| 命令 / 阶段 | 日志相对 .local/fix02 及 SHA-256 | 实际退出码 |
|---|---|---|
|python -B .local/fix02/historical.py|`historical.log` `10e7543e78ef48968e5d576a22cd3c534c8bf9e1e9e9d6b650efcbd1560c4321`|0|
|python -B -X utf8 .local/fix02/fixture.py|`fixture.log` `677dd59a2d69e0f80126a776e38ec27e89c27510f95fb7e33c8fc4613900930e`|0|
|python -B -X utf8 .local/fix02/probe.py red|`red.log` `75503002aff2ec761742d9ab6eddec943747f70557fc564c93a4435e222c8fcf`|1|
|python -B -X utf8 .local/fix02/probe.py green|`green.log` `f5d8e1839584a1a18926230c18742e12c0aeb30a40d07f7e49c18270edb42116`|0|
|python -B -X utf8 -m unittest discover -s scripts/tests -p test_upgrade_snapshot.py|`unit-first.log` `c9f4ba9192f7f355de3daed6c18faae9b3e0b0a7ce1aab0bd73d8eb97c0e9740`|0|
|STUDIO_FIX02_INSPECTION=.local/fix02/out-green; cargo test --locked --offline -j4 -p studio-desktop --lib independent_f1b_inspection -- --ignored --nocapture|`native.log` `c16a200ecd25cadff8150ae901746054d032c0414912a1fe05f20ca1c1a519d3`|0|
|同上；新增工作区散列原生断言|`native-binding.log` `dc7c9811606c7a66ef898ea456df93c1ae9db71193de8e97dd5f19d65c0f3e91`|101|
|rustc --edition 2021 .local/fix02/canonical.rs（用本工作区已编译 studio_domain、serde_json rlib）；生成虚构稿原生 pretty/compact 字节|`canonical.log` `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855`|0|
|python -B -X utf8 .local/fix02/fixture-replay.py|`replay-fixture.log` `677dd59a2d69e0f80126a776e38ec27e89c27510f95fb7e33c8fc4613900930e`|0|
|python -B -X utf8 .local/fix02/probe-replay.py red（HEAD 原脚本）|`replay-red.log` `34d78b8856e65b62fadf85400414c8ee4d8cd79323dcca06476756d8c6f65a34`|1|
|python -B -X utf8 .local/fix02/probe-replay.py green（中间版）|`replay-green.log` `f3fb8db7687bfd0bb03e7c3bf9c96a608bbad64ca2178916907681add781cc39`|1|
|中间版尚无 out-green，Rust 独立测试清晰失败|`native-final.log` `bd905ef03ef4aaa12987d49e7def5c039fe14ef03ff952ac398fae534614fb75`|101|
|python -B -X utf8 .local/fix02/probe-replay.py green（修正空白处理后）|`replay-final.log` `2aa366bb52b273db69a857d71dee6dd2e27130192eadda9e7ac41ea0cf2ad074`|0|
|对 replay/out-green 运行同一原生断言（含真实工作区绑稿摘要）|`native-independent.log` `bef67cb0f150ef7f8f48f9f35ff61e709aa41eb02ce0627c141d9b53175576f2`|0|
|python -B -X utf8 .local/fix02/negative.py|`negative.log` `367bbc9ad299abb628921e50a7f817bde3a8a5dfed033cfd9bb9c617dadb8d65`|0|
|python -B -X utf8 -m unittest discover -v -s scripts/tests -p test_upgrade_snapshot.py|`unit-final.log` `77d0cea19b41f12d73ccf07e06bba68c78756556d3d67d219045eafa1eab6780`|0|
|cargo fmt --all -- --check（新增测试格式尚未修正）|`fmt.log` `e12b2b18a00f60f250b85debaba3807a7991aa34f590e41942970275228714db`|1|
|python -B -X utf8 .local/fix02/probe-replay.py confirmed|`confirmed.log` `2aa366bb52b273db69a857d71dee6dd2e27130192eadda9e7ac41ea0cf2ad074`|0|
|对 replay/out-confirmed 运行同一原生断言|`native-verified.log` `88995d3767b54aa86c7f4fa63842b4b7f3f87f9e6d8babf8531c662cd01c7151`|0|
|python -B -X utf8 .local/fix02/negative.py|`negative-verified.log` `367bbc9ad299abb628921e50a7f817bde3a8a5dfed033cfd9bb9c617dadb8d65`|0|
|python -B -X utf8 -m unittest discover -v -s scripts/tests -p test_upgrade_snapshot.py|`unit-verified.log` `5d8693d3c682ab3505f84389f07db8fbc687703ce763bbfbcef1a001b85a0c32`|0|
|cargo test --locked --offline -j4 -p studio-store --test storage --test legacy_migration|`store.log` `9b20a2ba71d8d06fe5c2517988132aa8b4bd99ac3bc8046892edca6e086c2a58`|0|
|python -B -X utf8 .local/fix02/cli.py（内含四条实际子命令与各退出码）|`cli.log` `8a91b864df7006e251b80e7c3e7e9b1a0a163638105248df0f92e1dc7d5ed2a9`|0|
|cargo fmt --all -- --check|`fmt-final.log` `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855`|0|
|git diff --check|`diff.log` `542510d0b994abf5f4a82648e4830918ca310f30fcc6624d3a9e164105b12c71`|0|

最终 CLI 封存摘要 056baa35fc31678636a255d3782c747f2107204da2e75ac37034e7a0fb9db462。操作再现请使用新目录，不得覆盖已有快照。W10 留 FIX-14；人听、人签、真实安装和商业发放均不在本卡验收内。
