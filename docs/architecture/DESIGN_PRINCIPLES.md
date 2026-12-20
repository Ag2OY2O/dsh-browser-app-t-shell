# 设计原则

> **语言 / Language**：简体中文 | [English](DESIGN_PRINCIPLES.en.md)

本页展开说明 [ARCHITECTURE.md](ARCHITECTURE.md) 第 5 节列出的原则，以及它们为什么这样定。

## 1. 便携优先

- 所有用户数据默认在程序目录的 `data/` 下（`DSH_HOME`）；共享的 AGENTS.md 与 skills 在 `data/agents/`（`DSH_AGENTS_HOME`）。
- 相对路径一律以**程序目录**为基准解析，而不是当前工作目录——从桌面或开始菜单启动时，
  cwd 常常是 `C:\Windows\System32`，相对 cwd 解析会指向错误的位置。
- 用户可以用 `DSH_LOCAL_SHELL_DATA_ROOT` 与 `DSH_LOCAL_SHELL_AGENTS_HOME` 覆盖，改用非便携位置。

## 2. 不静默失败

- 关键失败要有日志（`runtime/debugger.log`、`runtime/health.log`）并在界面提示。
- 不把错误吞成 `let _ = ...` 后假装成功；启动/更新/恢复失败要给出可行动的信息。

## 3. 不替用户改环境

- 程序启动不会设置系统环境变量、不写 PATH。
- 唯一会改用户 PATH 的功能是「管理 dsh 命令 → 安装」，必须由用户点击并确认；
  路径失效时只提示，不自动移除。

## 4. 不杀不属于我们的进程

- 绝不因为「端口被占」就杀占用端口的外部进程：只停命令行能确认是 DSH 内核的进程。
- 窗口只在能确认是自己开的（记录句柄或匹配浏览器 `--app=` 命令行）时才会被前置或关闭。
- 不碰非本项目的 node 进程。

## 5. 不硬编码内核版本

- 内核目录由发现逻辑（环境变量 → 程序目录 `kernels/` → 自动发现）决定。
- 程序只读取所选内核 `package.json` 的 `engines.node` 做 Node 版本检查，不写死版本号。

## 6. 单一真相、少写磁盘

- 写 `workspace.json` 极易因漏字段导致工作区插件拒载，因此程序对它**只读**；
  需要在用户确认后才执行的操作（如迁移、会话修复）都要先备份、可回滚。
- 退出/重启/更新都有明确的进程生命周期与 Job Object 约束，不能假设「重启程序能保留内核」。

详见 [ARCHITECTURE.md](ARCHITECTURE.md) 与 [../lessons-learned/README.md](../lessons-learned/README.md)。
