# Project Goals

> **Language / 语言**: [简体中文](GOALS.md) | English

1. **Portable**: App, kernel, and data live together inside the application directory (`data/`, `kernels/`) by default—copy the folder to another machine and keep working.
2. **Lightweight**: No bundled browser engine; renders windows using the Chromium-based browser already running on the system.
3. **Decoupled**: Never import kernel code, parse kernel config trees, or hardcode kernel versions—kernel upgrades never break the shell.
4. **Reliable**: Clear process lifecycle management and fallbacks across startup, restart, exit, and updates; never fails silently—errors are logged and surfaced in the UI.
5. **Maintainable**: Clean module boundaries, unit/integration tests, CI, and documentation.
6. **Easy to Install**: Available as an installer, portable zip, and npm wrapper.
