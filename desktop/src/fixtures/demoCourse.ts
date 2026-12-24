import type { DraftCourse, DraftUnit, VoiceTone } from '../ipc/types';

export interface DemoSlideMeta {
  page: number;
  title: string;
  sourceNotes: string;
  bodyText: string;
  hasChart: boolean;
  hasStaticizedAnimation: boolean;
  missingImage: boolean;
  sampleGenerated: boolean;
  imageDataUrl?: string;
}

export interface DemoSpeakerProfile {
  id: string;
  name: string;
  role: string;
  authorized: boolean;
  referenceText: string;
  sampleDurationMs: number;
  noiseWarning: boolean;
}

export type AnnotationKind = 'circle' | 'underline' | 'highlight' | 'arrow';

export interface AnnotationBox {
  id: string;
  kind?: AnnotationKind;
  page: number;
  unitId: string;
  label: string;
  triggerWord: string;
  /** Absent on legacy marks; existing source-normalized values are not silently changed. */
  coordinateSpace?: 'image-v1';
  /** Normalized coordinates [0..1] on the actual page image. */
  x: number;
  y: number;
  w: number;
  h: number;
}

export interface DemoUnitExtended extends DraftUnit {
  /** Real measured or estimated speech duration in ms (never fixed 8000ms). */
  duration_ms: number;
  reviewed: boolean;
  model_source?: string;
  ai_suggestion?: {
    narration: string;
    reason: string;
    base_text?: string;
    source_ref?: string;
  };
  /** Simulated waveform peak envelope (0.05..1.0). */
  peaks: number[];
  audioDataUrl?: string;
}

export interface DemoReviewIssue {
  id: string;
  severity: 'blocking' | 'audio' | 'visual';
  page: number;
  unitId: string;
  timestampMs: number;
  title: string;
  detail: string;
  hardFailure: boolean;
  resolved: boolean;
  resolution?: 'redub' | 'edit_script' | 'confirmed_ok';
}

export interface DemoReviewScene {
  id: string;
  page: number;
  unitId: string;
  kind: 'ink_end' | 'board' | 'quiz_question' | 'quiz_answer';
  label: string;
  timestampMs: number;
  reviewed: boolean;
  stale: boolean;
}

function deterministicPeaks(seed: number, count = 24): number[] {
  const peaks: number[] = [];
  let s = seed * 9301 + 49297;
  for (let i = 0; i < count; i += 1) {
    s = (s * 16807) % 2147483647;
    const raw = (s % 100) / 100;
    peaks.push(Number((0.18 + raw * 0.78).toFixed(2)));
  }
  return peaks;
}

