# DSH Browser App Shell

> **Language / 语言**: [简体中文](README.zh-CN.md) | English

Package DeepSeek Harness (DSH) into a **portable** Windows desktop application that renders its window using the Chromium browser engine already installed on your machine.

> **This is not a DSH plugin.** It is a standalone Windows desktop application that launches and manages the official DSH kernel. It does not hook into the kernel's plugin system and does not require `dsh plugin` installation.

## Why Build This

An **Electron architecture** **bundles its own copy of Chromium**: the app brings one browser engine, while your everyday browser runs another. When DSH simultaneously runs browser automation tasks, both the app and the automation workflow spin up separate browser processes, **keeping multiple browser engines resident and doubling memory usage**.

**WebView2 does not bundle an engine** (it reuses the system Edge runtime), and when carefully tuned it can also save memory. However, its process group is separate from your everyday browser; merging process memory requires the runtime version, user data directory, and environment configuration to match identically, which is brittle and must contend with runtime version drift across system updates (see [docs/architecture/ARCHITECTURE.en.md](docs/architecture/ARCHITECTURE.en.md), "WebView2 Process Model and Convergence Conditions").

This project takes a third path: **launching the window via the system browser's `--app=` flag**—without spawning a separate browser engine process, directly reusing the browser instance you already run. The window has no address bar or tab bar, so it looks and feels like a native app. The trade-off is that a Chromium-based browser (such as Chrome or Edge) must be installed on the machine.

Portability is a companion benefit (data, kernel, and workspaces all live inside the application directory, so copying the folder moves everything to another machine), with engineering depth comparable to solving the memory problem itself.

### Who This Is For

- **Users who run DSH alongside browser automation**: Avoid launching an extra browser engine process and doubling RAM consumption.
- **Users who want portability**: Keep sessions, workspaces, plugin configs, and the kernel inside the app folder so you can move machines seamlessly.
- **Users who want handy debug console utilities**: Workspace health checks, session log repair, kernel/app updates, environment variable management, and more.

### Privacy Note on Sharing Your Browser Profile

By default, this app opens its window using your everyday browser profile, so page data inside the window (including login state and tokens) shares the same data directory as your daily browsing—**browser extensions installed in that same profile can read it**.

- **If you want isolation**: Point `DSH_SHELL_BROWSER` to a **dedicated browser copy** to give DSH its own extensions, login state, and data environment. Both DSH launch and automation will run inside that dedicated copy.
- **If you are fine with the default**: Keep the default setup and make sure you trust the extensions installed in your everyday browser.

(Traditional Electron setups also carry a lower-level form of similar exposure whenever DSH automates your daily browser; this is not a brand-new risk, but you should be aware of it.)

## What It Can Do

- **One-Click Launch**: Double-click to start—automatically locates the kernel, starts the service, and opens a chromeless window without an address bar or tab bar.
- **Carry Anywhere**: Sessions, configuration, plugins, and the kernel live inside the app's own folder; copy the folder to a USB drive to pick up on another machine (see "Where Data Lives").
- **Automatic Kernel Setup**: Checks your environment on first run, downloads the kernel if missing, and prompts to install Node.js if your version is too old (see "Quick Start").
- **Auto-Updater**: `update.exe` in the app directory checks for new releases and downloads/replaces files automatically—no manual unzipping needed.
- **System Tray Resident**: Closing the window keeps the app in the system tray for instant recall; right-click the tray icon to check for kernel updates or open the debug console.
- **Debug Console**: Built-in native Win32 console with four tabs (Status / Logs / Workspaces / Actions) to inspect kernel state, logs, and workspace paths, restart the kernel, edit environment variables, and run maintenance tasks.
- **Workspace Health Check**: Scans workspace configurations to verify whether paths still exist, showing how many sessions belong to each workspace and whether any are damaged.

## Quick Start

### Option 1: Installer (Recommended)

