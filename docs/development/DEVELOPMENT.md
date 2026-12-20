# 开发指南

> **语言 / Language**：简体中文 | [English](DEVELOPMENT.en.md)

贡献流程与代码规范见根目录 [CONTRIBUTING.md](../../CONTRIBUTING.md)，这里补充环境与模块级细节。

## 环境要求

- Windows
- Rust 稳定版（`cargo`）
- Node.js（满足内核 `engines.node`，CI 用 24）

## 构建与运行

```powershell
# 改动前先停旧进程（否则 exe 被占用）
Stop-Process -Name dsh-local-shell -Force -ErrorAction SilentlyContinue

cd src/tauri
cargo build
.\target\debug\dsh-local-shell.exe              # 托盘常驻
.\target\debug\dsh-local-shell.exe --debugger   # 调试后台
```

## 目录地图

| 路径 | 职责 |
|---|---|
| `src/tauri/src/` | L1 主程序（Rust）：托盘、窗口、调试后台、更新等 |
| `src/updater/src/` | 更新器（独立小 Rust 程序） |
| `src/shell/` | L2 中间层（Node）：sidecar、内核启动、探活、锁 |
| `src/shell/vendor/` | 第三方代码（见 THIRD_PARTY_NOTICES） |
| `tools/` | 开发/发布/维护脚本 |
| `npm/` | npm 包装包 |
| `.github/workflows/ci.yml` | CI |

模块职责详见 [../architecture/ARCHITECTURE.md](../architecture/ARCHITECTURE.md)。

## 写代码前的约定

- **零耦合三戒**：不 import 内核、不解析内核配置树、不硬编码内核版本号。
- 失败要留日志并在界面显示，不静默吞掉。
- 改 `workspace.json` 需格外谨慎：外部改写容易漏字段导致工作区插件拒载。
