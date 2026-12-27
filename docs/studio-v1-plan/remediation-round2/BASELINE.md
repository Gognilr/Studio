# 开工核对与证据定位

[总入口](README.md) · [台账](STATUS.md) · [复验规则](ACCEPTANCE.md)

## 先确定开发起点

首轮整改已由开发模型交回。主仓的计划提交不包含那 120 个产品、测试和回执文件的变更。在只有计划的 main 上直接改代码会丢掉首轮修复。以交付的 **候选 C** 为起点，先识别当前目录是计划仓、已承接 C 的开发树，还是后续已改的第二轮工作树。

|核对对象|定位或 SHA-256|
|---|---|
|首轮 Git 基线| `d87085cd395235f4e487dfd0e42bc94093b3a2b1`，这是 Git 提交号 |
|原机 C| `E:/Studio-remediation-20261227`，基线上 87 个已跟踪变更、33 个新增，原始树和证据只读保留 |
|首轮交付包| C 下 `.local/delivery/Studio-V1-FIX01-14-整改交付.zip` · `1b968659531b5003266be962cad5787edb6f00a54a63b485d3f883deae6f22b1` |
|包内 delta.patch| `40d59a0c466e3707be7cade597fd963ccf0f3877b96b83a6c56e7c48a3803e4d` |
|C 源码指纹| 507 项 · `ca470f7c96fbf721dc6896d4c20e5da4c422f5e88a42fb22827167be038901f9` |
|C 普通 EXE| 35,983,872 字节 · `c57644a688b22a84ba603ef70971b0ecbc669a09d3ee3a38571526652230ab98` |
|C 私有描述符| `5ad900806eb5071031e495172f3d1fb2db83130cc02c2a20935487d3e73189f0` |
|本次复审原件| 主仓 `.local/evidence/independent-20261227-1615/`，下文所有取证相对路径均以此为根 |
|独立复审报告.md| `2452a20f4d10bd71d200d3e0dab8f77b602878f99a008ae167d122308ae16c75` |
|复审证据.zip| `1cee3a6a601366f24f4f30450bcf4bb18a0f618c45bd35f3e4e7435234462619`，包内 SHA256SUMS.txt 逐项复算 |
|本轮便携交接| 主仓本机 `.local/handoff/round2/Studio-R2-开发交接.zip`，含本轮文档、首轮交付包、首轮 120 项的原字节副本与复审证据包。无安装件、运行时、私人录音或模型。|

### 一次承接，后续只校验增量

1. 读 `git status --short --branch`、`git rev-parse HEAD`、`git diff --stat`、`git diff --cached --stat`、`git ls-files --others --exclude-standard`。核对实际分支、是否已有前卡成果以及首轮补丁范围。保留未提交改动。已有完整 C 时不要再应用补丁。续作时对照最新回执的 HEAD、差异和已交文件，不得要求回退到原始 C。
2. 首次接手只有计划仓时，由总调度在新的隔离工作目录承接。核首轮包及包内清单，基线与 `d87085c` 的差异应仅为已核过的计划文档，且不覆盖 manifest.json 的目标。首选按 manifest 的 120 个路径从 C 原件或便携包的 `candidate-C/` 取原始字节。先逐件核旧 Git blob 摘要、待新增项不存在、来源摘要和目标路径安全，再在干净副本写入。另一路径是按首轮包 README 在隔离基线上先 `git apply --check` 再应用一次。两条路径二选一，确认计划也可访问，不写回原件。
3. 原路径清单要逐项核对，不能只看文件数。执行 `python -I -B scripts/candidate_identity.py source`，记录真实 HEAD、tree、锁、清单、工具链和实验开关。直接承接的原字节应匹配 C。历史实测常规 Git 重放后 120 项中 51 项的字节与交付清单不同，507 个产品文件中 36 项不同，换行归一后文本相同，详见 `replay.log`、`eol.log`。若只能用补丁，逐件核实等价、单列新身份和受影响检查。无法解释的差异先隔离，不能把只含首轮计划的树当整改结果。
4. 核 `crates/domain/src/quiz.rs`、`scripts/snapshot_references.py`、`crates/media/src/reading-policy.json` 和首轮 `remediation/FINAL-REVIEW.md`。它们应在承接后存在。签收、实际运行和程序绑定看同一候选，描述符包含 HEAD，即使只改变计划提交也不得把旧描述符改字后当成新证。原始 C 的日志和构建物不要覆盖。
5. 缺少原机时用便携包。只有计划文档、无法取得候选或证明等价时，先做不依赖源码的样本准备，记录开发基线受阻。禁止从首轮旧代码猜测修复。没有运行时只影响相应的原生媒体检查。

## 复审证据索引

|归属|关键相对路径|原始观察|
|---|---|---|
|R01| `project/ui-replay2.log`、`project/native-fast.log`、`project/native-fast.py` | UI 旧请求重试，原生独立重开无当前编排 |
|R03| `project/driver.log`、`project/snapshot-extra.py`、`project/snapshot-extra.log` | 5/5 有效材料通过，两个坏索引的原生读回测试各 101 |
|R04| `audio/duplicate.log`、`audio/held.json`、`audio/native2.log` | 未变首句被误挂起 |
|R05、R06| `audio/focus.py`、`audio/focus.log`、`audio/focused.log`、`audio/native2-policy.log` | 9 组合中 7 个漏判，分别计数 |
|R08| `production/independent.test.ts`、`production/vitest.log`、`production/lost.log`、`production/conflict.log` | 三个状态失败，其中两个在 Edge 重现 |
|R09| `quiz-edge.log`、`quiz-ui/case-0.png`、`quiz-ui/case-1.png`、`production/media.log` | 原表达已拦，3 种改写在两层放行 |
|F2| `runtime.log`、`f2-current.log`、`private-C.log`、`f2-layout.py`、`f2-layout.log`、`historical-media.log` | 默认根环境拒绝，指定根在 u0003 质量拒绝 |
|冻结与验收| `audit-final.log`、`delivery.log`、`G1.log`、`full.log`、`复审覆盖索引.md` | 旧候选范围及限制，按条款查影响 |

脚本中的绝对路径及编译产物指纹只对原机有效。将反例转为仓库测试，断言修复后的正确结果。部分观察脚本以退出 0 记录缺陷，例如 native-fast 和 snapshot-extra 的外层驱动。必须读实际值和内部退出码。
