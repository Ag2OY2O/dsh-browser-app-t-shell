# Compatibility

> **Language / 语言**: [简体中文](COMPATIBILITY.md) | English

## System

- **Operating System**: Windows (relies on native Win32 APIs for system tray, single-instance Mutex, Job Objects, etc.).
- **High DPI**: Not yet adapted; UI elements appear small on high-DPI scaled displays.
- **UI Language**: Currently Chinese only. Supporting other languages requires substantial layout and structural adjustments to the custom Win32 UI; as a solo developer, I do not have the bandwidth for multi-language UI localization until the project matures further.

## Runtime Environment

| Component | Requirement | Notes |
|---|---|---|
| Node.js | Satisfies the kernel's `package.json` `engines.node` | Checked and prompted by the installer and on startup |
| Browser | Chromium-based (Chrome / Edge / etc.) | Used for `--app=` window mode; Firefox does not support `--app=` |
| Port | Starts at default port, increments if occupied | Changing port alters the browser origin, invalidating login state |
| Install Location | User-writable directory (do not install to `C:\Program Files\`) | Data and kernels live inside the install directory |

## Known Limitations

See the "Known Limitations" section in the root [README.md](../../README.md) and [../architecture/ARCHITECTURE.en.md](../architecture/ARCHITECTURE.en.md).
