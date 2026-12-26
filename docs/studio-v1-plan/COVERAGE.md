# 从审核问题反查交付责任

[总览](README.md) · [按顺序派发](STATUS.md) · [审核原始判断与代码位置](AUDIT.md)

A01–A21 沿用原报告的连续编号，优先级不重新编号。每个单元格的卡号均可打开独立提示词。最后一列是最低核对点，全部断言仍以任务卡、[UI 规则](UI-ACCEPTANCE.md) 及 [QA](../../RustStudio-Plan/spec/QA.md) 为准。此表只描述覆盖关系，不表示已修复。

## 问题到任务

|原编号|优先级|问题|主责卡|联动与验证卡|关闭条件摘要|
|---|---|---|---|---|---|
|A01|P1|Windows 章节拼接|[M01](tasks/M01.md)|[M02](tasks/M02.md) [K01](tasks/K01.md) [W06](tasks/W06.md) [W09](tasks/W09.md)|包内 FFmpeg、原三项与两段复演都实际出片，保留安全参数及旧包。|
|A02|P1|中文题卡管道|[M02](tasks/M02.md)|[D14](tasks/D14.md) [K01](tasks/K01.md) [W06](tasks/W06.md)|三类编码、问答图和思考段无乱码与提前泄题，实帧有证据。|
|A03|P1|正式配音文本契约|[D01](tasks/D01.md)|[D02](tasks/D02.md) [D14](tasks/D14.md) [K01](tasks/K01.md) [W06](tasks/W06.md)|多段备注、长替读、Unicode 与字幕可逆，坏输入制作前能定位。|
|A04|P1|门禁假绿、E2E 占位与 CI|[G02](tasks/G02.md) [G03](tasks/G03.md) [G04](tasks/G04.md) [G05](tasks/G05.md)|[G01](tasks/G01.md) [T01](tasks/T01.md) [W01](tasks/W01.md)|故意失败、零用例和未执行都不能放行。完整工作区含原生壳。|
|A05|P1|安装、运行时和回退|[R02](tasks/R02.md) [R06](tasks/R06.md) [R07](tasks/R07.md)|[D06](tasks/D06.md) [G05](tasks/G05.md) [W02](tasks/W02.md) [W10](tasks/W10.md)|签名后实物双向核验，断网首启和双版本可退，保留新稿。|
|A06|P1|预置和个人声音用途|[R01](tasks/R01.md) [R03](tasks/R03.md)|[D12](tasks/D12.md) [U05](tasks/U05.md) [U09](tasks/U09.md) [W04](tasks/W04.md) [W09](tasks/W09.md)|五份逐件清权。回放不授予合成或新交付权，撤回跨重启生效。|
|A07|P1|模型与编解码器分发|[R04](tasks/R04.md) [R05](tasks/R05.md)|[R01](tasks/R01.md) [R06](tasks/R06.md) [G05](tasks/G05.md) [W10](tasks/W10.md) [Z01](tasks/Z01.md)|原文、来源哈希、转换、传递项、对应源码、渠道与成品逐件核清或排除。|
|A08|P2|语义改读保持已核|[D02](tasks/D02.md)|[D01](tasks/D01.md) [D12](tasks/D12.md) [U07](tasks/U07.md) [W04](tasks/W04.md) [W07](tasks/W07.md)|不得→可以、10→100 均要重核。改速不强迫重核原文。|
|A09|P2|外发、撤销、过期和计费|[D08](tasks/D08.md) [D13](tasks/D13.md)|[U06](tasks/U06.md) [W05](tasks/W05.md) [L01](tasks/L01.md) [L02](tasks/L02.md) [L03](tasks/L03.md)|缺窗重新确认，已发不改未发，未知不重试，实单分服务核账。|
|A10|P2|原样保存废掉媒体|[D03](tasks/D03.md)|[U02](tasks/U02.md) [W07](tasks/W07.md)|三次无改保存序号不变，失败编排仍允许补存。|
|A11|P2|样片范围、跳过和音轨|[D10](tasks/D10.md)|[U01](tasks/U01.md) [U08](tasks/U08.md) [W06](tasks/W06.md)|未抽查、过期和明确跳过分开，第二句定位准确，试听互斥。|
|A12|P2|真分章、回原句与教学入口|[D09](tasks/D09.md) [D14](tasks/D14.md)|[U07](tasks/U07.md) [U10](tasks/U10.md) [K01](tasks/K01.md) [W06](tasks/W06.md) [W09](tasks/W09.md)|无需云回包也能手工加题，两章成片回第 3 页改句不沿用旧签。|
|A13|P2|Office 与补图退路|[D07](tasks/D07.md)|[U04](tasks/U04.md) [W03](tasks/W03.md)|新旧 Office、无 Office、受信页图包、错图替换与撤销均可验。|
|A14|P2|进度及失败误报|[D04](tasks/D04.md)|[U03](tasks/U03.md) [U08](tasks/U08.md) [U09](tasks/U09.md) [W06](tasks/W06.md) [W07](tasks/W07.md)|只用可追溯回执，未知无比例，ETA 有样本，失败定位到段。|
|A15|P2|重开和关闭保护|[D05](tasks/D05.md)|[D03](tasks/D03.md) [U01](tasks/U01.md) [U03](tasks/U03.md) [U09](tasks/U09.md) [W07](tasks/W07.md) [W10](tasks/W10.md)|保存失败显式，进程暂停与重开续作可区分，旧人签清空。|
|A16|P2|三层复核宽严不一|[D11](tasks/D11.md)|[U10](tasks/U10.md) [P04](tasks/P04.md) [W09](tasks/W09.md)|有序场景、双声明、当前摘要、人工与系统确认逐层生效。|
|A17|P2|长课空间、超时、残留|[D06](tasks/D06.md)|[D12](tasks/D12.md) [P01](tasks/P01.md) [P02](tasks/P02.md) [W07](tasks/W07.md) [W08](tasks/W08.md)|按卷预留和清理、进程回收，撤权与低盘不损历史件。|
|A18|P2|账本测试文件锁|[T01](tasks/T01.md)|[G03](tasks/G03.md) [W01](tasks/W01.md)|冷、热、并发均无残锁，持续占用能报告原因。|
|A19|P3|复核反复全包读取|[P04](tasks/P04.md)|[P01](tasks/P01.md) [W08](tasks/W08.md) [W09](tasks/W09.md)|减少稳定候选的取帧读取，签收和交付仍需全验。|
|A20|P3|缓存与正式推理代价|[P01](tasks/P01.md) [P02](tasks/P02.md) [P03](tasks/P03.md)|[D02](tasks/D02.md) [D06](tasks/D06.md) [W08](tasks/W08.md)|记录实际启动、命中和重做次数，无未授权复用或质量降级。|
|A21|P3|设置错位与诊断|[D04](tasks/D04.md) [D13](tasks/D13.md)|[U03](tasks/U03.md) [U04](tasks/U04.md) [U06](tasks/U06.md) [U09](tasks/U09.md) [U10](tasks/U10.md) [Q01](tasks/Q01.md) [W05](tasks/W05.md) [W06](tasks/W06.md)|错误能定位，术语作用域和导出位置与实际一致，不含敏感材料。|

