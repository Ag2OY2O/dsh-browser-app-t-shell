# 故障排查

> **语言 / Language**：简体中文 | [English](TROUBLESHOOTING.en.md)

按「先看哪里」→「常见原因」的顺序整理。

## 启动类

| 现象 | 先看 | 常见原因 |
|---|---|---|
| 双击没反应 | `runtime/debugger.log` | 启动失败都会写在这里；单实例锁冲突、路径权限 |
| 窗口打不开 / 提示找不到浏览器 | 同上 | 需要 Chromium 系浏览器；用 `DSH_SHELL_BROWSER` 指定 |
| 内核起不来 | 调试后台「日志」页的 sidecar 输出；`runtime/health.log` | Node 版本不满足、内核目录缺失、端口被占用 |
| 打开窗口提示 127.0.0.1 拒绝连接 | `runtime/shell-state.json` 的 URL 是否过期 | 内核未启动或端口变了 |
| 页面提示 authentication required | `runtime/shell-state.json` 的 token | 旧 URL 的 token 已轮换；重新打开窗口 |

## 数据与工作区

| 现象 | 原因 / 处理 |
|---|---|
| 工作区「不存在」 | 工作区路径变了；调试后台「工作区」页查看，用「重建」按钮建目录 |
| 会话显示「未分组」 | 会话目录名与工作区路径的 `projectKey` 对不上；检查路径是否改过 |
| 「历史加载失败」 | 会话日志损坏；调试后台 →「操作」→「修复会话日志…」，修前自动备份 |
| 管理 dsh 命令提示失效 | 旧目录不在了；打开「管理 dsh 命令」或按提示移除失效登记 |

## 更新

- 更新失败会在 `runtime/update.log` 留下记录；`update.exe` 会等待主程序退出后替换。
- 更新过程中**不要**手动启动旧程序。

## 自己先做的操作

1. 打开调试后台（托盘右键 → 打开调试后台），看「状态」页。
2. 看「日志」页最近记录。
3. 提供问题时附上 `runtime/debugger.log` 与 `runtime/health.log`（先脱敏 token）。