export function createDemoSlides(): DemoSlideMeta[] {
  return [
    {
      page: 1,
      title: '工业现场安全巡检与应急处置（示例课程）',
      sourceNotes: '开场说明本次培训对象为一线班组长与新入职巡检员，目标是掌握巡检三步法。',
      bodyText: '工业现场安全巡检 · 班组实操微课',
      hasChart: false,
      hasStaticizedAnimation: false,
      missingImage: false,
      sampleGenerated: true,
    },
    {
      page: 2,
      title: '巡检前准备：个人防护与气体检测仪校准',
      sourceNotes: '强调四合一气体检测仪必须在洁净空气中归零，并检查电量和声光报警。',
      bodyText: 'PPE 穿戴清单 · 四合一检测仪归零 · 通信对讲机测试',
      hasChart: false,
      hasStaticizedAnimation: false,
      missingImage: true,
      sampleGenerated: true,
    },
    {
      page: 3,
      title: '核心流程：看、听、测、记四字巡检法',
      sourceNotes: '结合阀门压力表读数与异常异响，说明巡检记录为何必须现场即时回填。',
      bodyText: '1. 看仪表与渗漏  2. 听轴承与管路异响  3. 测温度气体  4. 记异常闭环',
      hasChart: false,
      hasStaticizedAnimation: false,
      missingImage: false,
      sampleGenerated: true,
    },
    {
      page: 4,
      title: '高压管线压力趋势与 MCP 联锁阈值图',
      sourceNotes: '解释图表中 0.85 MPa 预警线与 MCP 联锁切断逻辑。',
      bodyText: '压力趋势折线图 · 0.85 MPa 预警 · MCP 自动联锁切断',
      hasChart: true,
      hasStaticizedAnimation: false,
      missingImage: false,
      sampleGenerated: true,
    },
    {
      page: 5,
      title: '案例互动：发现法兰微渗后的第一步',
      sourceNotes: '先抛出三选一问题，留出 4 秒思考停顿，再揭晓正确处置顺序。',
      bodyText: '互动题：巡检发现法兰微渗，应先做什么？A. 立即带压紧固 B. 隔离警戒并上报 C. 继续巡检',
      hasChart: false,
      hasStaticizedAnimation: false,
      missingImage: false,
      sampleGenerated: false,
    },
    {
      page: 6,
      title: '应急撤离路线与集合点清点（原动画已静态化）',
      sourceNotes: '原 PPT 含路径飞入动画，导出时已静态化为最终路线图，讲稿需口头引导风向判断。',
      bodyText: '上风向撤离路线图 · 东门应急集合点 · 3 分钟人数清点',
      hasChart: false,
      hasStaticizedAnimation: true,
      missingImage: false,
      sampleGenerated: false,
    },
    {
      page: 7,
      title: '交接班台账与隐患闭环追踪',
      sourceNotes: '',
      bodyText: '隐患分级（一般/重大）· 整改责任人 · 复核签字闭环',
      hasChart: false,
      hasStaticizedAnimation: false,
      missingImage: false,
      sampleGenerated: false,
    },
    {
      page: 8,
      title: '课程总结与班组落地清单',
      sourceNotes: '复盘三个关键习惯：先校准再进场、异常不带压处置、隐患必留痕。',
      bodyText: '总结三原则 · 班组日检卡片下载',
      hasChart: false,
      hasStaticizedAnimation: false,
      missingImage: false,
      sampleGenerated: false,
    },
  ];
}

