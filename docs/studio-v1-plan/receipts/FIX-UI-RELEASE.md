# FIX-UI-RELEASE｜末轮界面整改后工程候选再冻结

**本机自用普通 Windows Release 工程实物验证通过；Full 未通过，未安装、未启动或正式放行。** S13 原云端 GPT-6.2 Astra medium 执行，Ultra 总调度汇总。旧 BC4C 及其全部历史证据保持不改；不重复合成 F1/F2 或将原测试误标为最后 EXE 实测。

- 新隔离 Windows 源根 `{ISOLATED_FIX_UI_SOURCE}` 实际 HEAD `f2e72f582ae8f028ef7d22e572512ee8c2dd2bee`，493 个安全产品文件精确物化；旧 490 源与八条 UI 差异的 before/after 摘要均核对。未读复制五历史音频、旧 ZIP、模型或真实业务素材，未修改原仓或旧证据根。
- 实际 `pnpm install --offline --frozen-lockfile` 0，110/110 缓存复用，下载 0，12.1s。第一次常规 Release 实际 Vite 140 模块、3.45s 成功，但 Tauri winres 资源编译失败，实际首报 `Are you sure you have RC.EXE in your $PATH or ${RC_$TARGET} or $RC is set?`，Rust 101 / 外层脚本1。Windows SDK 10.0.26100.0 x64 现有 `rc.exe` 真实探针编译本次 resource.rc 0，58,836B。仅此次构建进程显式已有RC绝对路径，未改源码、SDK和系统配置。
- 原 `scripts/build-private-candidate.ps1` 再执行一次真实0，Vite 140 模块 3.61s、Rust Release 3m22s（`--locked --offline --release -p studio-desktop --features tauri/custom-protocol`）。构建前后同493项产品树 `fd4b7096bda44cdec9b277f36e7785839bc64b5a040826ab23c2a3cb71ba90a0`，source-before/after 文件 SHA 均 `63fd712ec7b71821d2034e2a7bee89f6b5cb62f670a73696243907a10777b63e`，空暂存。四性能实验 OFF，声明 services=[]，正常账户使用时有效配置未另启动复验。
- 普通EXE `{ISOLATED_FIX_UI_SOURCE}\.local\private-release\studio-desktop.exe`，33,755,648B，文件版本0.1.0、IsDebug=false，SHA `7501c2132d8ea6951415c4050647d50d01dcb32d1886c2dc05932e45e780a43b`；同目录 private-candidate.json 独立SHA `2b3b64a008189e7241f21b16c122af73625928f8e62e44d47349b4437d3a9f0f`。此前旧 bc4c EXE 重新核对原SHA `679b9ca50fa85d6931b4cfcbfdb6e3e536abc85f73bb48ccbdfdb787bf1e1fbc` 不变。
- 原 `scripts/private-candidate.ps1 -Descriptor … -ExpectedSha … -Exe … -RuntimeRoot {ISOLATED_S01_ISOLATED}` 只读真实0；工程身份、EXE Win 文件版本/字节及真实独立运行时27,363项0差异，29.672s。Full实际1：缺真实N/N−1安装件/独立回执。自用免除外发签名不等于真实安装与回退通过。原S14 490源及媒体结论仅作为不变 Rust/Py/锁的既有证据，不换作新493真实应用启动或成片。
- 本机独立精确交接小回执 `{ISOLATED_FIX_UI_SOURCE}\.local\REFREEZE.json` SHA `bc8dbb4a8f40beb53a9ec4982e69888aca3e9719837da5bad185b3a8a35e1a6d`，含 deps0、首Release1、SDK恢复Release0、private-verify0、Full1 原日志退出和摘要。保留实际本机可复核证据，EXE不纳入源码压缩包。
- 原主仓只读核对时间 2026-12-27 00:26:40 JST：main、HEAD `f2e72f582ae8f028ef7d22e572512ee8c2dd2bee`、status --porcelain 空，三命令0。原主仓没有fetch、写入、清理、暂存、提交或推送；无本机 Codex。没有启动/安装真实应用、部署或发布。
