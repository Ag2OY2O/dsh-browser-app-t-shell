# Contributing Guide

> **Language / 语言**: [简体中文](CONTRIBUTING.md) | English

Thank you for helping improve DSH Browser App Shell. The codebase is compact, has minimal dependencies, and is easy to get started with.

## What This Project Is

A **portable Windows desktop app for DSH**: it renders the UI using the system Chromium browser's `--app=` mode without embedding WebView2, saving significant memory compared to embedded-engine approaches. All data lives inside the app directory, so copying the folder moves everything to another machine.

The architecture has three layers—please respect layer boundaries when making changes:

| Layer | Location | Responsibilities | Prohibited |
|---|---|---|---|
| L1 Main App | `src/tauri/` (Rust) | Tray, window, process lifecycle, debug console | Importing kernel code, writing kernel data |
| L2 Middleware | `src/shell/` (Node) | Kernel discovery, launch, health probes, locks | Writing UI code |
| L3 Kernel | `kernels/<ver>/` | All DSH functionality | Modifying the kernel in this project |

**Three Rules of Zero Coupling**: Never import the kernel, never parse the kernel's config tree, and never hardcode kernel version numbers.

## Quick Start (Development)

Requires **Node.js 24+** and **stable Rust**, plus Tauri build prerequisites on Windows.

```powershell
# 1. Stop any running instance first, otherwise the exe is locked and cargo build fails with "Access Denied"
Stop-Process -Name dsh-local-shell -Force -ErrorAction SilentlyContinue

# 2. Build
cd src/tauri
cargo build

# 3. Run
.\target\debug\dsh-local-shell.exe            # System tray resident
.\target\debug\dsh-local-shell.exe --debugger # Debug console (4 tabs)
```

By default the kernel is discovered from `kernels/`; you can also override it via environment variables (see "Configuration" in [README.md](README.md)).

## Testing

```powershell
cd src/tauri; cargo test                              # Rust: unit + integration
cd ..\..; node --test src/shell/__tests__/*.test.js   # Node: orchestration logic
```

Please add tests when modifying core logic. CI runs these checks automatically (see `.github/workflows/ci.yml`).

## Code Style

- **Comment *why*, not *what***. Especially for workarounds and edge cases—document the symptom and root cause.
- Rust naming-style warnings on original Win32 API names (e.g., `SetWindowTextW`) **do not need to be forced into snake_case**—renaming them makes cross-referencing Win32 docs harder.
- Keep user-facing copy clear and plain; avoid internal jargon.
- Ensure `cargo build` and both test suites pass before committing.

## Commits and Pull Requests

- Keep each commit focused on a single concern, and explain **what changed and why** in the commit message.
- Do not commit contents of `data/`, `kernels/`, `runtime/`, `dist/`, or `_bak/` (all listed in `.gitignore`).
- In PR descriptions, include: motivation, approach, and verification (commands run and observed results).

## Reporting Issues

Please include as much of the following as possible:

1. Symptoms (screenshots or exact error messages).
2. Environment (Windows version, Node version, kernel version).
3. Steps to reproduce.
4. Relevant logs: `runtime/debugger.log` and `runtime/health.log`.

## Security

If you discover a security vulnerability, **do not** open a public Issue. Follow the private reporting process in [SECURITY.en.md](SECURITY.en.md).

## How We View Contributions

- **Issues and PRs are always welcome.** Bug reports, documentation improvements, typo fixes, and small features are all valuable.
- **Every contribution gets attention.** Maintainers review, reply to, and follow up on reasonable Issues/PRs as time permits.
- **Long-term commitment**: We aim to make this project steadily more reliable and useful through community collaboration.
- There is no need to pad contributions—spotting an issue, explaining it clearly, or fixing one small detail is already a great help.

## License

By submitting code, you agree to distribute your contributions under the [MIT](LICENSE) License.
