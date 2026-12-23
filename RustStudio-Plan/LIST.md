# 任务总表　Windows 客户端 V1

按编号开卡，每张链接都是可交接的完整任务。状态由接手人回写本表。首卡 **[ZK-01](tasks/ZK-01.md)**。共 30 张客户端卡，建立方案、UI 样稿和技能修复均不等于客户端卡已通过。

- 列为建议模型族和推理投入，按宿主可用档位就近选择，记录实际模型和强度能否核实。开发模型与应用内 DeepSeek 等提供商分开。
- 初始 TODO。DOING、BLOCKED（写原因）、REVIEW、DONE 需附回执路径。依赖指**直接前置**，沿依赖递归检查。真实服务/机器/人员待验不得填通过。其余独立卡可继续。
- [工作协议与接手提示](HANDOFF.md) · [整体方案](PLAN.md) · [测试编号](spec/QA.md) · [五步原型](design/Studio.html)

| 卡号 | 里程碑与目标 | 前置 | 首选 | 备用 | 验收 | 状态及回执 |
|---|---|---|---|---|---|---|
| [ZK-01](tasks/ZK-01.md) | M0　建立独立工作区与环境诊断 | 无 | GPT-6（Codex）· 极高 | Claude Opus · 高 | V00 | REVIEW (`docs/progress/ZK-01.md`) |
| [ZK-02](tasks/ZK-02.md) | M0　定义课程模型、版本与输入校验 | ZK-01 | GPT-6（Codex）· 极高 | Claude Opus · 高 | V01 | REVIEW (`docs/progress/ZK-02.md`) |
| [ZK-03](tasks/ZK-03.md) | M0　本机项目库、原子保存与版本恢复 | ZK-02 | GPT-6（Codex）· 极高 | Claude Opus · 高 | V02 | REVIEW (`docs/progress/ZK-03.md`) |
| [ZK-04](tasks/ZK-04.md) | M0　Tauri 命令、资源访问与任务事件 | ZK-02、ZK-03 | GPT-6（Codex）· 极高 | Claude Opus · 极高 | V03 | REVIEW (`docs/progress/ZK-04.md`) |
| [ZK-05](tasks/ZK-05.md) | M1　建立视觉系统与五站窗口框架 | ZK-04 | Claude Opus · 高 | GPT-6（Codex）· 高 | V04 | REVIEW (`docs/progress/ZK-05.md`) |
| [ZK-06](tasks/ZK-06.md) | M1　导入、讲师与模型设置交互 | ZK-05 | Claude Opus · 高 | GPT-6（Codex）· 高 | V04,V08 | REVIEW (`docs/progress/ZK-06.md`) |
| [ZK-07](tasks/ZK-07.md) | M1　讲稿、样片与同步编辑工作台 | ZK-05、ZK-06 | Claude Opus · 高 | GPT-6（Codex）· 高 | V04,V05 | REVIEW (`docs/progress/ZK-07.md`) |
| [ZK-08](tasks/ZK-08.md) | M1　制作、复核、交付与首轮交互验收 | ZK-06、ZK-07 | Claude Opus · 高 | GPT-6（Codex）· 高 | V04,V05,V12 | REVIEW (`docs/progress/ZK-08.md`) |
| [ZK-09](tasks/ZK-09.md) | M2　受管进程、诊断与引擎清单 | ZK-03、ZK-04 | GPT-6（Codex）· 极高 | Claude Opus · 极高 | V03,V06 | REVIEW (`docs/progress/ZK-09.md`) |
| [ZK-10](tasks/ZK-10.md) | M2　PPTX 原件快照、页图与 Office 隔离 | ZK-06、ZK-09 | GPT-6（Codex）· 高 | Claude Opus · 高 | V06,V07 | REVIEW (`docs/progress/ZK-10.md`) |
| [ZK-11](tasks/ZK-11.md) | M2　讲师导入、授权与试音 | ZK-06、ZK-09 | GPT-6（Codex）· 极高 | Claude Opus · 极高 | V08 | REVIEW (`docs/progress/ZK-11.md`) |
| [ZK-12](tasks/ZK-12.md) | M2　本地讲稿与内容复核闭环 | ZK-07、ZK-10 | GPT-6（Codex）· 极高 | Claude Opus · 高 | V01,V05,V09 | REVIEW (`docs/progress/ZK-12.md`) |
| [ZK-13](tasks/ZK-13.md) | M2　分段配音、语音对齐与疑点处理 | ZK-09、ZK-11、ZK-12 | GPT-6（Codex）· 高 | Claude Opus · 高 | V08,V09,V10 | REVIEW (`docs/progress/ZK-13.md`) |
| [ZK-14](tasks/ZK-14.md) | M2　本地代表片与原生播放验收 | ZK-07、ZK-08、ZK-13 | GPT-6（Codex）· 高 | Claude Opus · 高 | V05,V09,V10,V11 | REVIEW (`docs/progress/ZK-14.md`) |
| [ZK-15](tasks/ZK-15.md) | M3　本机凭据、发送范围和预算 | ZK-04、ZK-06 | GPT-6（Codex）· 极高 | Claude Opus · 极高 | V13 | REVIEW (`docs/progress/ZK-15.md`) |
| [ZK-16](tasks/ZK-16.md) | M3　DeepSeek、千问和自定义接口适配 | ZK-09、ZK-15 | GPT-6（Codex）· 极高 | Claude Opus · 高 | V13,V14 | REVIEW (`docs/progress/ZK-16.md`) |
| [ZK-17](tasks/ZK-17.md) | M3　AI 课程规划、核心要点和出处 | ZK-12、ZK-16 | GPT-6（Codex）· 极高 | Claude Opus · 高 | V01,V14 | REVIEW (`docs/progress/ZK-17.md`) |
| [ZK-18](tasks/ZK-18.md) | M3　逐页起草、差异采纳与二次审稿 | ZK-07、ZK-17 | Claude Opus · 高 | GPT-6（Codex）· 高 | V05,V14,V15 | REVIEW (`docs/progress/ZK-18.md`) |
| [ZK-19](tasks/ZK-19.md) | M3　图片理解与可校正的标注建议 | ZK-10、ZK-17、ZK-18 | Claude Opus · 高 | GPT-6（Codex）· 高 | V07,V13,V15 | REVIEW (`docs/progress/ZK-19.md`) |
| [ZK-20](tasks/ZK-20.md) | M4　圈画、逐笔板书和互动题编排 | ZK-14、ZK-19 | GPT-6（Codex）· 高 | Claude Opus · 高 | V10,V11,V15 | REVIEW (`docs/progress/ZK-20.md`) |
| [ZK-21](tasks/ZK-21.md) | M4　全课队列、暂停恢复与增量生产 | ZK-09、ZK-13、ZK-14、ZK-20 | GPT-6（Codex）· 极高 | Claude Opus · 高 | V02,V03,V10,V16 | REVIEW (`docs/progress/ZK-21.md`) |
| [ZK-22](tasks/ZK-22.md) | M4　合成全课、字幕、章节与机器检查 | ZK-20、ZK-21 | GPT-6（Codex）· 高 | Claude Opus · 高 | V11,V12 | REVIEW (`docs/progress/ZK-22.md`) |
| [ZK-23](tasks/ZK-23.md) | M4　对照复核、主审记录与安全导出 | ZK-08、ZK-22 | GPT-6（Codex）· 极高 | Claude Opus · 极高 | V12,V17 | REVIEW (`docs/progress/ZK-23.md`) |
| [ZK-24](tasks/ZK-24.md) | M4　独立配音工作流 | ZK-11、ZK-13、ZK-21 | GPT-6（Codex）· 高 | Claude Opus · 高 | V08,V09,V18 | REVIEW (`docs/progress/ZK-24.md`) |
| [ZK-25](tasks/ZK-25.md) | M4　旧课迁移、最近项目和局部修订 | ZK-03、ZK-21、ZK-23、ZK-24 | GPT-6（Codex）· 极高 | Claude Opus · 高 | V02,V10,V19 | REVIEW（真实旧课副本 / 局部修订云端通过，Windows 壳待验；`docs/progress/ZK-25.md`） |
| [ZK-26](tasks/ZK-26.md) | M5　集成、隐私与故障回归 | ZK-15、ZK-16、ZK-23、ZK-24、ZK-25 | GPT-6（Codex）· 极高 | Claude Opus · 极高 | V00,V03,V13,V16,V17,V19 | REVIEW (`docs/progress/ZK-26.md`) |
| [ZK-27](tasks/ZK-27.md) | M5　真实模型最小验收与成本核对 | ZK-16、ZK-18、ZK-19、ZK-26 | GPT-6（Codex）· 极高 | Claude Opus · 极高 | V14,V20 | BLOCKED-LIVE (`docs/progress/ZK-27.md`) |
| [ZK-28](tasks/ZK-28.md) | M5　Windows 分包安装、离线运行与回滚 | ZK-09、ZK-23、ZK-24、ZK-26 | GPT-6（Codex）· 高 | Claude Opus · 高 | V17,V18,V21 | REVIEW (`docs/progress/ZK-28.md`) |
| [ZK-29](tasks/ZK-29.md) | M5　原生 UI、长课与新手走查 | ZK-08、ZK-25、ZK-26、ZK-28 | Claude Opus · 高 | GPT-6（Codex）· 高 | V04,V05,V16,V19,V21,V22 | REVIEW (`docs/progress/ZK-29.md`) |
| [ZK-30](tasks/ZK-30.md) | M5　形成可审阅候选并停止 | ZK-26、ZK-27、ZK-28、ZK-29 | GPT-6（Codex）· 极高 | Claude Opus · 高 | V20,V21,V22,V23 | REVIEW (`docs/progress/ZK-30.md`) |

**ZK-14/21/22/23 云端追加：** [真实整课生产候选及测量边界](../docs/progress/2026-12-23-native-course-candidate.md)。状态仍为 REVIEW，未签发 Windows 现场通过。

**V1 各线统一候选：** [开发功能、实际验收与 Windows 待验边界](../docs/progress/STUDIO-V1-CLOUD-INTEGRATION.md)。包含模型/富教案、真实整课、旧课迁移和局部修订，不改变表中独立验收状态。

## 分段演示与停止点

| 到卡 | 面向使用者的演示 | 不能宣称 |
|---|---|---|
| ZK-04 | 窗口、保存与重开、受限命令 | 已能制作课程 |
| ZK-08 | 假数据完整交互 | 真实语音、模型和媒体成功 |
| ZK-14 | 无密钥的本地代表片 | 已交付整课 |
| ZK-19 | 模型适配与建议差异、视觉确认 | 所有供应商均已实际联通 |
| ZK-25 | 首个完整本机生产流程 | 已在新电脑安装或获准分发 |
| ZK-30 | 候选、验证矩阵和缺口 | 获准上线 |
