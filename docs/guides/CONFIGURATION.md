# 配置说明

> **语言 / Language**：简体中文 | [English](CONFIGURATION.en.md)

绝大多数情况下不需要配置即可正常使用。以下为可选环境变量与数据布局的完整说明。

## 环境变量

| 变量 | 作用 | 默认值 |
|---|---|---|
| `DSH_LOCAL_SHELL_KERNEL` | 直接指定内核目录（最高优先） | 自动查找 `<程序目录>/kernels/` 下最新 |
| `DSH_LOCAL_SHELL_DATA_ROOT` | 数据根目录（`DSH_HOME`） | `<程序目录>/data` |
| `DSH_LOCAL_SHELL_AGENTS_HOME` | AGENTS.md 与 skills 的共享根（`DSH_AGENTS_HOME`） | `<数据根>/agents` |
| `DSH_LOCAL_SHELL_PORT` | 内核首选端口 | 代码里的默认端口（占用时顺延） |
| `DSH_LOCAL_SHELL_PROFILE` | 内核 profile 名 | `web` |
| `DSH_SHELL_BROWSER` | 指定打开窗口的浏览器程序 | 系统默认浏览器（必须是 Chromium 内核） |

> 相对路径按**程序目录**解析，不是按当前工作目录。

## 数据目录

| 路径 | 内容 |
|---|---|
| `data/` | DSH 用户数据根（`DSH_HOME`）：会话、配置、插件数据等 |
| `data/sessions/` | 会话日志，按工作区路径的 `projectKey` 分组 |
| `data/storages/workspace.json` | 工作区登记表 |
| `data/agents/` | `AGENTS.md` 与 `skills/` |
| `kernels/<版本>/` | 内核目录（体积较大，按需安装） |
| `runtime/` | 运行状态与日志：`shell-state.json`、`debugger.log`、`health.log`、各类锁 |

## 自定义数据目录

设置 `DSH_LOCAL_SHELL_DATA_ROOT` 即可把数据放到别处（例如非便携的系统目录）。
注意：`runtime/shell-state.json` 的地址信息与内核端口绑定，换目录后可能需要重启程序。
