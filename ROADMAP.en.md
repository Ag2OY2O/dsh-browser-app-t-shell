# Roadmap

> **Language / 语言**: [简体中文](ROADMAP.md) | English

This document lists **real plans only**, clearly separating confirmed directions from exploratory ideas. No fixed delivery dates are promised.

## Versioning

- Follows Semantic Versioning; see [CHANGELOG.en.md](CHANGELOG.en.md) for released versions.

## Confirmed

- **Stability**: Continue hardening edge cases across session log repair, workspace path checks, kernel updates, and self-updates.
- **Documentation**: Keep architecture, FAQ, and troubleshooting documentation complete and in sync with the codebase.
- **Testing**: Expand Rust and Node unit/integration tests covering startup, locking, and update critical paths.

## In Progress / Near-Term

- High-DPI adaptation (UI elements currently appear small under high-DPI scaling).
- Polish debug console UI details (information density and readability on the Actions and Status tabs).

## Exploring (No Commitment Yet)

- Additional automated checks in portable mode (such as more thorough startup self-checks).
- Non-Windows platform support is **exploratory only**; the project currently explicitly targets Windows only.

## Explicit Non-Goals

- Do not embed WebView2 or Electron engines (the core design is rendering via the system browser's `--app=` mode).
- Do not turn the window into a general-purpose browser with an address bar or tab bar.
- Do not modify or parse the DSH kernel's internal configuration tree (zero coupling).
- Do not silently modify system environment variables (changing PATH requires explicit user confirmation).

## How to Get Involved

Feel free to propose ideas, report bugs via Issues, or open a PR—see [CONTRIBUTING.en.md](CONTRIBUTING.en.md).
