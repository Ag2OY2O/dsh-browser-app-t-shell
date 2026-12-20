# Dependencies

> **Language / 语言**: [简体中文](DEPENDENCIES.md) | English

## Runtime Environment

- **Windows**: Uses native Win32 APIs (tray icon, single-instance Mutex, Job Object).
- **Node.js**: The kernel is a Node.js application; the main app checks whether the installed version satisfies the kernel's `engines.node`.
- **Browser**: Requires a Chromium-based browser (Chrome, Edge, etc.) for `--app=` window mode.

## Main App (`src/tauri`) Rust Dependencies

| Dependency | Purpose |
|---|---|
| `tauri` 2.x (`tray-icon` feature) | Desktop app framework: tray, window, event loop |
| `tauri-plugin-shell` 2.x | Child process management |
| `serde` / `serde_json` | JSON serialization |
| `semver` | Semantic version comparison |
| `open` | Fallback to open the default browser when `--app=` is unavailable |

Build dependency: `tauri-build`.

## Updater (`src/updater`) Rust Dependencies

The updater is a standalone lightweight Rust binary responsible for waiting for the main app to exit, replacing files, and restarting the app. See [../../src/updater/Cargo.toml](../../src/updater/Cargo.toml).

## Node Middleware (`src/shell`) and Scripts (`tools`)

Uses Node.js built-in modules only—zero third-party npm dependencies.

## Vendored Code

| Location | Source | License |
|---|---|---|
| `src/shell/vendor/command-manager.js` & `runtime/cli/` | Official DeepSeek Harness | MIT |
| `src/shell/vendor/session-log-repair/` | dsh-session-log-repair (jsoncode) | MIT |

See [../../THIRD_PARTY_NOTICES.en.md](../../THIRD_PARTY_NOTICES.en.md) for details.
