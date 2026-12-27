# FIX-Delivery：独立配音失败后的分段续做

这是 S08/S12 登记缺口的定向整改，不覆盖原卡失败记录。技术复核与真人核听是两件事。**原 F2、实际安装件、真人逐句核听及正式发布均未在本卡验证。**

- 责任：独立云端 GPT-6.2 Astra medium。冻结 HEAD `f2e72f582ae8f028ef7d22e572512ee8c2dd2bee`；含先前未提交改动的 627 项源清单 SHA-256 `86b5930f1ba4dc0642cdc45fb2a92aaf4057ada90171de75b18804f18a83a3ae`，逐项实核 627/627，暂存区空；未读取六个排除媒体。
- 修复前：原 S08 Windows 虚构测试身份和稿件的正式 F2 第三句 u0003 ASR 不一致；整稿 Python 输入守卫后 Rust 在此硬拒，按次临时目录析构；从旧日志不能宣称前两句均可复用或已听过。不能只搬 WAV 到新临时目录，真实参考绝对路径也是引擎键的一部分。
- 修复后：仅 Windows 当前进程、独立配音、当前活跃 Delivery 授权、同一数据根与原稿。旧完整 Python 守卫通过后，Rust 对没有待核标志的段逐段校验原文时间码、声道采样、目标读法、完整模型回执、信号、阈值、保护标记；仅保存通过的 WAV、原语音 JSON 与完整 ASR JSON。保留同一已授权参考录音及其原始 enrolment 描述的 DPAPI 密文以恢复同一合法参考输入，内存外不设索引，临时路径仅停放空目录。超过预算不保留；授权取消、讲师会话变化、过期、闲置、软件重启均不赋予后续复用权。万一密封/恢复证据失败，不交付。
- 重试时逐段匹配送读、停顿、原句、段 ID/顺序等，匹配者必须在原始生成器日志中同时有真实 TTS、ASR 命中，原三件证据摘要仍相同。新稿不跳过整稿 Python guard、Rust 校验、导出解码或最终人工确认。错误段不转成已听、已处理或最终输出。不改 Python、质量阈值、固定哈希清单、授权格式、数据库、外发、产品默认实验开关或发布流程。
- 实际源码：`crates/engine/src/voice.rs` 在受信整稿执行路径接入检查点；`crates/engine/src/delivery_retry.rs` 保存范围、期限、OS 账户密封、逐句来源与失效验证。精确前后哈希在 `.local/evidence/FIX-Delivery/fix-delta.json`；同目录增量 `FIX-Delivery.patch` 可相对冻结 627 项基线应用，非针对纯净 HEAD。未提交、推送或改主仓。

## 本轮证据

|验证|实际结果|
|---|---|
|源版本、保护范围|627 项 SHA 一致，Git 暂存无改动；两源码文件增量反向 `git apply --reverse --check .local/evidence/FIX-Delivery/FIX-Delivery.patch` 退出 0。|
|生成器、对齐与整稿 guard|云端 `python3 -B .local/evidence/FIX-Delivery/synthetic_engine_probe.py`：第一次替身缺少供 SciPy 检查的 `torch.Tensor` 类型，退出 1；仅修测试适配器，再跑退出 0。真实受信 Python 缓存与 guard 函数；数学波形、假 TTS/ASR，非真实读音/真人。初次 TTS 3、ASR 3，第三句比值 0.4 硬拒；只改第三句送读后 TTS 1、ASR 1，前二句三件证据字节不变，再次 `AUDIO_INPUTS_CURRENT 3`；同录音换路径负例正确拒绝。日志 `.local/evidence/FIX-Delivery/cloud-probe.log`。|
|Windows / DPAPI / Rust|见本次 Windows 运行后追加段；只有实跑过才计通过。|
|原生安装候选 F2、听音与完整文件|本 FIX 不重跑。由 S14 冻结安装候选后用原 F2 一次定向复验；确认前不得生成正式件，机器不得代真人听音。|

### Windows 真实执行补录

- 在 `{ISOLATED_S01_ISOLATED}` 核对 voice.rs 修前 `bd108f55b35b0e7a7dd7396e29486b1baad7ad0e10cab9fbad3acd9034250ee9`，delivery_retry.rs 原不存在。修前备份与逐次输出位于该隔离副本 `.local\evidence\FIX-Delivery-20261226`。不涉及用户主仓，不在真实私人素材上做实验。
- 首次 `cargo test --offline --locked -p studio-engine --lib delivery_retry -- --test-threads=1` 退出 101：夹具把直流常量作为合法音频，现有 WAV 信号守卫返回 `InvalidAudioSignal`。不改守卫，夹具改为正负交替方波。测试脚本一次字符串替换失败，帮助函数未插入，第二次编译明确报 `E0425: cannot find function signal`，退出 101；修测试夹具后原两项通过，退出 0。
- 最终 Windows 命令 `cargo test --offline --locked -p studio-engine --lib -- --test-threads=1`，退出 **0：23 通过、0 失败、2 个既有 ignored**。两项旧忽略为显式 Job 负例与万目录性能基准，本卡未重跑；未新增 ignored。实际 4 项新断言组覆盖：原质量硬阈值/信号/保护词；两好一坏、只保留两项原证据、DPAPI 拒绝乱序/错误材料/WAV 路径/改回执、无正式文件；改原稿/词表/速度/数据根/运行时根、新活会话即使同字段也不能读取；启动真实测试子进程检验无停泊内存、磁盘锚点为空，显式撤权及真实计时到期后清除并拒用。保留应用只读原稿、允许改失败句送读的原有原生入口。实际成功配音以最终批准的安装件测试为准。
- 最终两份源码 SHA-256：voice.rs `68dc8273a54aa52858f10527decf8f2e72887dc99747af362bb2c1c78de07b1d`；delivery_retry.rs `d089b58ad638ef27098afc1eb264571dc622790a074d997fe03c6b3786580d4a`。最终 Windows 与云端副本一致。
- 约束：独立配音是本机本用户单稿槽，并非任意项目共用缓存；未实测另一 Windows 登录账号。DPAPI 实际运行在当前账号，新授权/另数据根/真子进程为不同负例。测试子进程不代表真实安装应用跨账号演练。样本存储上限为合格段密文 96 MiB 加受限参考资料；无法安全续做则不宣称命中，仍不交付未经核验的文件。此修复不提速模型加载，不把机器 QC 当人工听音。未执行原 F2、正式 WAV/MP3、真实听音或 S14，保留原有 BLOCKED-LIVE。