Download `setup.exe` from [Releases](https://github.com/Ag2OY2O/dsh-browser-app-t-shell/releases) and double-click to install.

After installation, the setup wizard automatically performs three steps:

1. Copies program files and creates shortcuts.
2. Checks for the kernel and downloads the latest version if missing.
3. Checks your Node.js version. If it is too old, a dialog asks whether you want the app to install it for you:
   - **Yes**: Downloads and runs the official installer, then re-checks automatically.
   - **No**: Prompts you to install Node.js manually and relaunch, then closes.

Once ready, a dialog confirms completion, and you can launch from the Start Menu or Desktop shortcut.

**Every reinstall re-checks Node.js** instead of reusing cached results—Node may have been uninstalled or changed in the meantime.

**During uninstallation, you will be asked whether to keep your data** (sessions, workspaces, runtime state). If you choose to keep it, your data remains intact after reinstalling.

### Option 2: npm

```bash
npm i -g dsh-browser-app-t-shell
dsh-shell
```

### Option 3: Portable Zip

Download the zip archive, extract it anywhere, and double-click `dsh-local-shell.exe`. All data is stored under `data/` in the same directory.

## Where Data Lives

Everything stays inside the application directory—nothing is written to system directories or user-data registry keys:

| Directory | Contents |
|---|---|
| `data/` | Sessions, credentials, plugins, configuration |
| `kernels/` | DeepSeek Harness kernel (downloaded on demand) |
| `runtime/` | Runtime state (port, lock files, logs) |
| `workspaces/` | Workspace directories |

Simply copy the entire folder to move machines. **The only requirement** is that the target machine can read these paths—USB drives, external drives, or any local directory all work.

### Where to Put `AGENTS.md`

DSH reads `AGENTS.md` to learn your preferences and conventions. **Two locations inside the app directory are supported**, both taking effect globally across all sessions:

| Location | Notes |
|---|---|
| `data/AGENTS.md` | **Recommended**. Place it directly in `data/`, which already exists. |
| `data/agents/AGENTS.md` | Also supported. Create this subdirectory yourself if needed. |

Both locations are read; if both exist, both apply. `data/AGENTS.md` is the simplest option for daily use.

**Why not the default `~/.agents/`**: Upstream DSH stores cross-agent shared config in the user home directory `~/.agents/`. That sits outside the app directory—copying the folder to another machine would leave it behind and pick up stale files on the new machine. This app explicitly points the kernel to `data/agents/`, so **all configuration stays inside the app directory for complete portability**.

**Want to switch back to shared mode? There is a toggle.**

Set the following environment variable to override the default location:

```
DSH_LOCAL_SHELL_AGENTS_HOME=<your preferred directory>
```

| Value | Effect |
|---|---|
| *(unset)* | `data/agents/`, portable-first (default) |
| `~/.agents` | Share config and skills with other agents on this machine |
| Any absolute/relative path | Use your custom path |

**This variable controls both paths together**:

| Kernel Reads | Path |
|---|---|
| `AGENTS.md` | `<dir>/AGENTS.md` |
| Skills library | `<dir>/skills` |

Mixing "portable `AGENTS.md` + shared skills" is not supported—both follow the same root by kernel design.

**Project-level `AGENTS.md`** (placed inside individual project directories) is unaffected and continues to follow each workspace. Note that if a workspace is set to your user home directory, `~/AGENTS.md` will still be read as standard DSH behavior.

### Where Skills Are Loaded From

DSH scans several skill roots, all contained or controllable under this app:

| Root | Path | Notes |
|---|---|---|
| Project | `<project>/.dsh/skills` | Follows the workspace |
| Project | `<project>/.agents/skills` | Same as above |
| User (kernel) | `data/skills` | Portable |
| **User (shared)** | **`data/agents/skills`** | **Controlled by `DSH_LOCAL_SHELL_AGENTS_HOME` above** |
| Custom | `customSkillDirs` | Configured by you |
| Built-in | Bundled in kernel | Inside `kernels/`, travels with the app directory |

Skills are therefore **portable by default** and share the same `DSH_LOCAL_SHELL_AGENTS_HOME` switch as `AGENTS.md`.

## Plugins

Plugins are installed under `data/profiles/<name>/node_modules/` and travel with the app directory.

### How to Install Plugins Correctly

**Via the app UI (recommended)**: The kernel launched by this app automatically points its data directory to `data/`, so plugins installed through the UI land in the right place.

**Via the command line**: You must explicitly set the data directory, otherwise the plugin will install into another DeepSeek Harness installation on your system:

```powershell
$env:DSH_HOME = "<app-dir>\data"
node kernels\<version>\node_modules\@deepseek-ai\dsh\lib\bin.js plugin --profile web add <package-name>
```

```bash
# Git Bash / WSL
DSH_HOME="<app-dir>/data" \
  node kernels/<version>/node_modules/@deepseek-ai/dsh/lib/bin.js plugin --profile web add <package-name>
```

> ⚠️ **Do not** run `dsh plugin ...` directly. Without `DSH_HOME`, it will install plugins into your system's existing DeepSeek Harness installation instead of this portable directory.

## Configuration (All Optional)

Works out of the box with zero configuration. Optional environment variables:

| Variable | Purpose | Default |
|---|---|---|
| `DSH_LOCAL_SHELL_KERNEL` | Specify kernel directory | Auto-detect latest under `kernels/` |
| `DSH_LOCAL_SHELL_DATA_ROOT` | Data root directory | `<app-dir>/data` |
| `DSH_LOCAL_SHELL_PORT` | Port | `3080` (auto-increments if occupied) |
| `DSH_LOCAL_SHELL_PROFILE` | Kernel profile name | `web` |
| `DSH_SHELL_BROWSER` | Specify browser executable | System default browser (**must be Chromium-based**) |

## Updating

Run `update.exe` in the app directory. It will:

1. Read the current version.
2. Check GitHub for the latest release and exit immediately if already up to date.
3. Download the new release archive.
4. Replace program files (automatically rolls back on failure).

Any errors are written to `runtime/update.log`—never silently swallowed.

## Building from Source

```bash
# Main app
cd src/tauri
cargo install tauri-cli --version "^2" --locked   # First time only
cargo tauri build

# Updater
cd src/updater
cargo build --release

# Package release
node tools/package-release.js --tag v<version>
```

Requires the Rust toolchain and Node.js 20+.

## Project Structure

```
src/tauri/     Rust main app: window, tray, process management, debug console
src/updater/   Rust updater: version check, download, file replacement
src/shell/     Node middleware: kernel discovery, launch, health checks
tools/         Build and maintenance scripts
npm/           npm wrapper package
```

Each of the three layers is isolated: if the middleware crashes, the main app stays alive; if the kernel crashes, it can be restarted independently.

## Known Limitations

| Limitation | Details |
|---|---|
| Windows only | Relies on native Windows APIs (tray, taskbar identity, process management). |
| **Chinese-only UI** | The tray menu, debug console, first-run wizard, and dialogs are currently in Chinese only. Supporting other languages requires substantial layout and structural adjustments to the custom Win32 UI; as a solo developer, I do not have the bandwidth for multi-language UI localization until the project matures further. |
| Requires Node.js | The DSH kernel is a Node.js application; checked during setup. |
| Slow first install | Kernel dependencies are large and may take 10+ minutes on slow connections. |
| High-DPI not adapted | UI elements appear small on high-DPI scaled displays. |
| Network required for updates | `update.exe` needs access to GitHub Releases. |
| **Shared browser profile** | The window runs in your everyday browser profile; DSH page data (including tokens and session indexes) is stored in that profile's `localStorage`. **Extensions installed in the same profile can read it.** If this concerns you, set `DSH_SHELL_BROWSER` to a dedicated browser copy or separate profile. |
| **Plaintext credentials on portable media** | Credentials and all sessions in `data/` are stored in plaintext. Copying the folder to a USB drive means carrying plaintext credentials—**if the drive is lost, data is exposed**. Use an encrypted container (BitLocker / VeraCrypt). |
| **Port change resets login state** | If the default port is occupied, the app increments to the next available port, changing the origin and invalidating the browser's saved DSH login state (requiring re-login). |
| **Install in a user-writable directory** | The installer allows changing the install path, but do **not** install into `C:\Program Files\`—`data/` and `kernels/` live inside the install directory, where standard users lack write permissions. Use the default `%LOCALAPPDATA%` or any user-writable directory. |

## FAQ

**Q: Double-clicking does nothing?**
A: Check `runtime/debugger.log`; all startup failures are logged there.

**Q: The window won't open and says no browser was found?**
A: This app requires a Chromium-based browser (Chrome / Edge / Tabbit, etc.). You can specify the executable path with `DSH_SHELL_BROWSER`.

**Q: Can I run two instances at once?**
A: No. Single-instance protection is enforced; launching a second time brings the existing window to the foreground.

**Q: What happens if I delete `data/`?**
A: All sessions and plugin configs are lost, equivalent to a fresh install. The kernel in `kernels/` is unaffected.

**Q: I already have Node.js installed—can I skip the installer prompt?**
A: Yes. If the first-run check detects an older Node version and prompts you, clicking "No" skips installation and exits so you can install the required version yourself and relaunch. Every reinstall re-checks Node rather than caching prior results.

**Q: Do skills and MCP configs travel with the portable folder?**
A: MCP configs live in `data/profiles/` and travel with the app. Skills are scanned from multiple locations:
- `<app>/data/skills/`, `<workspace>/.dsh/skills/` → **Inside the app/workspace, portable**
- `~/.agents/skills/` → **Outside the app** (global cross-tool directory, not portable)

To keep skills fully portable on a USB drive, place them in `data/skills/`. Anything in `~/.agents/skills/` must be copied separately when switching machines.

## Documentation

| Document | Contents |
|---|---|
| [docs/architecture/ARCHITECTURE.en.md](docs/architecture/ARCHITECTURE.en.md) | Three-layer architecture, module responsibilities, startup sequence, locks & Job Objects, data roots, technical trade-offs (including WebView2 comparison) |
| [CONTRIBUTING.en.md](CONTRIBUTING.en.md) | Development environment, testing, code style, commit and PR workflow |
| [CODE_OF_CONDUCT.en.md](CODE_OF_CONDUCT.en.md) | Community Code of Conduct |
| [SUPPORT.en.md](SUPPORT.en.md) | How to get help and initial troubleshooting steps |
| [SECURITY.en.md](SECURITY.en.md) | Reporting security issues and security boundaries |
| [THIRD_PARTY_NOTICES.en.md](THIRD_PARTY_NOTICES.en.md) | Third-party code and license attributions |
| [ROADMAP.en.md](ROADMAP.en.md) | Confirmed plans, in-progress work, explorations, and explicit non-goals |
| [CHANGELOG.en.md](CHANGELOG.en.md) | Version changelog |
| [LICENSE](LICENSE) | MIT License |

## Contributing

[Issues](https://github.com/Ag2OY2O/dsh-browser-app-t-shell/issues) and Pull Requests are welcome. Whether you're reporting a bug, improving documentation, fixing a defect, or adding a feature, every contribution will be reviewed and responded to—we hope to make this project better together.

See [CONTRIBUTING.en.md](CONTRIBUTING.en.md) for participation guidelines and development conventions.

## License

MIT — see [LICENSE](LICENSE).
