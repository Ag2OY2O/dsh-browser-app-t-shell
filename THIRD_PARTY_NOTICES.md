# 第三方组件与归属

> **语言 / Language**：简体中文 | [English](THIRD_PARTY_NOTICES.en.md)

本项目自身以 [MIT](LICENSE) 发布。以下是随仓库分发的第三方代码及其授权。

## 1. DSH 官方命令行管理脚本

| 项 | 内容 |
|---|---|
| 文件 | `src/shell/vendor/command-manager.js`、`src/shell/vendor/runtime/cli/` |
| 来源 | DeepSeek Harness（`@deepseek-ai/dsh`）官方发行版内的同名脚本 |
| 版权 | DeepSeek Harness 项目及其贡献者 |
| 许可证 | MIT |
| 改动 | 增加 `DSH_MANAGED_ROOT` 环境变量支持，使其不依赖脚本自身位置反推目录（便携布局所需） |

## 2. 会话日志修复引擎

| 项 | 内容 |
|---|---|
| 文件 | `src/shell/vendor/session-log-repair/` |
| 来源 | [dsh-session-log-repair](https://github.com/jsoncode/dsh-session-log-repair) v0.2.0，作者 jsoncode |
| 版权 | Copyright (c) jsoncode |
| 许可证 | MIT |
| 改动 | 仅改一处 `import` 路径（vendor 后目录层级变化），修复逻辑未改动 |

## 3. Rust 依赖

见 `src/tauri/Cargo.lock` 与 `src/updater/Cargo.lock`。主要依赖：

| 依赖 | 用途 | 许可证 |
|---|---|---|
| `tauri` 2.x | 窗口、托盘、单实例 | MIT / Apache-2.0 |
| `tauri-plugin-shell` 2.x | 子进程管理 | MIT / Apache-2.0 |
| `serde` / `serde_json` | 序列化 | MIT / Apache-2.0 |
| `semver` | 版本比较 | MIT / Apache-2.0 |
| `open` | 兜底打开默认浏览器 | MIT |

## 4. 图标

`src/tauri/icons/` 下的应用图标为本项目自制，随项目以 MIT 分发。

## 使用 DSH 内核

本程序**不捆绑** DSH 内核；内核由用户自行放置到 `kernels/` 或通过环境变量指定。
内核本身的授权以其发行方为准（`@deepseek-ai/dsh` 为 MIT）。
