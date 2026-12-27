# FIX-07　题干全路径防泄题

P1　·　R09　·　[S07](../../tasks/S07.md)、[S02](../../tasks/S02.md)　·　硬依赖为零

**目标**　建题、改句、替读、重开、制作均守住思考段。

## 复现与修改

创建一道两选项题，正确答案为“乙项”，思考 6 秒。直接建题时输入“正确答案是乙项。”应被拦截。先建正常题，再从普通讲稿编辑器将题干旁白改为该句并逐句核对。基线待核数为零，原生 validate_draft 成功，制作时序把答案安排到思考段之前。

统一[建题检查](../../../../desktop/src/ipc/teachingPlan.ts#L53)、[普通修改](../../../../desktop/src/components/CueEditor/CueEditor.vue#L392)、[原生草稿](../../../../crates/domain/src/validate.rs#L766)及[进入制作](../../../../desktop/src-tauri/src/render_inputs.rs#L665)的配对约束。检查[媒体校验](../../../../crates/media/src/layout.rs#L98)是否真正进入运行路径。旧坏稿需能打开修正，不能无提示改写原句。

## 复验

- [ ] 直接创建、普通改句、仅改读法、词表展开、粘贴、旧稿重开、原生直接提交和制作开始使用相同否决输入。题干、字幕和实际送读不提前公布答案。
- [ ] 合法列出所有选项不应误判为泄题，讲评可正常说明答案。换答案、重排、撤销后绑定和审核有效性正确。
- [ ] 跑 offline-authoring、teaching-plan、s07-fixture、studio-domain 及题卡相关单测。先核出题、6 秒思考、讲评的时间线，FIX-13 在 F1b 实片复核画面与声音。

## 交回

按[执行约定](../README.md)和[验收方法](../ACCEPTANCE.md)记录改动、未验范围及真实退出码，依[模板](../receipts/README.md)写入本轮 receipts/FIX-07.md。只交此卡，后续调度由总负责人处理。
