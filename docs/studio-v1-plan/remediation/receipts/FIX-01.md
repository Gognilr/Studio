# FIX-01　补图身份及活动版本提交边界

- 对应独立复核 R01、R02；S04、S10、S11。调度指定 6.2 Astra / medium，执行子任务 fix01；2026-12-27 Windows 隔离克隆，无前序硬依赖。源码基线 `d87085cd395235f4e487dfd0e42bc94093b3a2b1`；未提交、未推送、未改主仓。工作树中的总台账由调度单独维护。
- 证据根 `.local/fix01/`。源文件前后 Git blob 和改后 SHA-256 见 `source.json`（SHA-256：`cd4edde4e80a3e1c9e8d7a01554c438dd72bbe556b62b1828715405ab8bbb236`）。仅有 8 个业务/测试路径，锁文件不变。pnpm 9.15.9、cargo 1.97.0；Cargo.lock SHA-256 `e0f120e0827684fbf3df73470eaf8591556382cb30a063fb37f8582f24ccbe0a`，pnpm-lock.yaml `c454ee2c53b1e77698d54f7d6fba404f27d2a697662a5a828b59290b55dd11d3`。

## 因果与验证口径

| 输入 | 基线失败 | 改法及验收断言 |
|---|---|---|
| 有效原图，选另一张手工 PNG、核对、保存，破坏手工 PNG 后只改授课对象，序号 9→10，再重开 | Vue 保存请求丢失 slide_images；原生读到 reviewed=["intro"]。保持选择去保存也被原生拒绝 | 选择身份独立于缩略图可读性。Vue 请求包含 `slide_images[1]=d3a67710b6bcc7b5cb13cfa10d2fd256d372a44903e1c4056f00fabba1a073c0`、reviewed_ids=[]、seq=10。SQLite 工程原件中逻辑页 1/2 的原始 SlideID 为 822/263；第 1 页原图有效却不能替代坏选图，生产选图实际拒绝。相同旧选择可以保存，新的无效引用不可保存；同页坏图不能签发已核。 |
| 补回同内容，或把原图同字节重新选为补图 | 原实现将部分同内容选择当改图 | 真实摘要回执后只恢复显示/缺图状态，不增加版本或新的待核项。换不同图才清该页核对、试听、样片，并走已有内容变更使旧制作/签收失效。新的已核记录绑定手工图摘要；旧格式仅在原不可覆盖的已存序号按原读法及选图实际字节校验后读回，不接受旧格式当新的手工选图核对请求。 |
| 同一个损坏的工程，v1/seq9 创建副本，返回错误，再开库 | 测试要求 v1，实得 v2 | 先验证原工作区及图，再于 SQLite 写事务中写入、同步和读回新版本编辑侧车，校验课件并准备完整返回结果；成功才提交指针、最近位置。坏图拒绝，关闭 SQLite 重开仍是完整 v1。 |
| 侧车写失败、SQLite 提交失败、进程提交前或提交后退出、重试 | 原复制先提交 active_rev 再写编辑侧车 | 实际路径写失败；延迟外键使 commit 真失败；两个子进程分别在已落盘未提交/已提交时直接退出 71/72。重开 SQLite 核实唯一活动指针及可读的新/旧材料，重试不覆盖未索引目录。成功副本可独立修改、旧稿不变，原生复制不继承讲师及审核。子进程故障注入不等同物理断电。 |

不变更表结构或历史文件；中断留存的未索引目录不展示、不覆盖也不主动删除。当前版本缺少有效工程侧车或课件快照时拒绝创建副本，不杜撰原件。修复不重写既往原件、旧签收或撤权记录。若要退回，先备份活动库与全部 revisions，按源指纹反向应用本卡代码；旧程序没有新手工图核对格式/缺图保护，不能把旧程序当作修复后缺图项目的安全编辑器。

未修改页面布局、控件或交互入口；Vue 挂载＋受控 IPC 验证状态与载荷，Windows 原生函数＋真实 SQLite/文件/子进程独立验证持久性，两者非同一真实 WebView2 端到端操作。本卡不测试安装、物理断电、正式签收、现场课件、模型或声音质量；未调用或外发任何此类材料。


## 命令记录

运行根目录为隔离克隆；表内日志均为证据根下同名 `.log`，真实退出码旁存同名 `.exit`。执行/失败/忽略不跨轮相加。pnpm 测试命令的退出 1 来自实际 Vitest 断言，非零用例。原生负例及原生相邻测试成功表示按预期拒绝或恢复。

