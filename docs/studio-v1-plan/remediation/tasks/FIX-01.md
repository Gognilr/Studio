# FIX-01　补图异常与失败副本

P1　·　R01、R02　·　[S04](../../tasks/S04.md)、[S11](../../tasks/S11.md)、[S10](../../tasks/S10.md)　·　硬依赖为零

**目标**　修改授课对象后仍提示缺图，复制失败重开不切版。

## 复现与修改

- R01　在 [resume.test.ts](../../../../desktop/src/__tests__/resume.test.ts) 和 [原生项目测试](../../../../desktop/src-tauri/src/project.rs)建立同一输入。第一页原图有效，另选手工 PNG，核对该页，保存并损坏补图。重开只改授课对象，触发序号 9 → 10 后第二次重开。基线中图片引用丢失，缺图告警消失，原图进入制作，已核名单仍含该页。前端检查保存载荷，原生用真实 SQLite 及图片校验核实最终选图。
- [session.ts](../../../../desktop/src/stores/session.ts#L310) 和 [editor.ts](../../../../desktop/src/stores/editor.ts#L387) 分开保存选择的图像身份及临时显示状态。[图片校验](../../../../desktop/src-tauri/src/project/images.rs#L110)须保留缺失引用并阻断制作，或明确阻止不安全的保存并保留用户改动。只有明确撤销或修复后才能改变实际选图。图像内容改变要使相关审核、样片与签收失效。
- R02　用同一坏图项目创建版本。旧版为 1，基线返回 WORKSPACE_SAVE_FAILED，重开却是 2 且 workspace 和 deck 均空。[版本复制](../../../../desktop/src-tauri/src/project/migration.rs#L92)与[活动版本写入](../../../../crates/store/src/lib.rs#L675)需协调。先验证副本所需材料再切换活动指针，覆盖持久化失败与进程中断后的恢复。

## 复验

- [ ] 两次重开后不能默默使用另一张图。修复同内容和重选字节相同的原图不应增加无意义的版本或待核项。换不同图、撤销、页面重排均按实际逻辑页处理。
- [ ] 复制失败重开仍是完整旧版。验证补图失败、编排写入失败、提交前后中断和重试，不留下可打开的半成品。成功复制可独立编辑，不继承旧签，不覆盖原件。
- [ ] 执行 resume.test.ts、studio-desktop 项目测试与 studio-store 的 storage、legacy_migration，分别留保存请求、已核名单、活动版本及制作选图摘要。

## 交回

按[执行约定](../README.md)和[验收方法](../ACCEPTANCE.md)记录改动、未验范围及真实退出码，依[模板](../receipts/README.md)写入本轮 receipts/FIX-01.md。只交此卡，后续调度由总负责人处理。
