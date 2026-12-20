# Project Background

> **Language / 语言**: [简体中文](BACKGROUND.md) | English

## The Problem

DeepSeek Harness (DSH) is a local Node.js application whose core capabilities are exposed through a web UI. There are typically three ways to use it on the desktop:

1. Manually open the local URL in a browser tab.
2. Use a desktop wrapper: Electron (bundled Chromium) or Tauri + WebView2 (shared system runtime).
3. This project's approach: a lightweight desktop host that manages the kernel and opens the UI **using the system browser's existing engine in `--app=` mode**.

## The Original Pain Point

Under an **Electron architecture**, when DSH runs browser automation tasks it launches another browser process (one Chromium bundled in the app + another browser for automation), **keeping multiple browser engines resident and doubling memory usage**.

A **WebView2 architecture does not bundle an engine** (sharing the system Edge runtime) and can trim memory when tuned, but its process group is separate from your everyday browser. Merging them requires matching runtime version, user data directory, and environment config—brittle conditions that also face runtime drift across OS updates.

This project opens the window with the system browser's `--app=` flag, **without starting a new browser engine process**, directly reusing the browser you already run.

## Who This Is For

- **Users running DSH alongside browser automation**: Avoid launching an extra browser engine and doubling RAM usage.
- **Users needing portability**: Sessions, workspaces, plugin configs, and the kernel all live in the app directory so the whole folder can be copied across machines.
- **Users who appreciate debug console utilities**: Workspace health checks, session log repair, kernel/app updates, environment variable editing, etc.

## Shared Browser Data

By default, the `--app=` window runs in your everyday browser profile, so DSH page data (including login state and tokens) lives in that profile's `localStorage`, where **extensions installed in the same profile can read it**.

- **If you want isolation**: Set `DSH_SHELL_BROWSER` to a dedicated browser copy so DSH has its own extensions, login state, and data environment for both launch and automation.
- **If you are fine with the default**: Keep the default setup and ensure you trust the extensions installed in your everyday browser.
- **Note**: Even in traditional Electron setups, automating your daily browser creates a similar (though smaller) exposure surface; this project documents it upfront.

## Companion Goals

- **Portability**: App, kernel, and data live in one folder—copy and run on another machine.
- **Reliable UI rendering**: Reuse the system browser instead of maintaining an embedded engine.

## Origin

This project began as a replacement for manually opening a local URL in a browser tab, and evolved into a distributable Windows desktop app that auto-discovers and launches the DSH kernel, manages portable data directories, provides a system tray and debug console, and supports building from source and self-updating.
