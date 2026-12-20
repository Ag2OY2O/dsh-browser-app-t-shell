# Key Technical Decisions

> **Language / 语言**: [简体中文](TECHNICAL_DECISIONS.md) | English

A concise ADR-style record of the major decisions shaping this architecture.

## D1: System Browser `--app=` Instead of Electron or WebView2

- **Context**: Minimize browser engine memory overhead and avoid requiring extra runtime installations.
- **Decision**: Once the kernel is ready, launch a Chromium-based browser window with `--app=<token URL>`.
- **Alternatives**: Electron (bundled Chromium); Tauri + WebView2 (shared system runtime, separate process group).
- **Rationale**:
  - Electron bundles its own Chromium, and browser automation spins up additional browser processes, compounding RAM usage.
  - WebView2 does not bundle an engine and can save memory when tuned, but its process group is separate from the user's everyday browser, convergence conditions are brittle, and the runtime version drifts with OS updates.
  - `--app=` spawns no new browser engine process and directly reuses the running everyday browser.
  See "Three-Way Comparison" and "WebView2 Process Model and Convergence Conditions" in [ARCHITECTURE.en.md](ARCHITECTURE.en.md).
- **Consequences**: Requires a Chromium-based browser on the machine; no JS control over the page; the window shares the browser profile, so extensions in that profile can read page `localStorage`.

## D2: Kernel Launched by Sidecar Rather Than Main App

- **Context**: Allow the kernel lifecycle to be decoupled from the shell layer.
- **Decision**: A resident Node sidecar handles kernel launch, health probing, and state file updates; the main app focuses on tray, window, and process management.
- **Consequences**: One extra process layer and a slightly longer startup chain; the main app cleanly tears down everything on exit via a Job Object.

## D3: Read-Only `workspace.json`

- **Context**: External rewrites that omit fields cause the workspace plugin's validation to fail and refuse loading.
- **Decision**: The app never writes `workspace.json` directly (migration tools back up first and update only required fields in-place).
- **Consequences**: Workspace path edits happen inside the DSH UI; this app provides health checks and migration tools.

## D4: Custom-Drawn Win32 Dialogs and Confirmation Boxes

- **Context**: Keep binary size small without pulling in a full UI framework.
- **Decision**: Implement the debug console, confirmation dialogs, and command management dialog directly with Win32 APIs.
- **Consequences**: High-DPI scaling must be handled manually; more platform-specific window/control boilerplate.

## D5: Portable Data Roots and Environment Overrides

- Explicitly set `DSH_HOME` and `DSH_AGENTS_HOME` when spawning the sidecar to move the default root from `~` into the app directory, while retaining `DSH_LOCAL_SHELL_DATA_ROOT` and `DSH_LOCAL_SHELL_AGENTS_HOME` as override hooks.

## D6: Standalone Updater Process

- Windows cannot overwrite a running `.exe`, so updates must follow "exit → replace → restart".
- `update.exe` waits for the main app to exit, replaces files, and relaunches; hot updates are intentionally not attempted.

## D7: Minimal Third-Party Code

- Only two necessary components are vendored: official `command-manager.js` (for managing the `dsh` command) and `dsh-session-log-repair` (for session log repair, MIT). See [../../THIRD_PARTY_NOTICES.en.md](../../THIRD_PARTY_NOTICES.en.md).