export function createDemoUnits(): DemoUnitExtended[] {
  const base: Array<{
    id: string;
    page: number;
    chapter: number;
    kind: DraftUnit['kind'];
    narration: string;
    tts_input?: string;
    duration_ms: number;
    pause_after_ms: number;
    reference: VoiceTone;
    ai_suggestion?: { narration: string; reason: string };
  }> = [
    {
      id: 'u-01',
      page: 1,
      chapter: 1,
      kind: 'lecture',
      narration: '大家好，欢迎来到工业现场安全巡检与应急处置微课。今天我们用十分钟理清一线班组最关键的巡检动作。',
      duration_ms: 6420,
      pause_after_ms: 480,
      reference: 'neutral',
    },
    {
      id: 'u-02',
      page: 2,
      chapter: 1,
      kind: 'lecture',
      narration: '进入装置区前，先把四合一气体检测仪放在洁净空气里完成归零，确认电量和声光报警都正常。',
      duration_ms: 5840,
      pause_after_ms: 420,
      reference: 'explanation',
      ai_suggestion: {
        narration: '进入装置区前，务必在洁净空气中将四合一气体检测仪归零，并逐一确认电量与声光报警灵敏。',
        reason: '口语节奏更紧凑，突出操作先后顺序',
      },
    },
    {
      id: 'u-03',
      page: 2,
      chapter: 1,
      kind: 'lecture',
      narration: '防静电工装、安全帽和护目镜缺一不可，对讲机频道要提前和主控室核对一致。',
      duration_ms: 5120,
      pause_after_ms: 500,
      reference: 'emphasis',
    },
    {
      id: 'u-04',
      page: 3,
      chapter: 2,
      kind: 'lecture',
      narration: '现场巡检记住四个字：看、听、测、记。先看压力表和管路接口有没有渗漏，再听轴承有没有周期性异响。',
      duration_ms: 7350,
      pause_after_ms: 450,
      reference: 'explanation',
    },
    {
      id: 'u-05',
      page: 4,
      chapter: 2,
      kind: 'lecture',
      narration: '来看这张压力趋势图。当管线读数逼近零点八五兆帕预警线时，MCP 联锁保护会进入待触发状态。',
      tts_input: '来看这张压力趋势图。当管线读数逼近 0.85 兆帕预警线时，M-C-P 联锁保护会进入待触发状态。',
      duration_ms: 6910,
      pause_after_ms: 520,
      reference: 'terms',
    },
    {
      id: 'u-06',
      page: 5,
      chapter: 2,
      kind: 'question',
      narration: '先考大家一个现场常见情况：巡检发现法兰微渗，你的第一步应该怎么做？思考四秒钟。',
      duration_ms: 5600,
      pause_after_ms: 4000,
      reference: 'question',
    },
    {
      id: 'u-07',
      page: 5,
      chapter: 2,
      kind: 'answer',
      narration: '正确答案是 B，先设置隔离警戒并立即上报主控，绝对不要带压紧固螺栓。',
      duration_ms: 4980,
      pause_after_ms: 500,
      reference: 'emphasis',
    },
    {
      id: 'u-08',
      page: 6,
      chapter: 3,
      kind: 'lecture',
      narration: '一旦触发撤离指令，先抬头看风向标，沿上风向通道快速前往东门集合点，三分钟内完成人数清点。',
      duration_ms: 6680,
      pause_after_ms: 460,
      reference: 'explanation',
    },
    {
      id: 'u-09',
      page: 7,
      chapter: 3,
      kind: 'lecture',
      narration: '这一页没有原始备注，目前依据页面正文整理：所有隐患按一般与重大分级登记，明确整改责任人并复核签字。',
      duration_ms: 7120,
      pause_after_ms: 480,
      reference: 'neutral',
    },
    {
      id: 'u-10',
      page: 8,
      chapter: 3,
      kind: 'summary',
      narration: '最后记住三条底线：先校准再进场、异常不带压处置、隐患必闭环留痕。感谢收看，祝大家平安巡检。',
      duration_ms: 6250,
      pause_after_ms: 600,
      reference: 'closing',
    },
  ];

  return base.map((item, idx) => ({
    id: item.id,
    page: item.page,
    chapter: item.chapter,
    kind: item.kind,
    narration: item.narration,
    tts_input: item.tts_input,
    core_ids: [`c-${idx + 1}`],
    reference: item.reference,
    speed: 1.0,
    temperature: 0.7,
    pause_after_ms: item.pause_after_ms,
    thinking_ms: item.kind === 'question' ? 4000 : 0,
    seed: 100 + idx,
    locked: false,
    question_id: item.kind === 'answer' ? 'u-06' : undefined,
    duration_ms: item.duration_ms,
    reviewed: idx === 0,
    ai_suggestion: item.ai_suggestion,
    peaks: deterministicPeaks(idx + 11),
  }));
}

export function createDemoCourse(): DraftCourse {
  const units = createDemoUnits();
  return {
    schema_version: 1,
    title: '工业现场安全巡检与应急处置（示例课程）',
    audience: '一线班组长与新入职巡检员',
    source_sha256: 'demo-sha256-9a7c31b2e4d801f6629b7e1c4a558f30',
    page_count: 8,
    chapters: [
      { id: 1, title: '入场准备' },
      { id: 2, title: '现场巡检与互动' },
      { id: 3, title: '应急与闭环' },
    ],
    core_items: units.map((u, idx) => ({
      id: `c-${idx + 1}`,
      page: u.page,
      text: `第 ${u.page} 页核心要点 ${idx + 1}`,
    })),
    units,
    critical_phrases: ['四合一气体检测仪', 'MCP 联锁', '不带压紧固'],
    protected_terms: ['MCP', 'MPa', 'PPE'],
  };
}

/**
 * Generates a 155-unit stress lesson for ZK-07 virtual list and jump-to-active-unit tests.
 */
