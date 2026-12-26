# Changelog

> **Language / 语言**: [简体中文](CHANGELOG.md) | English

This project follows Semantic Versioning. Date format: `YYYY-MM-DD`.

## [0.1.1] - 2026-12-26

Stable release. Changes since 0.1.0: kernel cleanup, session ownership diagnostics, English docs,
self-update and automatic kernel checks, etc. (see the rc1 / rc2 entries below for details).

### Fixed

- **Kernel cleanup freezing**: clicking "Kernel cleanup…" synchronously walked `kernels/` on the UI
  thread (~230k files / 3.3 GB across three versions) to compute directory sizes, making the window
  unresponsive; now reads a cache and computes sizes on a background thread.
- **Kernel cleanup dialog closing instantly**: the window procedure treated `WM_SETFOCUS(0x0007)` as
  `WM_CLOSE`, so the window was destroyed as soon as it received focus; the two are now handled
  correctly.
- **Kernel deletion taking long**: deletion now runs on a background thread; the UI immediately shows
  "Deleting…" and fills in the result when done.

## [0.1.1-rc2] - 2026-12-23

### Added

- **Kernel cleanup**: New "Kernel cleanup…" button on the debug console Actions page — lists kernel
  versions under `<app>/kernels/` (version, disk size, default), lets you tick versions and uninstalls
  them after a second confirmation; versions in use (running or pinned via environment variable) cannot
  be ticked, the last remaining version cannot be deleted, and the removal is written to
  `runtime/debugger.log` (visible in the Logs page).
- **Session ownership diagnostics**: Workspace check, session repair and one-click portable migration
  reports now include a read-only audit of "unregistered / misattributed / dual-owned" sessions
  (comparing session header cwd against workspace.json sessionIds); the status area shows
  "ownership issues N". Read-only: ownership is never changed automatically.
- **English docs**: English versions (`.en.md`) added for the README and main docs; the root README is
  now English by default and the Chinese version moved to `README.zh-CN.md`.

### Fixed

- `tools/publish-npm.js`: pre-release versions now pass `--tag next` automatically, validation moved
  before writing files, and the dist-tag is included in the pre-publish summary.

## [0.1.1-rc1] - 2026-12-17

### Added

- **Self-update checks**: Triggered from three places—tray menu ("Check for App Updates"), the matching debug console button, and a delayed check on startup. Supports one-click update with automatic restart. Clicking "Update" prompts a confirmation dialog; if unfinished DSH tasks are detected, confirmation upgrades to typing the keyword `UPDATE`, explicitly warning that **the kernel will also be stopped**.
- **Automatic kernel update checks**: Runs a delayed background check after startup and prompts whether to install when a newer kernel is available; stays completely silent (log-only) when up to date. Shares the exact same detection logic as the tray "Check for Kernel Updates" menu item.
- **Shell unit tests** + CI integration (`shell-unit` job).
- **One-click portable migration**: Debug console's "One-Click Portable Migration…" merges sessions and workspaces from any valid DSH data directory (defaulting to official `~/.dsh`) into this app's `data/`. Workspaces with the same ID are union-merged; duplicate names automatically get a `(2)` suffix. Backs up before migrating and treats the source directory as read-only.
- **Session log repair**: Debug console's "Repair Session Logs…" scans and repairs corrupted session logs (`seq` collisions, truncated trailing records, `llm`/`retry` field-level corruption). Automatically backs up before repair and re-verifies afterward.
- **Broken `dsh` command link detection**: Checks whether previously registered PATH entries have become invalid when opening "Manage `dsh` Command" or at startup (only if previously installed), prompting to remove them without modifying PATH automatically.
- **Version bump script**: `node tools/bump-version.js <version>` updates all version references in one command.

### Fixed

- **Scoped `AGENTS.md` scanning to the app directory**: Explicitly pins `DSH_AGENTS_HOME` to `data/agents` on kernel launch so it no longer reads `~/.agents/AGENTS.md` from the user's home directory.

  Supported locations for `AGENTS.md` inside the app directory:

  | Location | Notes |
  |---|---|
  | `data/AGENTS.md` | Recommended; directory already exists |
  | `data/agents/AGENTS.md` | Also supported; create the subdirectory yourself |

  Both locations are read. Project-level `AGENTS.md` files are unaffected and continue to follow their workspace.

### Changed

- Merged tray "Reconnect Kernel" into "Open / Switch to Window": switches to the window if the kernel is alive, or automatically spawns a new one if it died.
- Enlarged the tray "Manage `dsh` Command" dialog to 780×760 and enabled resizable borders.
- Added `--apply` flag to `update.exe`: waits for the main app to exit, replaces files, and automatically restarts the app. Original argument-free behavior is preserved for manual updates while the app is closed.
- Module refactoring (improved maintainability, no behavior changes):
  - Split kernel version management out of `main.rs` into `kernel_update.rs`
  - Split `node_check.rs` (Node environment checks) and `ops_maint.rs` (background maintenance actions) out of `debugger.rs`

### Known Limitations

- **No hot updates**: Windows does not allow overwriting a running `.exe`, so updates follow a "close → replace → restart" flow that interrupts running tasks.
