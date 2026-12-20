# 数据文件与会话存储的坑

> **语言 / Language**：简体中文 | [English](data-and-sessions.en.md)

## 会话按 cwd 归组

- 内核按会话的 cwd 归组，会话目录名是 `projectKey(cwd)`，不是按 `workspace.json` 的 sessionIds 列表。
- 修改工作区路径时必须同步重命名 `sessions/<projectKey(旧路径)>`，否则会话会「丢失」；迁移工具会做这一步。

## workspace.json 不要乱写

- 外部工具改写它若漏字段，工作区插件校验失败会拒载，导致工作区功能不可用。
- 程序对它只读；迁移或修复时先备份、按原有结构改写必要字段，并支持回滚。

## 归档会话

- 归档不是移动文件，只是把会话 id 记进 `storages/workspace.json` 的 `global.archivedSessionIds`。
- 迁移时应合并 `archivedSessionIds` / `pinnedSessionIds`，否则归档标记会丢。

## 会话日志

- 会话日志是「多帧 zstd 拼接的 JSONL」，加载器要求每个事件 seq 连续。
- 两个写入者撞车会导致 seq 冲突 → 加载失败；修复工具保留存活链并丢弃重叠旧行，修前自动备份。

## 环境变量与数据根

- `DSH_HOME`（数据）与 `DSH_AGENTS_HOME`（AGENTS.md + skills）都由 sidecar 在启动内核时显式设置，保证便携。
- 相对路径按程序目录解析，不按当前工作目录。
