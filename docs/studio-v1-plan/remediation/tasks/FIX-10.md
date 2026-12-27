# FIX-10　用途授权与工作区切换

P2　·　R12、R13　·　[S05](../../tasks/S05.md)、[S06](../../tasks/S06.md)、[S08](../../tasks/S08.md)　·　硬依赖为零

**目标**　缺权限可纠正，切到独立配音不继承课程选声。

## 复现与修改

- R12　仅有试听用途的讲师从③进入④。基线预检显示已授权，但 canProduce=false，页面没有开始、纠正授权或明确提示。检查 [App.vue](../../../../desktop/src/App.vue#L449)、[预检页](../../../../desktop/src/views/ProductionView.vue#L149)和[开始条件](../../../../desktop/src/stores/production.ts#L124)。将预检结论、禁用原因、可行操作与实际用途授权对齐。缺全课授权时提供授权或换声入口，返回保持已编辑内容。
- R13　选择一名课程讲师，经[声音面板](../../../../desktop/src/views/SpeakerSheet.vue#L105)进入独立配音。[原逻辑](../../../../desktop/src/stores/session.ts#L814)沿用课程讲师，基线模拟结果可直接具备交付资格。按 [U09](../../tasks/S08.md#L66) 隔离选声、授权用途、音轨、候选和核对状态。

## 复验

- [ ] 无权、仅回放、仅试听、可制作、可交付、已撤回和过期逐项对照 UI 与原生许可。不能扩大授权，正常复选后能继续。
- [ ] 课程→独立配音→课程来回两次，保留各自草稿，首次进入独立配音不继承课程讲师。覆盖迟到的试听、旧候选、撤权、途中取消和自动保存失败。
- [ ] 跑 speaker-rights-s05、voiceDraftFlow、production-receipts、s08-queue，并复测 FIX-03、FIX-04 的授权变化与任务保留。

## 交回

按[执行约定](../README.md)和[验收方法](../ACCEPTANCE.md)记录改动、未验范围及真实退出码，依[模板](../receipts/README.md)写入本轮 receipts/FIX-10.md。只交此卡，后续调度由总负责人处理。
