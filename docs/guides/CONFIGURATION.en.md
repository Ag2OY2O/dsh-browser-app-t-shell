# Configuration

> **Language / 语言**: [简体中文](CONFIGURATION.md) | English

Works out of the box with no configuration in most cases. Below is the full reference for optional environment variables and data directory layout.

## Environment Variables

| Variable | Purpose | Default |
|---|---|---|
| `DSH_LOCAL_SHELL_KERNEL` | Explicitly specify kernel directory (highest priority) | Auto-detect latest under `<app-dir>/kernels/` |
| `DSH_LOCAL_SHELL_DATA_ROOT` | Data root directory (`DSH_HOME`) | `<app-dir>/data` |
| `DSH_LOCAL_SHELL_AGENTS_HOME` | Shared root for `AGENTS.md` and `skills` (`DSH_AGENTS_HOME`) | `<data-root>/agents` |
| `DSH_LOCAL_SHELL_PORT` | Preferred kernel port | Default port in code (auto-increments if occupied) |
| `DSH_LOCAL_SHELL_PROFILE` | Kernel profile name | `web` |
| `DSH_SHELL_BROWSER` | Specify browser executable for opening the window | System default browser (must be Chromium-based) |

> Relative paths resolve against the **app directory**, not the current working directory.

## Data Directories

| Path | Contents |
|---|---|
| `data/` | DSH user data root (`DSH_HOME`): sessions, configs, plugin data, etc. |
| `data/sessions/` | Session logs, grouped by workspace `projectKey` |
| `data/storages/workspace.json` | Workspace registry |
| `data/agents/` | `AGENTS.md` and `skills/` |
| `kernels/<version>/` | Kernel directory (large footprint; downloaded on demand) |
| `runtime/` | Runtime state and logs: `shell-state.json`, `debugger.log`, `health.log`, lock files |

## Custom Data Directory

Set `DSH_LOCAL_SHELL_DATA_ROOT` to store data elsewhere (e.g., a non-portable system directory). Note that the address in `runtime/shell-state.json` is bound to the kernel port; you may need to restart the app after changing directories.
