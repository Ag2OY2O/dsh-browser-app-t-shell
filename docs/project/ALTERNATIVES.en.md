# Comparison with Alternatives

> **Language / 语言**: [简体中文](ALTERNATIVES.md) | English

| Approach | Form Factor | Browser Engine | Data | Best For |
|---|---|---|---|---|
| Browser tab | Open manually | User's everyday browser | Kernel data dir (default `~/.dsh`) | Occasional use without installing an app |
| Electron desktop app | **Bundles Chromium** | Built-in copy (included in both binary size and RAM) | Separate directories | Acceptable higher memory footprint |
| Tauri + WebView2 | Embedded WebView2 control | **Not bundled** (shares system Edge runtime; tunable for memory, but separate process group) | Separate directories | Preference for Rust/Tauri with embedded UI |
| **This Project** | Standalone app + system browser `--app=` window | Not bundled; reuses user's daily browser process | Portable under app `data/` by default | Portability, low memory, easy machine transfer |

## Notes

- Every approach has valid use cases—this project is not the only right answer.
- **Electron** is the only mainstream desktop route that **inevitably bundles a browser engine** (carrying its own Chromium, plus another browser when running browser automation).
- **Tauri + WebView2** does not bundle an engine and can save memory when tuned; the difference is that its `msedgewebview2` process group is separate from your daily browser, convergence conditions are brittle (same runtime, same version, same User Data Folder, same environment config), and the runtime version drifts with system updates.
- This project uses `--app=` for a standalone window: zero new browser engine processes, directly reusing the browser already running. The trade-offs are dependence on the user's browser version/policies and no JS control over the page.
- See [../architecture/ARCHITECTURE.en.md](../architecture/ARCHITECTURE.en.md) for the detailed three-way comparison and WebView2 process model.
