# 支持

> **语言 / Language**：简体中文 | [English](SUPPORT.en.md)

## 先看文档

多数问题在 [README](README.zh-CN.md) 里已经覆盖：

| 我想知道 | 看哪里 |
|---|---|
| 怎么安装、绿色版怎么用 | README「快速开始」 |
| 数据（会话/插件/凭据）放在哪 | README「数据在哪」 |
| 全局 AGENTS.md 放哪、技能从哪读 | README「AGENTS.md 放哪」「技能也从哪读」 |
| 怎么装 DSH 插件 | README「插件」 |
| 有哪些可选环境变量 | README「设置」 |
| 怎么更新 | README「更新」 |
| 从源码怎么构建 | README「从源码构建」 |

## 有问题时怎么问

请到 [Issues](https://github.com/Ag2OY2O/dsh-browser-app-t-shell/issues) 提问，尽量附上：

1. **现象**：截图或报错原文。
2. **环境**：Windows 版本、Node 版本（`node -v`）、内核版本（`kernels/` 下的目录名）。
3. **复现步骤**。
4. **日志**：`runtime/debugger.log`、`runtime/health.log`（分享前请自行脱敏 token）。

## 可以自己先做的排查

- **窗口打不开**：确认机器上有 Chromium 系浏览器（Chrome / Edge / Tabbit 等）。
- **内核起不来**：打开调试后台看「日志」页的 sidecar 输出；常见原因是 Node 版本不够或内核目录缺失。
- **会话显示「未分组」**：多半是工作区路径变了，去调试后台「工作区」页看路径是否还有效。
- **历史加载失败**：调试后台「操作」→「修复会话日志…」，会扫描并修复损坏的会话日志（修前自动备份）。

## 安全问题

**不要**开公开 Issue，请按 [SECURITY.md](SECURITY.md) 的流程私下报告。

## 本项目不提供什么

- 不提供 DSH 内核本身（内核由用户自行放置或由程序下载）。
- 不提供对内核内部功能的定制或插件开发支持（那是 DSH 项目的事）。
- 不承诺响应时限——这是一个由个人维护的项目，维护者会在有时间时处理。
