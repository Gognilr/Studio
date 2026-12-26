---
version: "alpha"
name: "智课工坊 · 浅色制作台"
description: "Windows 桌面课件编辑、制作、复核。审计设计稿，未接入应用。"
colors:
  canvas: "#F3F5F7"
  surface: "#FFFFFF"
  subtle: "#F8F9FA"
  ink: "#20282F"
  secondary: "#505E69"
  muted: "#606D78"
  divider: "#D9DFE4"
  control: "#7C8892"
  primary: "#00665C"
  primaryHover: "#004F47"
  onPrimary: "#FFFFFF"
  selected: "#E1F1EE"
  focus: "{colors.primary}"
  success: "#246834"
  warning: "#8B5000"
  failure: "#AB3027"
  running: "#235B91"
typography:
  title: {fontFamily: "Microsoft YaHei UI", fontSize: 20px, fontWeight: 600, lineHeight: 28px}
  section: {fontFamily: "Microsoft YaHei UI", fontSize: 16px, fontWeight: 600, lineHeight: 24px}
  script: {fontFamily: "Microsoft YaHei UI", fontSize: 16px, fontWeight: 400, lineHeight: 26px}
  body: {fontFamily: "Microsoft YaHei UI", fontSize: 14px, fontWeight: 400, lineHeight: 22px}
  control: {fontFamily: "Microsoft YaHei UI", fontSize: 14px, fontWeight: 600, lineHeight: 20px}
  meta: {fontFamily: "Microsoft YaHei UI", fontSize: 12px, fontWeight: 400, lineHeight: 18px}
  time: {fontFamily: "Consolas", fontSize: 13px, fontWeight: 400, lineHeight: 20px}
spacing:
  hair: 2px
  xs: 4px
  sm: 8px
  md: 12px
  lg: 16px
  xl: 24px
  xxl: 32px
rounded:
  flat: 0px
  tag: 2px
  control: 4px
  overlay: 8px
components:
  surface:
    backgroundColor: "{colors.surface}"
    rounded: "{rounded.flat}"
    shadow: "none"
  action:
    backgroundColor: "{colors.primary}"
    textColor: "{colors.onPrimary}"
    rounded: "{rounded.control}"
    height: "32px"
    focusWidth: "2px"
    focusOffset: "2px"
  row:
    height: "32px"
    selectedColor: "{colors.selected}"
    dividerColor: "{colors.divider}"
  overlay:
    rounded: "{rounded.overlay}"
    shadow: "0 6px 20px rgba(25, 36, 45, 0.14)"
  workspace:
    minWidth: "1024px"
    middleWidth: "1200px"
    wideWidth: "1440px"
    compactHeight: "739px"
    headerHeight: "44px"
    footerHeight: "40px"
    toolHeight: "36px"
    timelineHeight: "104px"
    timelineCompact: "72px"
    iconSize: "16px"
    strokeWidth: "1.5px"
---

## Overview

让制作者持续看见课件、当前语段和下一项决定。主要工作面为白色，文字优先，工具条不抢画面。仅作评审交接。保留课程画面和用户自带的颜色。

