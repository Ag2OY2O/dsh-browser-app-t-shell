# Troubleshooting

> **Language / 语言**: [简体中文](TROUBLESHOOTING.md) | English

Organized by **where to look first → common causes**.

## Startup Issues

| Symptom | Check First | Common Causes |
|---|---|---|
| Double-clicking does nothing | `runtime/debugger.log` | All startup failures are logged here; single-instance lock conflict or path permissions |
| Window won't open / browser not found | Same as above | Requires a Chromium-based browser; specify via `DSH_SHELL_BROWSER` |
| Kernel fails to start | Debug console "Logs" tab (sidecar output); `runtime/health.log` | Node.js version too old, missing kernel directory, or port conflict |
| Window shows `127.0.0.1` connection refused | Check if URL in `runtime/shell-state.json` is stale | Kernel not running or port changed |
| Page shows `authentication required` | Token in `runtime/shell-state.json` | Token from an old URL rotated; reopen the window |

## Data & Workspaces

| Symptom | Cause / Fix |
|---|---|
| Workspace shows as "Missing" | Workspace path moved; check the "Workspaces" tab in the debug console and use "Recreate" |
| Sessions show as "Ungrouped" | Session directory name does not match the workspace's `projectKey`; check if the path changed |
| "Failed to load history" | Corrupted session log; debug console → Actions → "Repair Session Logs…" (auto-backs up first) |
| "Manage `dsh` Command" reports broken link | Old directory was moved/deleted; open "Manage `dsh` Command" or follow the prompt to remove the stale entry |

## Updates

- Update failures are logged in `runtime/update.log`; `update.exe` waits for the main app to exit before replacing files.
- **Do not** manually launch the old app while an update is in progress.

## Quick Self-Check Steps

1. Open the debug console (right-click tray icon → Open Debug Console) and check the "Status" tab.
2. Check recent entries on the "Logs" tab.
3. When filing an Issue, attach `runtime/debugger.log` and `runtime/health.log` (redact tokens first).
