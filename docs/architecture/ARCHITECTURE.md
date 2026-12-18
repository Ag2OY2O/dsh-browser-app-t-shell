# 架构说明

本文说明 DSH Browser App Shell 的真实结构、模块职责和关键约束。
内容以当前代码为准（`src/tauri/` 约 10200 行 Rust，`src/shell/` 与 `tools/` 约 2500 行 Node）。

## 1. 三层结构

| 层 | 位置 | 职责 | 禁止事项 |
|---|---|---|---|
| **L1 程序** | `src/tauri/src/*.rs` | 托盘、窗口、进程生死、调试后台、更新 | import 内核代码、写内核数据、解析内核配置树 |
| **L2 中间层** | `src/shell/*.js` | 内核发现、拉起、探活、锁、健康监视 | 写 UI 代码、关窗口 |
| **L3 内核** | `kernels/<ver>/` | 一切 DSH 功能（黑盒） | 被本项目修改 |

**零耦合三戒**：不 import 内核、不解析内核配置树、不硬编码内核版本号。
程序只通过 `node <内核>/node_modules/@deepseek-ai/dsh/lib/bin.js` 与 HTTP 探活和内核交互。

## 2. L1 模块（Rust）

| 模块 | 职责 |
|---|---|
| `main.rs` | 入口、托盘菜单、sidecar 拉起、单实例锁、窗口唤起、更新检查、几个测试钩子 |
| `debugger.rs` | 调试后台：Win32 原生窗口，四个页签（状态 / 日志 / 工作区 / 操作） |
| `kernel_update.rs` | 内核版本发现、远程查询、下载安装 |
| `node_check.rs` | Node 版本检查、PATH 刷新、错误提示文案 |
| `ops_maint.rs` | 后台运维动作：管理 dsh 命令、清理垃圾、迁移、会话修复 |
| `workspace.rs` | 工作区路径检查（**只读** `workspace.json`，只在用户确认后建目录） |
| `selfupdate.rs` | 程序自身更新检查与拉起更新器 |
| `dshcmd.rs` | 「管理 dsh 命令」对话框 |
| `confirm.rs` | 自绘确认框（支持关键词确认） |
| `envedit.rs` | 环境变量编辑面板 |
| `first_run.rs` | 首次运行引导（`--first-run`） |
| `manifest.rs` | 发布契约 `manifest.json` 的读写与兜底 |
| `aumid.rs` | 进程身份（任务栏图标归组） |

## 3. L2 模块（Node）

| 模块 | 职责 |
|---|---|
| `sidecar.js` | 常驻进程：拿锁、探活、维护 `runtime/shell-state.json`，派生子进程拉起内核 |
| `kernel-runner.js` | 内核发现与启动：端口探测、spawn、环境变量组装、停止内核 |
| `kernel-locator.js` | 内核目录查找（环境变量 → 便携目录 → 自动发现） |
| `health-watch.js` | 健康监视：定时探活，记录 `runtime/health.log` |
| `vendor/` | 第三方代码（见 [THIRD_PARTY_NOTICES.md](../../THIRD_PARTY_NOTICES.md)） |

## 4. 关键机制

### 4.1 启动时序

```
双击 → 程序起 → 托盘（约 1 秒）→ 建 Job Object
      → 并行：spawn sidecar（拉内核 8-11 秒）| 预热浏览器 | 后台工作区检查
内核就绪 → 浏览器 --app=<token URL> 开窗 → 句柄落盘
```

内核由 **sidecar** 拉起，不是由程序直接拉起——这样程序重启时内核可存活。

### 4.2 四把锁

| 对象 | 机制 | 位置 |
|---|---|---|
| 程序本体 | 命名 Mutex | `Global\\DshShellSingleInstance` |
| 调试后台 | 命名 Mutex | `Global\\DshShellDebuggerSingleInstance` |
| sidecar | 文件锁 + 进程名校验 | `runtime/sidecar.lock` |
| 内核（按版本） | 文件锁 | `runtime/kernel-<版本>.lock` |

校验必须用**进程名**（tasklist），不能用 `process.kill(pid, 0)`——PID 会复用。

### 4.3 Job Object

程序设置 `KILL_ON_JOB_CLOSE`：程序退出 → Job 句柄关闭 → sidecar 与内核连带被杀。
所以「重启程序但保留内核」是做不到的，托盘菜单文案已如实写明这一点。

sidecar 尝试用 `CREATE_BREAKAWAY_FROM_JOB` 脱离 Job，但前提是父 Job 设了
`BREAKAWAY_OK`；否则 `CreateProcess` 返回 `ERROR_ACCESS_DENIED(5)`。
代码里做了**失败回退**：被拒绝就退回普通启动，保证功能可用。

### 4.4 端口递进

3080 优先，占用则 3081→3090，用 `bind` 原子探测。
**绝不因端口被占就杀占用者**（曾有「僵尸清理」逻辑误杀用户进程，已删除）。

### 4.5 窗口识别

句柄优先（`IsWindow` 有效则前置）→ 标题串联筛选（标题 → 命令行含 `--app=` → 含 `127.0.0.1`）→ 开新窗。
必须先按标题过滤，否则每个窗口查命令行会弹几十个 PowerShell 黑窗。

