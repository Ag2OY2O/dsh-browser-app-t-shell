# Third-Party Notices and Attributions

> **Language / 语言**: [简体中文](THIRD_PARTY_NOTICES.md) | English

This project is released under the [MIT](LICENSE) License. Below are the third-party components distributed with this repository and their respective licenses.

## 1. Official DSH CLI Management Scripts

| Field | Details |
|---|---|
| Files | `src/shell/vendor/command-manager.js`, `src/shell/vendor/runtime/cli/` |
| Source | Identically named scripts from the official DeepSeek Harness (`@deepseek-ai/dsh`) distribution |
| Copyright | DeepSeek Harness project and contributors |
| License | MIT |
| Modifications | Added `DSH_MANAGED_ROOT` environment variable support so directory resolution does not rely on the script's own path (required for portable layout) |

## 2. Session Log Repair Engine

| Field | Details |
|---|---|
| Files | `src/shell/vendor/session-log-repair/` |
| Source | [dsh-session-log-repair](https://github.com/jsoncode/dsh-session-log-repair) v0.2.0 by jsoncode |
| Copyright | Copyright (c) jsoncode |
| License | MIT |
| Modifications | Updated a single `import` path due to vendored directory depth; repair logic is untouched |

## 3. Rust Dependencies

See `src/tauri/Cargo.lock` and `src/updater/Cargo.lock`. Primary dependencies:

| Dependency | Purpose | License |
|---|---|---|
| `tauri` 2.x | Window, tray, single-instance | MIT / Apache-2.0 |
| `tauri-plugin-shell` 2.x | Child process management | MIT / Apache-2.0 |
| `serde` / `serde_json` | Serialization | MIT / Apache-2.0 |
| `semver` | Version comparison | MIT / Apache-2.0 |
| `open` | Fallback to open default browser | MIT |

## 4. Icons

Application icons under `src/tauri/icons/` were created for this project and are distributed under MIT along with the repository.

## Using the DSH Kernel

This application **does not bundle** the DSH kernel; users place it under `kernels/` or specify it via environment variables. The kernel's own license is governed by its publisher (`@deepseek-ai/dsh` is MIT).
