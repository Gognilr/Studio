# FIX-07　题干全路径防泄题｜工程门通过，F1b 实片待 FIX-13

- R09；对应 S07 / S02。2026-12-27，Windows 隔离副本，调度指派云端 GPT-6.2 Astra / medium；未启动本机模型或 Codex。只对虚构稿件运行普通命令，未触及真实录音、付费服务、主仓或旧卡回执。
- HEAD `d87085cd395235f4e487dfd0e42bc94093b3a2b1` + FIX-01～06 调度检查点（累计补丁 `b54bb979e37925b9cc2aae04467b2ec7fb994d1162ca270d0185f621f1498936`）。原位红灯之后另用 HEAD 归档重建上一卡候选，对清单内 67 个差异路径核对后，仅插入 SQLite 拒绝测试复现旧落盘行为。以下日志/命令/退出码/截图均为隔离目录 `.local/fix07/` 中同名文件，未把个人文件或媒体放入仓库。
- 原因：建题的字符串包含判断与普通编辑、核对、原生提交、媒体实际读法分离；旧核对证明只绑定本句读音，不随同组正确选项变化。另发现编辑时间线原来漏计手工设置的思考时长。

|复验输入|旧结果|现结果与证据层级|
|---|---|---|
|两项“甲项、乙项”，正确乙项，6 秒；普通讲稿编辑为“正确答案是乙项。”并逐句核对|前端待核 0，实际 Edge 问题段为已核；原生校验与制作预检均放行。真实隔离 SQLite 保存 seq2、3/3 已核、制作快照提前读出答案。|Edge 点击核对、DOM 粘贴输入及 Ctrl+Enter 保留原句、不予核对，并提示移至讲评。原生草稿、直接保存、已核登记、制作快照、代表片/全课共同文本预检拒绝。没有启动合成。|
|只改读法；词表把代词展开为同一句；原句直接泄题|早期域不检查成对文稿；专测对原始失败留证。|逐一核对题面、字幕原文、显式读法，生产预检使用与合成相同的逐块文本规划，拼接实际读法后再查。注：课程入口的词表固定为空；模型术语输入不是配音词表。非空词表是对真实规划函数的原生直测，不是虚构一个课程词表界面；独立配音没有题对。|
|列全选项、讲评明确公布乙项；换答案、重排、撤销；旧坏稿|旧建题用 answer 子串一概拒；难以区分正常列项和揭示。|手工建题和建议采纳共用前检；Rust 按题对 ID 取当前选项及正确答案，媒体校验实入制作预检。可列举、问“答案是哪项”、在讲评说明；显式“答案是乙项”“正确答案是第二项”拒绝。修订、顺序和撤销使原已核失效。旧坏稿 seq2 原字重开、不只读降级；修正后 seq3 可保存并重新核对 3/3，其他结构错误仍不放行。|
|虚构时间线：问题 7100ms 开始，原旁白/常规停顿后 9900ms 起应保留题面|讲评原本也在 9900ms 开始，缺 6000ms。|现讲评在 15900ms；15899ms 定位问题、15900ms 才定位讲评。此为编辑预估时间轴及存储计划；原生实片的字幕、听感、静音和画面交 FIX-13，不用规划数据替代。|

**变更边界。** 不新增审查服务或模型，不声称能理解任意暗喻、推理或所有自然语言。对当前答案、序号、明确宣告及仅给答案的段落做确定性检查；允许中性完整列项。问题和讲评的审核绑定含同组有序题面/选项/答案/小结、章节与思考时长。旧题对侧车若不能证明新版绑定则恢复为待核，普通语段既有规则不变。保留 FIX-06 实际读法事实门。恢复时保留现存稿件、撤权、版本历史；回退源码不恢复旧候选交付资格，旧二进制有该已知缺陷，不用于出片。

**本卡文件。** `crates/domain/src/lib.rs`、`crates/domain/src/quiz-language.json`、`crates/domain/src/quiz.rs`、`crates/domain/src/validate.rs`、`crates/media/src/layout.rs`、`desktop/src-tauri/src/project.rs`、`desktop/src-tauri/src/project/migration.rs`、`desktop/src-tauri/src/render_inputs.rs`、`desktop/src/__tests__/offline-authoring.test.ts`、`desktop/src/ipc/quizDisclosure.ts`、`desktop/src/ipc/teachingPlan.ts`、`desktop/src/stores/editor.ts`、`desktop/src/stores/offlineTeaching.ts`、`desktop/src/stores/previewAudio.ts`。逐件前后 SHA-256：`paths.json`（`e959f75935c7b71fb940e48be29647248d02828c9144bf72bb68a9f38efb86e5`）；不含回执自身。