来源标记贯穿本文件与方案。[G 仅指文件格式](https://github.com/google-labs-code/design.md#token-schema)，YAML 使用现有分组，阴影、窗口阈值置于 components 的自定义属性。[S 指任务结构、缺数退路、布局复验](https://github.com/jiayuxiaochaoren/saas-ui-composer/blob/main/saas-ui-composer/SKILL.md)。[M 仅指排版、组距、颜色与层次](https://github.com/MengTo/Skills/blob/main/agent-skills/ui/no-ai-design-slop/SKILL.md)。U 为本轮明确要求，O 为我的产品判断。所有具体数值、宽度分配、颜色和交互方案均属 O。未套用任何参考主题。

## Colors

| 用途 | 令牌 | 规则与来源 |
|---|---|---|
| 底、纸面、表头 | canvas / surface / subtle | 浅色中性灰，切换面板靠分隔线。U、M、O |
| 正文、次要、辅助 | ink / secondary / muted | 均用于白底或浅底。不可用透明度压低正文对比。M、O |
| 分界、可操作边界 | divider / control | 分界线只组织阅读，表单和交互边界独立可见。M、O |
| 唯一强调色 | primary / primaryHover / onPrimary / selected / focus | 深青只给当前选择、主动作和键盘焦点。选中行还必须有标记。U、O |
| 状态 | success / warning / failure / running | 限已验证、需处理、失败、运行中。状态图形旁带准确文字。未开始和跳过用中性色。U、O |

## Typography

| 角色 | 字号／行高 | 应用 |
|---|---|---|
| title / section | 20／28、16／24 | 每个工作区至多一个页标题，项目名长则截断可查。M、O |
| script / body | 16／26、14／22 | 讲稿保留段落边界，原文与发音并排找差异。M、O |
| control / meta / time | 14／20、12／18、13／20 | 12 仅限辅助信息，时码、金额等宽对齐。M、O |

字体优先调用系统已装字体，中文回退 Microsoft YaHei、系统无衬线，数字回退等宽族。无需随包复制字库。O

## Layout

以内容视口的逻辑像素判档，窗口边框、系统缩放由宿主处理。顶栏 44、工具条 36、底栏 40。组内间隔 4 或 8，列间 12，主区边距 12 或 16，组间 16 或 24。常规行高 32，含解释行 44 起，可随文本增高。S、M、O

| 宽度 | 审稿布局 | 其他工作区 |
|---|---|---|
| 1024–1199 | 页轨 136，主稿自适应。画面与原句在同一工作区切换，可固定对照。属性抽屉 320。 | 表格保留页、标题、状态、操作。详情按选中项打开。代表片画面占主区，语段名单可收起。 |
| 1200–1439 | 页轨 156，画面自适应，稿件 360。备注与建议共用检查器。 | 导入与复核的详情宽 336。制作日志默认收起。 |
| ≥1440 | 页轨 180，画面自适应，稿件 416，可拖动。 | 详情 384，展示来源和差异。保留一条时间轴，不补统计卡。 |

高度 ≤739 时收摘要、缩时间轴至 72，画面等比适配，字幕另占最多两行，超出滚入全文。若可用工作区不足 1024×640，先折页轨再改单栏，允许内部滚动和键盘切换，禁止靠缩小系统字号解决。须同步复核宿主最小窗口约束。S、O

## Elevation & Depth

常规面板、表格、按钮无阴影，仅弹出菜单、对话框、抽屉使用 overlay.shadow。焦点为 2px 实线加 2px 间隔。U、M、O

## Shapes

列表和画布直角，紧凑状态标签 2，控件 4，浮层 8。仅时间轴拖柄等具有明确功能的圆形例外。图标统一采用 Lucide 线性图标集，默认 16，常规线宽 1.5，点击面至少 32。图标按钮提供中文可访问名和键盘提示。U、O

## Motion & Micro-interaction

不播放装饰动画。长任务显示当前阶段、已完成量、已核总量和预计剩余时间。未知总量收回百分比，样本不足显示“估算中”。暂停冻结估算，失败保留最后一条真实进度与可重试动作。无实际音频时只给时标及待生成说明。U、S、O

## Voice & Content Strategy

用任务语言表达“第几步、决定什么、下一步”。失败模板为“对象＋原因＋保留内容＋可执行动作”。示例“第 7 页图片与导入记录不符，讲稿已保存。重新选择图片”。费用未知单列“待核账”。机器完成、人工复核、签收和导出各有独立状态。U、S、O

## Components

工具栏保留一个实心主动作。表格可筛选、键盘逐行操作、返回保留页与句。无权限保留解释和申请入口，缺少可验证字段收回对应指标。审批操作保留独立确认框。S、O

## Do's and Don'ts

禁止渐变主按钮、玻璃、光晕、装饰性英文、表情图标、统计卡墙、宣传大标题和填充数据。进度条只能消费有分母的可核验事件。保留真实波形、原稿证据和完整错误详情入口。U、M、S、O