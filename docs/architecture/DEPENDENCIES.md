# 依赖

> **语言 / Language**：简体中文 | [English](DEPENDENCIES.en.md)

## 运行环境

- **Windows**：使用 Win32 原生接口（托盘、单实例 Mutex、Job Object）。
- **Node.js**：内核是 Node 程序，主程序会检查版本是否满足内核 `engines.node`。
- **浏览器**：需要一个 Chromium 系浏览器（Chrome / Edge 等）用于 `--app=` 窗口。

## 主程序（src/tauri）Rust 依赖

| 依赖 | 用途 |
|---|---|
| `tauri` 2.x（`tray-icon` 特性） | 桌面程序框架：托盘、窗口、事件循环 |
| `tauri-plugin-shell` 2.x | 子进程管理 |
| `serde` / `serde_json` | 序列化 JSON |
| `semver` | 版本比较 |
| `open` | 兜底打开默认浏览器（当 `--app=` 不可用时） |

构建依赖：`tauri-build`。

## 更新器（src/updater）Rust 依赖

更新器是独立的轻量 Rust 可执行文件，负责等待主程序退出、替换文件并重启。
依赖见 [../../src/updater/Cargo.toml](../../src/updater/Cargo.toml)。

## Node 中间层（src/shell）与脚本（tools）

只使用 Node 内置模块，没有第三方 npm 依赖。

## vendored 代码

| 位置 | 来源 | 许可证 |
|---|---|---|
| `src/shell/vendor/command-manager.js` 与 `runtime/cli/` | DeepSeek Harness 官方 | MIT |
| `src/shell/vendor/session-log-repair/` | dsh-session-log-repair（jsoncode） | MIT |

详见 [../../THIRD_PARTY_NOTICES.md](../../THIRD_PARTY_NOTICES.md)。
