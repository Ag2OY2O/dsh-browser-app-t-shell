# Windows 进程与文件：平台约束笔记

> **语言 / Language**：简体中文 | [English](windows-process-and-files.en.md)

面向在 Windows 上做桌面程序/进程管理时会遇到的真实约束，以及本项目的对策。

## 运行中的 exe 无法覆盖（文件锁）

- **现象**：程序运行中执行 `cargo build` 或替换 exe 会报「拒绝访问」；更新不能直接覆盖。
- **原因**：Windows 不允许覆盖或删除正在运行的 exe，但允许改名。
- **对策**：更新器 `update.exe` 等待旧进程退出后替换文件再重启主程序；构建前先停进程。

## Job Object 与进程生命周期

- 主程序给子进程设置 `KILL_ON_JOB_CLOSE`：主程序退出时 sidecar 与内核会被一起结束。
- 想用 `CREATE_BREAKAWAY_FROM_JOB` 让子进程脱离 Job，需要父 Job 设了 `BREAKAWAY_OK`；
  否则创建进程会失败（`ERROR_ACCESS_DENIED`）。代码对此做了**失败回退**，退回普通启动。

## 窗口识别与进程判断

- 不要仅凭「端口被占」就杀占用者，只停命令行能确认是 DSH 内核的进程。
- 校验进程身份用**进程名**，不要只信 PID（PID 会复用）。

## 单实例与提权

- 单实例用命名 Mutex 做保护；第二次启动应唤起已有窗口而不是再开一个。

相关实现：`src/tauri/src/main.rs`、`src/tauri/src/selfupdate.rs`、`src/updater/src/main.rs`。
