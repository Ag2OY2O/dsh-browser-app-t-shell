# Architecture

> **Language / 语言**: [简体中文](ARCHITECTURE.md) | English

This document describes the actual structure, module responsibilities, and key constraints of DSH Browser App Shell. The codebase is the source of truth.

## 1. Three-Layer Structure

| Layer | Location | Responsibilities | Prohibited |
|---|---|---|---|
| **L1 Main App** | `src/tauri/src/*.rs` | Tray, window, process lifecycle, debug console, updates | Importing kernel code, writing kernel data, parsing kernel config trees |
| **L2 Middleware** | `src/shell/*.js` | Kernel discovery, launch, health probes, locks, health watch | Writing UI code, closing windows |
| **L3 Kernel** | `kernels/<ver>/` | All DSH functionality (black box) | Being modified by this project |

**Three Rules of Zero Coupling**: Never import the kernel, never parse the kernel's config tree, and never hardcode kernel version numbers. The app interacts with the kernel solely via `node <kernel>/node_modules/@deepseek-ai/dsh/lib/bin.js` and HTTP health probes.

## 2. L1 Modules (Rust)

| Module | Responsibility |
|---|---|
| `main.rs` | Entry point, tray menu, sidecar spawn, single-instance lock, window activation, update checks, test hooks |
| `debugger.rs` | Debug console: native Win32 window with four tabs (Status / Logs / Workspaces / Actions) |
| `kernel_update.rs` | Kernel version discovery, remote query, download & installation |
| `node_check.rs` | Node.js version checks, PATH refresh, error message copy |
| `ops_maint.rs` | Background maintenance actions: manage `dsh` command, cleanup, migration, session repair |
| `workspace.rs` | Workspace path validation (**read-only** on `workspace.json`; only creates directories after user confirmation) |
| `selfupdate.rs` | Self-update checks and updater launch |
| `dshcmd.rs` | "Manage `dsh` Command" dialog |
| `confirm.rs` | Custom-drawn confirmation dialog (supports keyword confirmation) |
| `envedit.rs` | Environment variable editor panel |
| `first_run.rs` | First-run onboarding wizard (`--first-run`) |
| `manifest.rs` | Reading/writing release contract `manifest.json` with fallbacks |
| `aumid.rs` | Process AppUserModelID (taskbar icon grouping) |

## 3. L2 Modules (Node)

| Module | Responsibility |
|---|---|
| `sidecar.js` | Resident process: acquires locks, runs health probes, maintains `runtime/shell-state.json`, spawns child kernel process |
| `kernel-runner.js` | Kernel discovery and launch: port probing, spawning, environment assembly, kernel shutdown |
| `kernel-locator.js` | Kernel directory lookup (env var → portable directory → auto-discovery) |
| `health-watch.js` | Health monitor: periodic health checks logged to `runtime/health.log` |
| `vendor/` | Third-party code (see [THIRD_PARTY_NOTICES.en.md](../../THIRD_PARTY_NOTICES.en.md)) |

## 4. Key Mechanisms

### 4.1 Startup Sequence

```
Double-click → App starts → Tray icon → Create Job Object
             → Parallel: spawn sidecar (launches kernel) | prewarm browser | background workspace check
Kernel ready → Browser opens --app=<token URL> window → Window handle persisted
```

The kernel is launched by the **sidecar** rather than directly by the main app, allowing the kernel to survive app restarts when decoupled.

### 4.2 Four Locks

| Target | Mechanism | Location |
|---|---|---|
| Main App | Named Mutex | `Global\DshShellSingleInstance` |
| Debug Console | Named Mutex | `Global\DshShellDebuggerSingleInstance` |
| Sidecar | File lock + process name verification | `runtime/sidecar.lock` |
| Kernel (per version) | File lock | `runtime/kernel-<version>.lock` |

Process verification must check the **process name** (`tasklist`) rather than relying on `process.kill(pid, 0)`, because Windows reuses PIDs.

### 4.3 Job Object

The main app sets `KILL_ON_JOB_CLOSE`: when the main app exits, closing the Job handle terminates the sidecar and kernel together. Therefore, "restart app while keeping the kernel alive" is not possible, and the tray menu wording states this explicitly.

The sidecar attempts to detach via `CREATE_BREAKAWAY_FROM_JOB`, which requires the parent Job to have `BREAKAWAY_OK`; otherwise `CreateProcess` returns `ERROR_ACCESS_DENIED (5)`. The code includes a **fallback**: if denied, it falls back to standard spawning so functionality remains intact.

### 4.4 Port Progression

Starts from the default port and increments if occupied, using atomic `bind` probing. **Never kills processes occupying a port** (an earlier "zombie cleanup" routine accidentally killed user processes and was permanently removed).

### 4.5 Window Detection

