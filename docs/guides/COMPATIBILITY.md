# 兼容性

> **语言 / Language**：简体中文 | [English](COMPATIBILITY.en.md)

## 系统

- **操作系统**：Windows（依赖 Win32 托盘、单实例 Mutex、Job Object 等原生 API）。
- **高 DPI**：当前未专门适配，高分屏缩放下界面元素偏小。
- **界面语言**：目前仅支持中文。适配其他语言需要对自绘 Win32 UI 结构与布局做较复杂的调整，在项目进一步成熟前，个人开发者暂有心无力进行多语言 UI 适配。

## 运行环境

| 项 | 要求 | 说明 |
|---|---|---|
| Node.js | 满足内核 `package.json` 的 `engines.node` | 安装向导与启动时会检查并提示 |
| 浏览器 | Chromium 内核（Chrome / Edge 等） | 用于 `--app=` 窗口；Firefox 不支持 `--app=` |
| 端口 | 默认端口起，被占用则顺延 | 端口变化会导致浏览器 origin 变化，登录态失效 |
| 安装位置 | 用户可写目录（不要装到 `C:\\Program Files\\`） | 数据与内核就在安装目录内 |

## 已知限制

见根目录 README「已知限制」一节，以及 [../architecture/ARCHITECTURE.md](../architecture/ARCHITECTURE.md)。