export function createStressUnits(count = 155): DemoUnitExtended[] {
  const units: DemoUnitExtended[] = [];
  for (let i = 0; i < count; i += 1) {
    const page = Math.floor(i / 4) + 1;
    const duration = 3800 + ((i * 733) % 4900);
    units.push({
      id: `stress-u-${String(i + 1).padStart(3, '0')}`,
      page,
      chapter: Math.floor(page / 10) + 1,
      kind: 'lecture',
      narration: `第 ${page} 页第 ${(i % 4) + 1} 句：长课程滚动与同步定位测试语段（序号 ${i + 1}）。`,
      core_ids: [`sc-${i + 1}`],
      reference: 'neutral',
      speed: 1.0,
      temperature: 0.7,
      pause_after_ms: 400,
      thinking_ms: 0,
      seed: 1000 + i,
      locked: false,
      duration_ms: duration,
      reviewed: false,
      peaks: deterministicPeaks(i + 101, 18),
    });
  }
  return units;
}

export function createDemoSpeakers(): DemoSpeakerProfile[] {
  return [
    {
      id: 'spk-lin',
      name: '林老师 · 培训主讲',
      role: '女声 · 沉稳清晰',
      authorized: true,
      referenceText: '今天我们重点讲解工业现场巡检的四步操作规范，请大家留意仪表读数。',
      sampleDurationMs: 6200,
      noiseWarning: false,
    },
    {
      id: 'spk-chen',
      name: '陈工 · 设备实操',
      role: '男声 · 现场讲解',
      authorized: true,
      referenceText: '注意观察压力表指针变化，发现异常先隔离警戒再上报主控室。',
      sampleDurationMs: 5400,
      noiseWarning: false,
    },
  ];
}

export function createDemoAnnotations(): AnnotationBox[] {
  return [
    {
      id: 'ann-1',
      page: 4,
      unitId: 'u-05',
      label: '0.85 MPa 预警线',
      triggerWord: '预警线',
      x: 0.18,
      y: 0.28,
      w: 0.34,
      h: 0.18,
    },
  ];
}

export function createDemoReviewIssues(): DemoReviewIssue[] {
  return [
    {
      id: 'iss-block-1',
      severity: 'blocking',
      page: 5,
      unitId: 'u-06',
      timestampMs: 36500,
      title: '第 5 页互动题答案帧与提问重叠（硬失败）',
      detail: '机器校验检测到答案区在思考停顿结束前提前出现，无法通过误报放行，必须修改讲稿或重做该页。',
      hardFailure: true,
      resolved: false,
    },
    {
      id: 'iss-audio-1',
      severity: 'audio',
      page: 4,
      unitId: 'u-05',
      timestampMs: 28100,
      title: '第 4 页第 1 句，“MCP” 读音待核实',
      detail: '语音自检提示英文缩写连读偏快，建议点击听这一句确认或修改发音栏。',
      hardFailure: false,
      resolved: false,
    },
    {
      id: 'iss-visual-1',
      severity: 'visual',
      page: 6,
      unitId: 'u-08',
      timestampMs: 49200,
      title: '第 6 页原动画已静态化，请核对板书提示位置',
      detail: '确认上风向标注未遮挡东门集合点图例。',
      hardFailure: false,
      resolved: false,
    },
  ];
}

export function createDemoReviewScenes(): DemoReviewScene[] {
  return [
    { id: 'sc-1', page: 1, unitId: 'u-01', kind: 'ink_end', label: '第 1 页 · 开场笔迹终点', timestampMs: 4200, reviewed: true, stale: false },
    { id: 'sc-2', page: 2, unitId: 'u-02', kind: 'board', label: '第 2 页 · 校准清单板书', timestampMs: 10800, reviewed: false, stale: false },
    { id: 'sc-3', page: 4, unitId: 'u-05', kind: 'ink_end', label: '第 4 页 · MCP 预警标注终点', timestampMs: 28100, reviewed: false, stale: false },
    { id: 'sc-4', page: 5, unitId: 'u-06', kind: 'quiz_question', label: '第 5 页 · 互动题提问帧', timestampMs: 36500, reviewed: false, stale: false },
    { id: 'sc-5', page: 5, unitId: 'u-07', kind: 'quiz_answer', label: '第 5 页 · 互动题答案帧', timestampMs: 44100, reviewed: false, stale: false },
    { id: 'sc-6', page: 6, unitId: 'u-08', kind: 'board', label: '第 6 页 · 撤离路线板书', timestampMs: 49200, reviewed: false, stale: false },
  ];
}