### 4.6 数据根

| 变量 | 默认 | 作用 |
|---|---|---|
| `DSH_HOME` | `<程序目录>/data` | 内核的全部用户数据 |
| `DSH_AGENTS_HOME` | `<程序目录>/data/agents` | AGENTS.md 与 `skills/`（跨 Agent 共享的那份） |

两者都由 `kernel-runner.js` 在 spawn 内核时显式设置，保证便携。
用户可用 `DSH_LOCAL_SHELL_DATA_ROOT` / `DSH_LOCAL_SHELL_AGENTS_HOME` 覆盖。

## 5. 设计原则

1. **便携优先**：所有数据默认在程序目录内；相对路径以**程序目录**为基准，不用 cwd（桌面启动时 cwd 可能是 `C:\\Windows\\System32`）。
2. **不静默失败**：失败要留日志并在界面显示。
3. **不替用户改环境**：不主动设置系统环境变量；改 PATH 必须用户点按并二次确认。
4. **不杀不属于我们的进程**：只关确认是自己开的窗口、只停确认是内核的进程。
5. **不硬编码内核版本**：内核目录由发现逻辑决定，程序只读 `engines` 判断 Node 要求。

## 6. 技术选择与取舍

| 选择 | 原因 | 代价 |
|---|---|---|
| 系统浏览器 `--app=` 而非 Electron 内置 Chromium | 不内置一份 Chromium，不额外多一份浏览器进程 | 依赖机器上有 Chromium 系浏览器；无法用 JS 控制页面 |
| 系统浏览器 `--app=` 而非 Tauri + WebView2 | 不新起 `msedgewebview2` 进程组，直接复用日常浏览器进程 | 同上 |
| 内核交给 sidecar 拉起 | 程序重启时内核可存活 | 多一层进程，启动链路更长 |
| `workspace.json` 只读 | 直接写极易漏字段导致工作区插件拒载 | 工作区路径调整需用户在 DSH 界面里做 |
| 自绘 Win32 对话框 | 无需 UI 框架依赖，体积小 | 代码量大，高 DPI 需自己处理 |

### 三条路线对比（Electron / Tauri + WebView2 / 系统浏览器 `--app=`）

| 架构 | 是否内置内核 | 内存/进程特点 |
|---|---|---|
| **Electron** | **是**，自带一份 Chromium | 程序自带内核，日常浏览器又是一份；DSH 做浏览器自动化时再起自动化浏览器进程，多份同时驻留 |
| **Tauri + WebView2** | **否**，用系统 Edge 运行时 | 不下载/不打包内核，也更小；WebView2 有自己一套进程组（见下），但**会调优的话同样能省内存**，不是不能省 |
| **本项目**（系统浏览器 `--app=`） | **否**，复用用户日常浏览器 | 不新起浏览器进程，直接复用已在运行的进程；代价是依赖有 Chromium 系浏览器、无法用 JS 控制页面 |

### WebView2 进程模型与合流条件

WebView2 虽然是共享系统运行时，但按微软文档的进程模型：

| 事实 | 说明 |
|---|---|
| 自有一套进程组 | WebView2 应用有**自己的浏览器进程** + 一个或多个渲染进程 + GPU/音频等辅助进程（`msedgewebview2.exe`）。它复用 Edge 的引擎代码（同版本二进制可共享代码页），但**不会复用你正在用的 Edge/Chrome 的浏览器进程** |
| 进程组绑定「用户数据文件夹」 | 一个用户数据文件夹对应一套进程组；换一个数据文件夹就再起一套 |
| 多环境配置必须一致 | 同一用户数据文件夹的多个 `CoreWebView2Environment` 必须配置完全相同（例如 `Language` 不同都会导致创建失败） |
| 渲染进程还受站点隔离影响 | 不同 origin 的页面通常各起一个渲染进程 |
| 运行时版本会漂移 | 常青版随系统更新，版本随系统变化；固定版要自己打包（体积可观） |

所以想要和用户日常浏览器**合流**，条件（同运行时、同版本、同用户数据目录、同环境配置）很难保证；
但对会调参的团队来说，WebView2 仍可以通过进程选项、共享用户数据目录等方式压低内存——
它不是 Electron 那种必然内置内核的路线。

本项目选 `--app=` 的理由是：**不新起浏览器进程**，直接在用户现有浏览器里开一个无地址栏的窗口，
实现上最直接地复用那份已在运行的进程。

参考：Microsoft Learn《WebView2 应用的处理模型》`learn.microsoft.com/microsoft-edge/webview2/concepts/process-model`。

## 7. 测试

| 类型 | 位置 | 数量 |
|---|---|---|
| Rust 单元 + 集成 | `src/tauri/src/*.rs` 内 `#[cfg(test)]`、`src/tauri/tests/` | 24 + 3 |
| Node 单元 | `src/shell/__tests__/kernel-runner.test.js` | 25 |

CI 见 `.github/workflows/ci.yml`：updater 构建、shell 构建+测试+clippy（报告不阻断）、
Node 脚本语法检查、Node 单元测试。
