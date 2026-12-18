# DSH Browser App Shell

把 DeepSeek Harness 装进一个**便携**的 Windows 桌面程序，用你电脑上已有的浏览器内核开窗口。

> **这不是 DSH 插件**，是一个独立的 Windows 桌面程序。它启动并托管官方 DSH 内核，
> 本身不接入内核的插件体系、不需要 `dsh plugin` 安装。

## 为什么做这个

**Electron 架构**会**自带一份 Chromium**：程序本身就带浏览器内核，用户日常浏览器又是一份。
当 DSH 同时执行浏览器自动化任务时，程序和自动化会各自拉起浏览器进程，**多份进程同时驻留，内存占用翻倍**。

**WebView2 不内置内核**（复用系统 Edge 运行时），调得好也能省内存；
但它的进程组与用户日常浏览器是分开的，想复用进程内存需要运行时版本、用户数据目录、环境配置都完全一致，
条件繁琐，还要处理运行时版本随系统更新漂移的问题（详见 [docs/architecture/ARCHITECTURE.md](docs/architecture/ARCHITECTURE.md)「WebView2 进程模型与合流条件」）。

本项目走第三条路：**用系统浏览器的 `--app=` 参数开窗口**——不新起一套浏览器进程，
直接用用户已经在跑的那份。窗口没有地址栏、没有标签栏，看起来和原生应用一样。
代价是机器上要有 Chromium 系浏览器（Chrome、Edge 通常都有）。

便携化是附带的好处（数据、内核、工作区都在程序目录，整个文件夹拷走就能换机），
但工程深度不亚于解决内存问题本身。

### 适合谁

- **在使用 DSH 的同时需要它执行浏览器操作的人**：不想为此多开一份浏览器进程、多吃一倍内存。
- **需要部分便携性的人**：把会话、工作区、插件配置和内核放在程序目录，换机器接着用。
- **想用调试后台几个方便功能的人**：工作区体检、会话日志修复、内核/程序更新、环境变量管理等。

### 关于共用浏览器数据的隐私提示

本程序默认用你日常浏览器的 profile 打开窗口，窗口里的页面数据（含登录态、token）
与日常浏览共用同一份数据目录——**同 profile 下安装的浏览器扩展能读到它**。

- 介意的话：用 `DSH_SHELL_BROWSER` 指向一个**专用浏览器副本**，
  给 DSH 单独的浏览器插件、登录态和数据环境，DSH 的启动与自动化操作都跑在这个专属副本里。
- 不介意的话：保持默认即可，确保你信任自己日常浏览器里的扩展。

（传统 Electron 方案在 DSH 操作日常浏览器时同样存在较低的数据风险，原因类似；
本项目的这一点不是新增问题，但应当让你知道。）

## 它能做什么

- **一键开窗**：双击就启动，自动找到内核、起服务、打开窗口。窗口没有地址栏和标签栏，看起来就是一个独立应用。
- **随身携带**：会话、配置、插件、内核全在程序自己的文件夹里，整个拷到 U 盘就能换台机器接着用（细节见「数据在哪」）。
- **自动装内核**：第一次运行检查环境，缺内核自动下载；Node 版本不够会问你装不装（细节见「快速开始」）。
- **自动更新**：运行目录下的 `update.exe` 检查新版本，有就下载替换，全程不需要手动解压。
- **托盘常驻**：关窗口不退出，托盘图标可随时唤回；右键菜单能检查内核更新、打开调试后台。
- **调试后台**：内置一个 Win32 原生控制台，四页签（状态 / 日志 / 工作区 / 操作），能看内核状态、日志、工作区路径是否有效，也能执行重启内核、改环境变量等操作。
- **工作区体检**：扫描工作区配置，检查路径是否还存在；能看到每个工作区下有多少会话、有没有损坏。

## 快速开始

### 方式一：安装包（推荐）

