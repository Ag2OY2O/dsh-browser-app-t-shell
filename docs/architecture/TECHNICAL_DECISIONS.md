# 关键技术决策

> **语言 / Language**：简体中文 | [English](TECHNICAL_DECISIONS.en.md)

记录几个会影响架构的主要决定（简短 ADR 风格）。

## D1：用系统浏览器 `--app=` 而非内嵌内核（Electron）或 WebView2

- **背景**：减少浏览器内核内存占用；避免让用户额外安装运行时。
- **决定**：程序在检测到内核就绪后，以 `--app=<token URL>` 启动一个 Chromium 系浏览器窗口。
- **替代**：Electron（内置 Chromium）；Tauri + WebView2（共享系统运行时，独立进程组）。
- **理由**：
  - Electron 自带一份 Chromium，做浏览器自动化时还会多起浏览器进程，内存占用叠加；
  - WebView2 不内置内核、调优后也能省内存，但进程组与日常浏览器分开，合流条件繁琐，
    运行时版本随系统漂移；
  - `--app=` 不新起浏览器进程，直接复用日常浏览器。
  详见 [ARCHITECTURE.md](ARCHITECTURE.md)「三条路线对比」与「WebView2 进程模型与合流条件」。
- **后果**：依赖机器上有 Chromium 系浏览器；无法用 JS 控制页面；窗口共享浏览器 profile，
  同 profile 的扩展可读到页面 localStorage。

## D2：内核由 sidecar 拉起，不由主程序直接拉起

- **背景**：主程序可能退出/重启，但内核可以保持运行。
- **决定**：Node 常驻 sidecar 负责拉起内核、探活、写状态；主程序只负责托盘/窗口/进程管理。
- **后果**：多一层进程；启动链路更长；主程序退出时通过 Job Object 统一收口。

## D3：`workspace.json` 只读

- **背景**：外部工具改写它时若漏字段，会导致工作区插件校验失败、拒载。
- **决定**：程序不直接写 `workspace.json`（迁移等操作也遵循先备份、只按原样改写必要字段的流程）。
- **后果**：工作区路径修改在 DSH 界面进行；程序提供检查与迁移工具。

## D4：自绘 Win32 对话/确认框

- **背景**：不想引入完整 UI 框架，保持体积小。
- **决定**：调试后台、确认框、命令管理对话框都用 Win32 直接实现。
- **后果**：高 DPI 需自己处理；窗口/控件的平台细节多。

## D5：便携数据根与环境变量

- 启动 sidecar 时显式设置 `DSH_HOME` 与 `DSH_AGENTS_HOME`，把默认根从 `~` 改到程序目录；
  同时保留 `DSH_LOCAL_SHELL_DATA_ROOT` / `DSH_LOCAL_SHELL_AGENTS_HOME` 作为覆盖入口。

## D6：更新器独立进程

- Windows 上运行中的 exe 不能覆盖，更新只能「退出 → 替换 → 重启」。
- `update.exe` 负责等待主程序退出、替换文件、重启；不尝试热更新。

## D7：第三方代码最小化

- 只 vendored 两个必要项：官方 `command-manager.js`（管理 dsh 命令）与
  `dsh-session-log-repair`（会话日志修复，MIT）。见 [../THIRD_PARTY_NOTICES.md](../../THIRD_PARTY_NOTICES.md)。
