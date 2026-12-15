# ADR-0001: Windows Desktop Shell, Workspace Boundaries, and Security Baseline

- 状态：已采纳（M0 / ZK-01）
- 日期：2026-12-14

## 决策

1. **工作空间分层**：根 `Cargo.toml` 统一管理 `crates/{domain,store,jobs}` 与 `desktop/src-tauri`；`default-members` 设为三个核心纯 Rust crate，便于跨平台快速执行单元测试与静态检查，同时在 Windows 完整编译 `--workspace`（含 Tauri 2 WebView2）。
2. **前端栈**：`desktop/` 采用 Vue 3 + TypeScript `strict: true`（含 `noUncheckedIndexedAccess`）+ Pinia + Vite + Vitest + `pnpm` 锁文件，设计令牌严格对齐 `RustStudio-Plan/design/UI.md`。
3. **最小权限安全边界**：
   - `tauri.conf.json` 启用系统原生标题栏（`decorations: true`）、禁用 `withGlobalTauri`，设置严格 CSP（禁止远程脚本、对象与嵌套框架）。
   - `capabilities/default.json` 仅授予 `core:default`，禁止向 WebView 暴露任意 shell、文件系统或 SQL 插件。
   - 所有外部路径由 Rust 侧 `FileRefRegistry` 规范化并校验重解析点/根目录边界后签发短时、限用途、限项目的 `file_ref` 令牌。
4. **存储与并发**：`crates/store` 采用 SQLx + SQLite（WAL、外键约束、5s busy timeout）+ `BEGIN IMMEDIATE` 事务 + 同卷临时文件原子落盘与回执核验。
