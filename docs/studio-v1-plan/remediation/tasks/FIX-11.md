# FIX-11　交付回执与登记

P2　·　R14　·　[S09](../../tasks/S09.md)　·　硬依赖为零

**目标**　目录、签收与文件不相符时不报完成，补记不重复交付。

## 复现与修改

在[前端导出逻辑](../../../../desktop/src/stores/production.ts#L490)使用受控 IPC。签收绑定 j-1、qc-1、三场景及 course.mp4 和 course.srt，选择虚构目录 A。返回目录 B、其他署名、只含不同摘要的 lesson.mp4 且 history_recorded=false。基线 exportCompleted 仍为 true。此反例只证实前端接受错误回执，尚无原生写错文件证据。

核对[原生交付](../../../../desktop/src-tauri/src/lib.rs#L1510)与[登记流程](../../../../desktop/src-tauri/src/review_delivery.rs#L406)。依当前交付契约关联签收与本次写出，逐件验证必要文件、路径、字节及散列，区分合法附加清单及不相干文件。考虑 Windows 路径和合法同名另存规则。存在实际写出但登记失败时保留可核对状态。

## 复验

- [ ] 对每个回执字段分别错配、缺件、重复件、过期返回及切项目后迟到执行负例。未核实结果不得显示完成或自动覆盖重试。
- [ ] 正常写出后逐件一致，登记失败、重启、重复补登记不重新交付或复活旧签收。后端拒绝失效许可、篡改媒体及签后换稿。
- [ ] 跑 production-receipts、review-scene-frames 和原生交付测试。无真实候选时保留受控证据，FIX-13 / W09 补真实完整视听和写出后复读。

## 交回

按[执行约定](../README.md)和[验收方法](../ACCEPTANCE.md)记录改动、未验范围及真实退出码，依[模板](../receipts/README.md)写入本轮 receipts/FIX-11.md。只交此卡，后续调度由总负责人处理。