## 五批界面与证据提交点

|批次|开发卡|本批收尾|必查入口与状态举例|
|---|---|---|---|
|B0|[U01](tasks/U01.md) [U02](tasks/U02.md)|[U02](tasks/U02.md)|启动、项目库、迁移、版本、顶底栏与原生窗口。无项目、100 条长标题、只读、复制、焦点、缩放。|
|B1|[U03](tasks/U03.md)|[U03](tasks/U03.md)|④制作、进度、失败恢复与诊断。计时依据、缓存、低盘、未知总量、失败段、暂停与复开。|
|B2|[U04](tasks/U04.md) [U05](tasks/U05.md) [U06](tasks/U06.md)|[U06](tasks/U06.md)|①选页和补图、讲师、外发、模型设置和费用。无 Office、过期声音、缺费率、取消和待核账。|
|B3|[U07](tasks/U07.md) [U08](tasks/U08.md) [U09](tasks/U09.md)|[U09](tasks/U09.md)|②审稿教学、③代表片及独立配音。190 段、中文输入、原文与读法、真实视频、波形和局部重制。|
|B4|[U10](tasks/U10.md)|[U10](tasks/U10.md)|⑤核查、回原句、签收和交付。无候选、遗漏、拒签、签后修改、同名另存与写入失败。|

