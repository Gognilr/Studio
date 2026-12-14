# 智课工坊　开发交接包

先看 [五步可点击设计稿](design/Studio.html)，再看 [整体 PLAN](PLAN.md) 和 [任务 LIST](LIST.md)。Windows 用户请先完整解压。交互稿为单文件 HTML，可在浏览器离线打开，无需安装组件。点击「继续制作」下第一门课可直接查看样片画面。

![样片预览界面](design/03-Preview.png)

## 三个入口

- **产品与设计**　[UI 和流程规格](design/UI.md) 包含 7 张截图、尺寸、排版、动效、每站状态及异常恢复。原型使用虚构内容，演示点击、编辑、字幕跟随、模拟任务和复看，不能制片。
- **开发模型**　[首卡可复制提示词](HANDOFF.md) → [ZK-01](tasks/ZK-01.md) → [30 卡依赖索引](tasks/index.json)。逐卡包含首选及备用模型、实现路径、验收用例与停止条件。当前 30 张客户端卡均待开发。
- **技术与验收**　[引擎与接口](spec/ENGINE.md)　[模型输入输出](spec/AI.md)　[24 项验收](spec/QA.md)　[技能审计](spec/SKILLS.md)　[技能 v1.1](skills-v1.1.zip)

## 可以重跑的检查

以下是交接包检查，不是未来 Rust 客户端门禁。执行前阅读脚本并使用合适的本机环境。`python checks/plan_test.py` 需要 jsonschema，核对卡片和前置关系、相对链接、技能 ZIP、示例 JSON 与拒绝变体。`python checks/ui_test.py` 需要 Python Playwright 和 Chromium，离线打开原型，不接入真人数据。加 --capture 会刷新 7 张截图。技能行为与实际 FFmpeg 测试命令在 SKILLS 中。

[交接包检查](checks/plan-result.txt)　[交互检查](checks/ui-result.txt)　[安装后技能检查](checks/skills-result.txt)

**边界**　交付的是方案、交互稿、协议、任务清单与修订技能，不含 Windows 产品源码、安装程序、模型权重、个人资料或任何 API Key。使用真实资料和调用计费接口按实际授权范围。现有工作区可直接接手，其他机器请核对离线运行环境与授权讲师来源。不要拿原有 v1.0 包内同名旧脚本覆盖本次修订。
