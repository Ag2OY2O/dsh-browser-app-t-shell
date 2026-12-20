# 贡献指南

> **语言 / Language**：简体中文 | [English](CONTRIBUTING.en.md)

感谢你愿意改进 DSH Browser App Shell。这个项目体积不大、依赖很少，上手成本不高。

## 这个项目是什么

一个 **Windows 便携版 DSH 桌面程序**：用系统浏览器（Chromium 系）的 `--app=` 模式渲染界面，
不内嵌 WebView2，因此比内嵌方案省一大块内存；所有数据都在程序目录内，整个文件夹拷走就能换机使用。

三层结构，改动时请不要越界：

| 层 | 位置 | 职责 | 禁止 |
|---|---|---|---|
| L1 程序 | `src/tauri/`（Rust） | 托盘、窗口、进程生死、调试后台 | import 内核、写内核数据 |
| L2 中间层 | `src/shell/`（Node） | 内核发现、拉起、探活、锁 | 写 UI 代码 |
| L3 内核 | `kernels/<ver>/` | 一切 DSH 功能 | 被本项目修改 |

**零耦合三戒**：不 import 内核、不解析内核配置树、不硬编码内核版本号。

## 快速开始（开发）

需要 **Node.js 24+** 与 **Rust 稳定版**。Windows 上还需要 Tauri 的构建依赖。

```powershell
# 1. 先停掉正在运行的程序，否则 exe 被锁、cargo build 报「拒绝访问」
Stop-Process -Name dsh-local-shell -Force -ErrorAction SilentlyContinue

# 2. 编译
cd src/tauri
cargo build

# 3. 运行
.\target\debug\dsh-local-shell.exe            # 托盘常驻
.\target\debug\dsh-local-shell.exe --debugger # 调试后台（4 个标签页）
```

内核默认从 `kernels/` 目录找；也可用环境变量指定（见 README「设置」）。

## 测试

```powershell
cd src/tauri; cargo test                      # Rust：单元 + 集成
cd ..\..; node --test src/shell/__tests__/*.test.js   # Node：编排逻辑
```

改动核心逻辑请一并补测试。CI 会跑这三类检查（见 `.github/workflows/ci.yml`）。

## 代码规范

- **注释写「为什么」，不写「是什么」**。特别是踩过坑的地方，把现象和原因留下。
- Rust 侧命名风格警告（`SetWindowTextW` 这类 Win32 API 原名）**不必强行改**，
  改了反而对不上文档。
- 面向用户的文案请说人话，不要用内部黑话。
- 提交前请确保 `cargo build` 与两类测试都通过。

## 提交与 Pull Request

- 一个提交做一件事，提交信息写清**改了什么、为什么改**。
- 不要提交 `data/`、`kernels/`、`runtime/`、`dist/`、`_bak/` 里的内容（都在 `.gitignore` 里）。
- PR 请说明：动机、改法、验证方式（跑了什么命令、看到什么结果）。

## 报告问题

请尽量提供：

1. 现象（截图或报错原文）。
2. 环境（Windows 版本、Node 版本、内核版本）。
3. 复现步骤。
4. 相关日志：`runtime/debugger.log`、`runtime/health.log`。

## 安全相关

发现安全问题请**不要**开公开 Issue，按 [SECURITY.md](SECURITY.md) 的流程私下报告。

## 我们怎么看待贡献

- **欢迎提 Issue 和 PR**。不管是报 bug、改进文档、修一个错别字，还是实现一个小功能，都很有价值。
- **会认真处理并给出答复**。维护者会在有时间时查看、回复并跟进，不会让合理的 Issue/PR 石沉大海。
- **长期维护的意愿**：希望这个项目在大家的协作下越来越好，变得更好用、更稳定。
- 不需要为了「刷存在感」做什么——发现问题、说清问题、帮忙改一点，就是对项目最好的帮助。

## 许可证

提交代码即表示你同意以 [MIT](LICENSE) 许可证分发你的贡献。
