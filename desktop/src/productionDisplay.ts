const stages: Record<string,string> = { preflight:'准备制作条件', voice:'离线语音合成', render:'音画制作', mux:'章节与全课封装', qc:'机器检查', completion:'制作结果' };
const statuses: Record<string,string> = { queued:'已排队', running:'进行中', checking:'准备中', pausing:'正在暂停', paused:'已暂停', interrupted:'已中断', low_disk:'磁盘空间不足', cancelled:'已取消', failed:'失败', error:'错误', blocked:'需处理', succeeded:'成功', ok:'通过', done:'已完成' };
export const displayStage = (s:string) => Object.hasOwn(stages,s) ? stages[s]! : s;
export const displayLogStage = (s:string) => Object.hasOwn(stages,s) ? stages[s]! : '未知阶段';
export const displayStatus = (s:string) => Object.hasOwn(statuses,s) ? statuses[s]! : '未知状态';
export const unitStateText = { done:'已完成', running:'处理中', queued:'排队中', error:'需处理' };