|命令|日志名及 SHA-256|退出|执行/失败/忽略及说明|
|---|---|---:|---|
|`pnpm --offline install --frozen-lockfile`|`install.log` `bbae9ee2f2f6ec0dfbcb10c66e0ddeae02f4976c30214db3d9ba1e1d7f7e96f2`|0|0 测试；环境 production 只装运行依赖|
|`pnpm install --offline --frozen-lockfile --prod=false`|`install-dev.log` `25519cad222b80968e06004cc8b4c008af5e3422fa270c8cf54142396e00df5f`|0|0 测试；开发依赖离线恢复|
|`cargo test --locked --offline -j4 -p studio-desktop project:: --no-run`|`rust-prepare.log` `74d2310bf00e055ef9e4749e86ba7aadd4951f6ca07b8d4ce199ae3d6516627b`|101|0；新断言夹具 PathBuf 被移动，修为借用|
|`pnpm --filter '@studio/desktop' exec vitest run src/__tests__/resume.test.ts`|`ui-before.log` `b8752658fa0cbac9aef91396b820ed68fc796e4799cffbde8d96f69a40251670`|1|17 / 1 / 0；seq10 缺少选图|
|`cargo test --locked --offline -j4 -p studio-desktop reordered_deck_manual_png -- --nocapture`|`native-before.log` `ee9b954a2880934a89f8c1dac205ee8c6fd90e65b24ae5a4adae03cb068b256d`|101|2 / 2 / 0；已核残留、错误切版|
|`cargo test --locked --offline -j4 -p studio-desktop reordered_deck_manual_png -- --nocapture`|`native-red.log` `d76a4355ce9da6d65f75ab0eb148753f0a4d68bc1f973a9a75a69a93fe7b14ce`|101|2 / 2 / 0；同基线重放|
|`pnpm --filter '@studio/desktop' exec vitest run src/__tests__/resume.test.ts`|`ui-after.log` `0e0f5312e0161b052ea5568f3fc565e16439d2e98ba2208edaeedbbd660165ed`|0|17 / 0 / 0；第一轮|
|`pnpm --filter '@studio/desktop' exec vitest run src/__tests__/resume.test.ts src/__tests__/project-version-actions.test.ts src/__tests__/legacy-migration.test.ts`|`ui-regression.log` `bf7037ebf0a5c38c4a1684aae0ba9e6682937a278f4758b1b033ffa022c03b4d`|0|26 / 0 / 0|
|`cargo test --locked --offline -j4 -p studio-desktop --lib project:: -- --nocapture`|`native-green.log` `9559fb6f10930e1c09d29d58689142654cc0c883189ffbeb11ddaf80f61b68c4`|101|7 / 2 / 0；并行测试目录重名、Windows 副本目录读回缺少规范路径，两项已修|
|`pnpm --filter '@studio/desktop' exec vitest run src/__tests__/resume.test.ts src/__tests__/project-version-actions.test.ts src/__tests__/legacy-migration.test.ts`|`ui-green.log` `6685743bbd0073c23343fb682d1fbff61fa9e283e1cd8b6186b291d811afaf3f`|0|26 / 0 / 0|
|`pnpm run typecheck`|`typecheck.log` `3f6a69f3457651983285fca8dbbb06a04be22f5bc7c15a424e25e174d6d76445`|0|类型检查|
|`pnpm run typecheck`|`types-final.log` `3f6a69f3457651983285fca8dbbb06a04be22f5bc7c15a424e25e174d6d76445`|0|最终类型检查|
|`pnpm --filter '@studio/desktop' exec vitest run src/__tests__/resume.test.ts src/__tests__/project-version-actions.test.ts src/__tests__/legacy-migration.test.ts`|`ui-final.log` `06b24442491bba406f07345e88a173233a736cf165846012c125dda1b84cd280`|0|26 / 0 / 0；resume 19、相邻 4+3|
|`cargo test --locked --offline -j4 -p studio-store --test storage --test legacy_migration`|`store-green.log` `4768fac259460383260e8546798a2dbefe58a2f4eefc8b88f915495cbddbb8b7`|0|22 / 0 / 0（19+3），子进程不另算测试|
|`cargo test --locked --offline -j4 -p studio-desktop --lib project:: -- --nocapture`|`native-final.log` `a957af1f91bbdeb36c914ce0cca3d7df74001ce0cf2c1c78dd3fd888d341e3f7`|0|7 / 0 / 0；当时版|
|`cargo test --locked --offline -j4 -p studio-desktop --lib project:: -- --nocapture`|`native-accepted.log` `73ce71dc6d7251d606e58afec85f9a4e755074be77ea8f6f75080427d5940f15`|101|0；上轮 exe 仍打开，LNK1104；未执行测试|
|`cargo test --locked --offline -j4 -p studio-desktop --lib project:: -- --nocapture`|`native-verified.log` `86ed96199369948ffc2518b8a9d2c804449acaa3ee3d67095705d911f5141b50`|0|7 / 0 / 0；最终版，含旧核对凭据读回与新保存拒绝，21 本卡以外过滤|
|`cargo fmt --all -- --check`|`fmt.log` `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855`|0|格式检查|
|`git diff --check`|`diff-check.log` `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855`|0|差异检查|

**交接**：本卡产品和定向工程验证完成，交总调度独立复核。修改内容或环境后重跑对应命令。没有合并或发布授权；未启动下一卡。