|命令/操作（完整参数见各同名 .cmd）|日志|SHA-256|读回退出码|结果|
|---|---|---|---:|---|
|普通编辑正确行为断言（改前）|`red-ui.log`|`845290359d0393fdf07aaf1447b4542e147657b70707311e35982ad70acef444`|1|1 项实际失败，5 项被过滤；待核 0。|
|域验证 + 制作 preflight（改前）|`red-native.log`|`dd0c8d1ca760319cd052bfbfc0ea7fb058a6cfc580b1872c35b38d58fa48e63b`|101|1 项实际失败；两层均返回 Ok。|
|历史同输入真实 SQLite 保存/制作快照|`red-persist.log`|`b7ac8e51b26123f02244285f298df15c512d54e48b887c7b54a3ca4a9f2f2563`|101|1 项实际失败；seq2、3/3 已核，思考前出现答案。|
|6 秒边界（改前）|`timeline-red.log`|`f49993cadfc1edcaf7ee2eafba0229b3fc3a3d2d2f101b9376751f023f41f697`|1|1 项实际失败；剩余 8 项过滤，留白实际 0。|
|Edge 改前控件与截图|`browser-red.log`|`3fabe02422f985c2810e1a6dec127f797465c6afac1a14d6de0e52ad599f2145`|0|复现错误即 0，不是产品通过。|
|Edge 改后点击核对|`browser-final.log`|`4bab62fb9f63c2bef07ab624d607537cb6427db03dc6a65d5451a60f7b564759`|0|同一问题文本；拒核且未改写。|
|Edge DOM 粘贴 + Ctrl+Enter|`keyboard.log`|`9a6d494664a1bbf97fe2e9ea21517ee5f3b801a79236d6d4afd677de8b232da0`|0|同一文本仍待核；未读写系统剪贴板。|
|默认 Python 生成虚构夹具|`fixture.log`|`8db883c52d09fea97dd571f5f71878a5a0425cef740fd439c44e6effc3e6f59d`|1|缺 Pillow，未生成。|
|系统 Python 3.11 生成夹具|`fixture-py311.log`|`8db883c52d09fea97dd571f5f71878a5a0425cef740fd439c44e6effc3e6f59d`|1|相同缺件；改为读取既有独立审核的 S01 合成 F1b 两个文件，与原 manifest 分别逐字节验 SHA。|
|锁定工作区前端全套，启用 S07 F1b|`final-frontend.log`|`a0c321f96593ec970a273409664e814452b2eb30a1f0eea3bcf73b96d1769d21`|0|31 套 206/206，无跳过；包含 offline-authoring、teaching-plan、s07-fixture、courseText、resume、音频等。|
|cargo test --locked --offline -p studio-domain -p studio-media -p studio-desktop --no-fail-fast -- --nocapture|`rust-final.log`|`c848f6f3d33ebe11cb688d7ddcc1bc35da014520e45d0c56f450935350ac2244`|0|实际合计 59 过、0 失败、8 个既有 ignored（未运行，非通过）。含原生修复/反例、词表、SQLite及题卡。|
|pnpm run typecheck|`last-type.log`|`6e23412a70101c2fc6bffab9d11b4dd7bf1c19f64cbc7d32f1d940cb583cd76d`|0|vue-tsc 成功。|
|pnpm run build|`last-build.log`|`cc665495200aa501b50bc72877dd1db1b592491e09ce087d0dfa7b3b142296ae`|0|144 模块，Vite 成功；不等于安装包或实际 WebView2。|
|对照上一卡清单、检查暂存|`inventory.log`|`ab3788d57ecb817e067fd375ea72ef8f93602b884f55b4fa4aac36950eeb9974`|0|14 个受检路径，暂存为空。|
|git diff --check|`final-diff.log`|`f983db52f89770deeccd268812621ef279a45916728cd66a7a1f3675f42f9974`|0|无差异格式错误。|

**界面证据**：Edge 159.0.4402.78，1440×900，100%，独立浏览器上下文、真实 Vue CueEditor 讲稿控件（不是完整 WebView2）。单击“已核·下一句”与键盘 Ctrl+Enter 分开复验，改后原句仍可编辑；未做系统输入法、物理剪贴板或三台实机 DPI。截图：`before-question.png` `e4722fb755a30654dbae49eb759c47cc0269e0f29c3f14cc6d2785d4e111e52a`；`after-question.png` `21d09aab44093d5f6e37f1c03dc58226ac8149d63315fd6140776b43c28febe5`；`keyboard-question.png` `66b6c4db12dec7260565997fea05dc49a7985a44486ade8935058010c18294ef`。

**FIX-13 接手**：本次 F1b 构造从虚构 PPTX/expected.json 原清单复核成功；新稿 `release-f1b/f1b-draft.json` SHA-256 `204efdc257ddc64d05e779abc2bec45e3c25c3e7951ed3c3edeaf9a6f5570b55`，四页 12 段、两道题各 6000ms。第一题“哪项应先核对？”未改。请用同版受信运行时及获准非私人声从代表片及全课入口走完，分开验证思考前/中/后画面、字幕、音频静音及讲评出现时点。此卡不申请声音授权、不代听、不代签、不做出片或发布。
