# 智课工坊 · Windows 安装、离线运行与回滚手册（ZK-28）

## 1. 分包结构
- **主程序包**：Tauri 2 Windows 客户端（依赖系统自带或离线安装的 WebView2 Runtime）
- **离线语音包**：`engines/TrainingVoiceOffline/runtime/`（CPU 推理运行时与模型，按 `resources/runtime-manifest/windows-cpu.json` 校验 SHA-256）
- **视频依赖包**：FFmpeg 与受许可字库（见 `resources/licenses/THIRD_PARTY_NOTICES.md`）

## 2. 安装与首次自检
1. 安装到用户目录（无需管理员权限），确保目标磁盘剩余空间 ≥ 6 GB。
2. 首次启动前可运行 `./scripts/doctor.ps1` 核对本机 Rust/WebView2/Office/离线运行时状态。
3. 脱机模式下所有云端模型字段自动隐藏，程序不发起任何外部探活请求。

## 3. 升级回滚与卸载
- 升级前自动备份 SQLite 工程库；若新版本库结构高于旧程序，旧程序将自动进入只读保护，不覆盖数据。
- 卸载程序仅移除安装目录，保留用户工程目录与已导出的成品目录。
