# 浏览器共用与隐私边界

> **语言 / Language**：简体中文 | [English](browser-profile-and-privacy.en.md)

## 共享 profile 的隐私面

- 默认 `--app=` 窗口跑在用户日常浏览器的 profile 里，页面数据（含登录态、token）存放在该 profile 的 localStorage。
- 同 profile 下安装的浏览器扩展能读到它。

## 对策

- 用 `DSH_SHELL_BROWSER` 指向一个专用浏览器副本，为 DSH 单独的扩展、登录态和数据环境。

## 端口回退与登录态

- 端口默认由代码给定，被占用则向后找。端口变化会改变页面 origin。
- 后果：浏览器里按 origin 存的 DSH 登录态会失效，需要重新登录。

## WebView2 的进程模型（为什么用 --app=）

- WebView2 有自己的一套进程组（浏览器进程 + 渲染进程 + GPU/音频等辅助进程），不会复用用户日常浏览器进程。
- 详见 [../architecture/ARCHITECTURE.md](../architecture/ARCHITECTURE.md)「三条路线对比」「WebView2 进程模型与合流条件」。
