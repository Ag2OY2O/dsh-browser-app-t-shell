# Development Guide

> **Language / 语言**: [简体中文](DEVELOPMENT.md) | English

See [CONTRIBUTING.en.md](../../CONTRIBUTING.en.md) in the repository root for contribution workflow and code conventions. This document covers environment and module-level details.

## Requirements

- Windows
- Stable Rust (`cargo`)
- Node.js (satisfying the kernel's `engines.node`; CI uses Node 24)

## Building and Running

```powershell
# Stop any running instance first (otherwise the exe is locked)
Stop-Process -Name dsh-local-shell -Force -ErrorAction SilentlyContinue

cd src/tauri
cargo build
.\target\debug\dsh-local-shell.exe              # System tray resident
.\target\debug\dsh-local-shell.exe --debugger   # Debug console
```

## Directory Map

| Path | Responsibility |
|---|---|
| `src/tauri/src/` | L1 Main App (Rust): tray, window, debug console, updates, etc. |
| `src/updater/src/` | Updater (standalone lightweight Rust binary) |
| `src/shell/` | L2 Middleware (Node): sidecar, kernel launch, health probes, locks |
| `src/shell/vendor/` | Third-party code (see [THIRD_PARTY_NOTICES.en.md](../../THIRD_PARTY_NOTICES.en.md)) |
| `tools/` | Development, release, and maintenance scripts |
| `npm/` | npm wrapper package |
| `.github/workflows/ci.yml` | CI workflow |

See [../architecture/ARCHITECTURE.en.md](../architecture/ARCHITECTURE.en.md) for detailed module responsibilities.

## Conventions Before Coding

- **Three Rules of Zero Coupling**: Never import the kernel, never parse the kernel's config tree, and never hardcode kernel versions.
- Log and surface failures in the UI—never swallow errors silently.
- Be extra careful around `workspace.json`: external writes that miss fields cause the workspace plugin to refuse loading.
