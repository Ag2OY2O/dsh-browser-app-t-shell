# 工程经验

这里记录有复用价值的平台与设计经验（不是施工记录）。每条尽量写清现象、原因与对策。

## Windows 文件锁与更新

- **现象**：程序运行中时 `cargo build` 或替换 exe 会报拒绝访问；更新不能直接覆盖。
- **原因**：Windows 不允许覆盖或删除正在运行的 exe（允许改名）。
- **对策**：更新器 `update.exe` 等待旧进程退出后替换文件，再重启主程序；构建前先停进程。

## Job Object 与进程生命周期

- 主程序给子进程设置 `KILL_ON_JOB_CLOSE`：主程序退出时 sidecar 与内核会被一起结束。
- 用 `CREATE_BREAKAWAY_FROM_JOB` 想脱离 Job，需要父 Job 设 `BREAKAWAY_OK`，否则创建进程会失败（`ERROR_ACCESS_DENIED`）；代码对此做了失败回退。

## 会话按 cwd 归组

- 内核按会话的 cwd 归组，会话目录名是 `projectKey(cwd)`，不是按 `workspace.json` 的 sessionIds 列表。
- 改工作区路径时必须同步重命名 `sessions/<projectKey(旧路径)>`，否则会话会丢失；迁移工具会做这一步。

## workspace.json 不要乱写

- 外部工具改写它若漏字段，工作区插件校验失败会拒载，导致工作区功能不可用。
- 程序对它只读；迁移或修复时先备份、按原有结构改写必要字段，并支持回滚。

## 端口回退与登录态

- 端口默认 3080，占用则向后找（到 3090）。端口变化会改变页面 origin。
- 后果：浏览器里按 origin 存的 DSH 登录态失效，需要重新登录。

## 共享 profile 的隐私面

- 默认 `--app=` 窗口跑在用户日常浏览器 profile 里，页面数据存在该 profile 的 localStorage，同 profile 的扩展可读。
- 对策：介意的话用 `DSH_SHELL_BROWSER` 指向专用浏览器副本（独立扩展、登录态、数据）。