每张 U 卡提交三档同状态改前与改后图。收尾卡汇总批内各卡图和跨页操作，W06 以最终候选重新核对，W11 检查用户能否独立完成。原报告的浏览器示例不算改版效果证据。详见 [页面现状及操作路径](UI-BASELINE.md)、[布局与截图要求](UI-ACCEPTANCE.md)、[设计令牌](DESIGN.md)。

## 现场项到原 QA

|执行卡|沿用的原编号|范围|
|---|---|---|
|[W01](tasks/W01.md)|V00、V01、V03、V23|工作区和候选身份、门禁负例、协议与任务隔离|
|[W02](tasks/W02.md)|V00、V21|干净机离线安装与真实 WebView2|
|[W03](tasks/W03.md)|V07、V15|真实导页、图像差异和静态化退路|
|[W04](tasks/W04.md)|V08、V09、V18|声音和独立配音、跨账号撤销|
|[W05](tasks/W05.md)|V13、V14、V20 前置|凭据、受控服务、未知账单，禁止真实扣费|
|[L01](tasks/L01.md) [L02](tasks/L02.md) [L03](tasks/L03.md)|V20|逐服务真实调用与财务对照，仅在获准时执行|
|[W06](tasks/W06.md)|V04、V05、V10、V11、V15|原生五步操作、UI 实拍、视频与教学证据|
|[W07](tasks/W07.md)|V02、V03、V06、V09、V16、V19|中断、低盘、冲突、旧格式、重绑与权限不继承|
|[W08](tasks/W08.md)|V10、V11、V16|4 组 × 3 轮 × 3 工况，完整记录 36 次|
|[W09](tasks/W09.md)|V12、V17|完整核听、主审、拒签、交付与目录异常|
|[W10](tasks/W10.md)|V02、V21、V23|升级、故障注入、数据和程序回退、卸载|
|[W11](tasks/W11.md)|V22、V23|三位新手独立完成短课与单改|
|[Z01](tasks/Z01.md)|V00–V23|汇总每项原始证据、范围、复验及建议|

原 W05 分成本机验证和三个独立服务授权场景，按实际部署限定能力。原 W11 的最终证据汇总由 Z01 负责。K01 是早期已签内测件的 F1 检查，G05 是最终候选冻结，W01 起验证的版本应一致。

## 超出原编号但关系到验收的工作

- [G01](tasks/G01.md) 固定基准，保留原失败件及输入。没有原始快照时按 [重放条件](REPRO.md) 记录重建差异。
- [D12](tasks/D12.md) 补独立配音试听和导出之间的原生确认，保证 U09 的几个按钮有真实执行依据。
- [D13](tasks/D13.md) 补指定 Windows 凭据清理及按候选禁用服务，解决 W05 无清理路径和未验服务可能开放的问题。
- [D14](tasks/D14.md) 补离线手工题组与板书，避免 K01、W06、W11 以模拟模型建议冒充真实操作。
- [Q01](tasks/Q01.md) 核对 README、安装、发布及历史说法。旧 ZK 卡和原验收记录仍可追溯，不把历史数字改写成当前结果。