Handle-first (bring to front if `IsWindow` is valid) → chained title/command-line filtering (title → command line contains `--app=` → contains `127.0.0.1`) → open a new window. Filtering by title first is critical—querying command lines for every window would flash dozens of PowerShell console windows.

### 4.6 Data Roots

| Variable | Default | Purpose |
|---|---|---|
| `DSH_HOME` | `<app-dir>/data` | All kernel user data |
| `DSH_AGENTS_HOME` | `<app-dir>/data/agents` | `AGENTS.md` and `skills/` (cross-agent shared root) |

Both are explicitly set by `kernel-runner.js` when spawning the kernel to guarantee portability. Users can override them via `DSH_LOCAL_SHELL_DATA_ROOT` and `DSH_LOCAL_SHELL_AGENTS_HOME`.

## 5. Design Principles

1. **Portable-first**: All data defaults to the app directory; relative paths resolve against the **app directory**, never `cwd` (launching from Desktop/Start Menu often has `cwd` set to `C:\Windows\System32`).
2. **Never fail silently**: Failures must be logged and surfaced in the UI.
3. **Never alter the user's environment unasked**: Do not set system environment variables automatically; modifying PATH requires explicit user action and confirmation.
4. **Never kill processes that aren't ours**: Only close windows confirmed to be ours and only stop processes confirmed to be the DSH kernel.
5. **Never hardcode kernel versions**: Kernel directories come from discovery logic, and Node version requirements are read from the kernel's `engines` field.

## 6. Technical Choices and Trade-Offs

| Choice | Rationale | Trade-Off |
|---|---|---|
| System browser `--app=` instead of Electron bundled Chromium | Avoids bundling Chromium and running duplicate browser processes | Requires a Chromium-based browser on the machine; cannot control page via JS |
| System browser `--app=` instead of Tauri + WebView2 | Avoids spawning a separate `msedgewebview2` process group; reuses daily browser | Same as above |
| Sidecar launches the kernel | Enables kernel survivability independent of the shell layer | Extra process hop; longer startup chain |
| Read-only `workspace.json` | Direct writes easily omit fields and cause the workspace plugin to reject loading | Workspace path edits must be done inside the DSH UI |
| Custom-drawn Win32 dialogs | Zero UI framework bloat, small binary size | More Win32 boilerplate; high-DPI scaling must be handled manually |

### Three-Way Comparison (Electron / Tauri + WebView2 / System Browser `--app=`)

| Architecture | Bundled Engine | Memory / Process Profile |
|---|---|---|
| **Electron** | **Yes**, bundles Chromium | App brings one Chromium, daily browser is a second, and DSH browser automation spawns another—multiple engines resident simultaneously |
| **Tauri + WebView2** | **No**, uses system Edge runtime | No bundled engine and smaller binary; WebView2 maintains its own process group (see below), though **careful tuning can still reduce memory** |
| **This Project** (System Browser `--app=`) | **No**, reuses user's daily browser | Zero extra browser engine process; directly reuses the running browser. Trade-offs: requires Chromium-based browser and no JS page control |

### WebView2 Process Model and Convergence Conditions

Although WebView2 shares the system runtime, per Microsoft's documented process model:

| Fact | Explanation |
|---|---|
| Separate process group | A WebView2 app has its **own browser process** + one or more renderer processes + GPU/audio helper processes (`msedgewebview2.exe`). It shares Edge's engine binaries on disk (code pages), but **does not reuse your running Edge/Chrome browser process**. |
| Process group bound to User Data Folder | Each User Data Folder maps to its own process group; changing it spawns another group. |
| Identical environment options required | Multiple `CoreWebView2Environment` instances sharing a User Data Folder must have identical options (even differing `Language` causes creation failure). |
| Site isolation affects renderers | Pages with different origins typically spawn separate renderer processes. |
| Runtime version drift | Evergreen runtime updates with the OS; Fixed Version requires bundling (large footprint). |

Guaranteeing convergence with the user's daily browser (same runtime, same version, same User Data Folder, same environment options) is therefore brittle—though teams willing to tune process flags and shared folders can still trim WebView2's footprint, unlike Electron's mandatory bundled engine.

This project chooses `--app=` because it **does not start a new browser process at all**, opening a chromeless window directly inside the browser instance already running.

Reference: Microsoft Learn, *Process model for WebView2 apps* (`learn.microsoft.com/microsoft-edge/webview2/concepts/process-model`).

## 7. Testing

| Type | Location |
|---|---|
| Rust unit + integration | `#[cfg(test)]` inside `src/tauri/src/*.rs`, plus `src/tauri/tests/` |
| Node unit | `src/shell/__tests__/kernel-runner.test.js` |

See `.github/workflows/ci.yml`: updater build, shell build + tests + clippy (non-blocking report), Node syntax checks, and Node unit tests.