从 [Releases](https://github.com/Ag2OY2O/dsh-browser-app-t-shell/releases) 下载 `setup.exe`，双击安装。

安装完成后会自动做三件事：

1. 复制程序文件、创建快捷方式
2. 检查内核，没有就下载最新版
3. 检查 Node.js 版本。不够会弹窗问你要不要代为安装
   - 同意：下载官方安装包装到系统，装完自动复检
   - 不同意：提示你自己装好后重新运行，本窗口 5 秒后自动关闭

全部就绪后弹窗告知，之后从开始菜单或桌面图标启动即可。

**每次重装都会重新检查 Node**，不复用上次结果——中间可能被卸载或换了版本。

**卸载时会问你要不要保留数据**（会话、工作区、运行时状态）。选保留的话，重装后数据还在。

### 方式二：npm

```bash
npm i -g dsh-browser-app-t-shell
dsh-shell
```

### 方式三：绿色版

下载 zip 解压到任意目录，双击 `dsh-local-shell.exe`。数据会自动落在同目录的 `data/` 下。

## 数据在哪

全部在程序目录内，不写系统目录，不碰注册表里的用户数据：

| 目录 | 内容 |
|---|---|
| `data/` | 会话、凭据、插件、配置 |
| `kernels/` | DeepSeek Harness 内核（按需下载） |
| `runtime/` | 运行时状态（端口、锁文件、日志） |
| `workspaces/` | 工作区目录 |

把整个文件夹搬走就行。**唯一的前提**：目标电脑要能读到这些路径，所以放在 U 盘、移动硬盘、任意本地目录都可以。

### AGENTS.md 放哪

DSH 会读 AGENTS.md 来了解你的偏好和约定。**在程序目录内有两个位置可以放**，都是全局生效、对所有会话起作用：

| 位置 | 说明 |
|---|---|
| `data/AGENTS.md` | **推荐**。文件直接放在 `data/` 下即可，目录本来就有 |
| `data/agents/AGENTS.md` | 也可以放这里。这个子目录默认不存在，需要时自己建一个 |

两个位置都会被读取，同时存在就都生效。日常用 `data/AGENTS.md` 最省事。

**为什么不用默认的 `~/.agents/`**：DSH 原本把「跨 Agent 共享的」全局配置放在用户家目录 `~/.agents/`。
那在程序目录之外——把程序拷到另一台机器，这份配置不会跟着走，还会读到那台机器上的旧文件。
本程序启动内核时显式指向 `data/agents/`，所以**配置全在程序目录内，整体搬走就完整迁移**。

**想改回共享？留了开关。**

上面那个默认位置是可以改的。设置环境变量：

```
DSH_LOCAL_SHELL_AGENTS_HOME=<你想用的目录>
```

| 设成什么 | 效果 |
|---|---|
| （不设） | `data/agents/`，便携优先（默认） |
| `~/.agents` | 跟本机其他 Agent 共用同一份配置与技能 |
| 任意绝对/相对路径 | 用你指定的 |

**这个变量同时管两处**，行为一致：

| 内核读什么 | 路径 |
|---|---|
| AGENTS.md | `<该目录>/AGENTS.md` |
| 技能库 | `<该目录>/skills` |

所以想要「便携但跟别人共享技能」这种混搭是不行的——两处一起走。这是内核的设计（那两样东西本就同源）。

**项目级 AGENTS.md**（放在具体项目目录里的那种）不受影响，仍然跟随工作区正常读取。
注意：如果把工作区设成用户家目录，那 `~/AGENTS.md` 也会被读到——这是 DSH 的既定行为。

### 技能也从哪读

DSH 扫描技能有 6 个根，本程序下全部在内或可控：

| 根 | 路径 | 说明 |
|---|---|---|
| 项目 | `<项目>/.dsh/skills` | 跟着工作区走 |
| 项目 | `<项目>/.agents/skills` | 同上 |
| 用户（内核） | `data/skills` | 便携 |
| **用户（共享）** | **`data/agents/skills`** | **跟随上面的 `DSH_LOCAL_SHELL_AGENTS_HOME`** |
| 自定义 | `customSkillDirs` | 你自己在配置里加的 |
| 内置 | 内核自带 | 在核内，跟程序目录一起走 |

所以**技能默认也是便携的**，且和 AGENTS.md 用同一个开关——设了 `DSH_LOCAL_SHELL_AGENTS_HOME`，两者一起改。

## 插件

插件装在 `data/profiles/<名字>/node_modules/` 下，跟程序一起搬走。

### 装插件的正确方式

**在程序界面里装**（推荐）：程序启动的内核会自动把数据目录指向它自己的 `data/`，装完就落在里面。

**用命令行装**时必须显式指定数据目录，否则会装到你系统里另一个 DeepSeek Harness 上：

```powershell
$env:DSH_HOME = "<程序目录>\data"
node kernels\<版本>\node_modules\@deepseek-ai\dsh\lib\bin.js plugin --profile web add <包名>
```

```bash
# Git Bash / WSL
DSH_HOME="<程序目录>/data" \
  node kernels/<版本>/node_modules/@deepseek-ai/dsh/lib/bin.js plugin --profile web add <包名>
```

举个具体的例子（只是演示命令格式，这个插件与本项目无关）：

```bash
DSH_HOME="D:\Apps\DSH-browser-app-t-shell\data" \
  node kernels/0.2.2-rc.5/node_modules/@deepseek-ai/dsh/lib/bin.js \
  plugin --profile web add @ycet/dsh-notifications@0.3.4
```

> ⚠️ **不要**直接运行 `dsh plugin ...`。那样它读不到数据目录设定，会把插件装到你系统里已有的 DeepSeek Harness 安装中。

## 设置（全部可选）

不改任何设置也能正常用。想定制的话，下面是支持的环境变量：

| 变量 | 作用 | 默认值 |
|---|---|---|
| `DSH_LOCAL_SHELL_KERNEL` | 指定内核目录 | 自动找 `kernels/` 下最新的 |
| `DSH_LOCAL_SHELL_DATA_ROOT` | 数据根目录 | `<程序目录>/data` |
| `DSH_LOCAL_SHELL_PORT` | 端口 | 3080，被占用会自动往后找 |
| `DSH_LOCAL_SHELL_PROFILE` | 内核配置名 | `web` |
| `DSH_SHELL_BROWSER` | 指定浏览器程序 | 系统默认浏览器（**必须是 Chromium 内核**） |

## 更新

运行程序目录下的 `update.exe`，它会：

1. 读当前版本
2. 去 GitHub 查最新版本，一样就直接退出
3. 下载新版本压缩包
4. 替换程序文件（替换失败会自动回滚）

过程中出错会写 `runtime/update.log`，不会静默失败。

## 从源码构建

```bash
# 主程序
cd src/tauri
cargo install tauri-cli --version "^2" --locked   # 首次需要
cargo tauri build

# 更新器
cd src/updater
cargo build --release

# 打发布包
node tools/package-release.js --tag v0.1.0
```

需要 Rust 工具链和 Node.js 20+。

## 项目结构

```
src/tauri/     Rust 主程序：窗口、托盘、进程管理、调试后台
src/updater/   Rust 更新器：检查版本、下载、替换文件
src/shell/     Node 中间层：找内核、启动、健康检查
tools/         构建与维护脚本
npm/           npm 包装包
```

三层各管各的，中间层挂了主程序不跟着挂，内核挂了可以单独重启。

## 已知限制

| 限制 | 说明 |
|---|---|
| 仅 Windows | 依赖 Windows 原生接口（托盘、任务栏身份、进程管理） |
| 需要 Node.js | 内核是 Node 程序，安装时会检查 |
| 首次安装较慢 | 内核依赖体积大，网络慢时可能要等十几分钟 |
| 高 DPI 未适配 | 200% 缩放等高分屏下界面元素偏小 |
| 更新需网络 | `update.exe` 要能访问 GitHub Releases |
| **浏览器 profile 共用** | 窗口跑在你日常浏览器的同一个 profile 里，DSH 页面数据（含 token、会话索引）存在该 profile 的 localStorage。**同 profile 下安装的浏览器扩展能读到它**。介意的话用 `DSH_SHELL_BROWSER` 指向一个专用浏览器副本，或装个独立 profile 的浏览器专门跑本程序 |
| **凭据明文随盘走** | `data/` 里的凭据与全部会话是明文的。拷到 U 盘就等于随身携带明文凭据——**盘丢了数据就泄露了**。建议放在加密容器（BitLocker / VeraCrypt）里 |
| **换端口会丢登录态** | 端口被占用时会自动往后找（3080 → 3090），但 origin 变了，浏览器里存的那份 DSH 登录态失效，需要重新登录 |
| **建议装在用户目录** | 安装向导可以改安装路径。但请不要装到 `C:\Program Files\` —— 数据目录 `data/`、`kernels/` 都在安装目录内，那里默认没有写权限。装到默认的 `%LOCALAPPDATA%` 或任意用户可写目录 |

## 常见问题

**Q：双击没反应？**
A：看 `runtime/debugger.log`，启动失败都会写在那里。

**Q：窗口打不开，提示找不到浏览器？**
A：本程序依赖 Chromium 内核的浏览器（Chrome / Edge / Tabbit 等）。可以用 `DSH_SHELL_BROWSER` 指定路径。

**Q：能同时开两个吗？**
A：不能。已做单实例保护，第二次启动会把已有窗口唤到前面。

**Q：删了 `data/` 会怎样？**
A：会话和插件配置全部丢失，相当于全新安装。内核在 `kernels/` 里，不受影响。

**Q：我已经装了 Node，能不能跳过安装？**
A：能。首次运行引导发现 Node 版本不够会弹窗询问，点「否」就会跳过并退出，之后你自己装好对应版本再运行本程序即可。每次重装都会重新检测，不复用上次结果。

**Q：skill 和 MCP 也跟着项目走吗？**
A：MCP 配置在 `data/profiles/` 里，跟着走。skill 稍有不同——内核会扫好几个位置：
- `<项目>/data/skills/`、`<工作区>/.dsh/skills/` → **在项目内，跟着走**
- `~/.agents/skills/` → **在项目外**（跨工具共享的全局目录，不跟着项目）

想让 skill 完全跟着 U 盘走，放进 `data/skills/`。放在 `~/.agents/skills/` 的那些换机器时要另外带。

## 文档

| 文档 | 内容 |
|---|---|
| [docs/architecture/ARCHITECTURE.md](docs/architecture/ARCHITECTURE.md) | 三层结构、模块职责、启动时序、锁与 Job、数据根、技术取舍（含 WebView2 对比） |
| [CONTRIBUTING.md](CONTRIBUTING.md) | 开发环境、测试、代码规范、提交与 PR 流程 |
| [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md) | 社区行为准则 |
| [SUPPORT.md](SUPPORT.md) | 遇到问题怎么找帮助、先做什么排查 |
| [SECURITY.md](SECURITY.md) | 安全问题怎么报告、本项目的安全边界 |
| [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) | 第三方代码与授权归属 |
| [ROADMAP.md](ROADMAP.md) | 已确认方向、正在做、探索中与明确不做的事 |
| [CHANGELOG.md](CHANGELOG.md) | 版本变更记录 |
| [LICENSE](LICENSE) | MIT 许可证 |

## 贡献

欢迎提 [Issue](https://github.com/Ag2OY2O/dsh-browser-app-t-shell/issues) 和 Pull Request。
无论是报告问题、改进文档，还是修一个 bug、加一个功能，都会认真看、认真处理并给出答复——
希望这个项目在大家的协作下越来越好。

参与方式与开发规范见 [CONTRIBUTING.md](CONTRIBUTING.md)。

## 许可

MIT，见 [LICENSE](LICENSE)。