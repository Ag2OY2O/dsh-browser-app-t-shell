# Shared Browser Profile & Privacy Boundaries

> **Language / 语言**: [简体中文](browser-profile-and-privacy.md) | English

## Shared Profile Privacy Surface

- By default, the `--app=` window runs inside your everyday browser profile; page data (including login state and tokens) is stored in that profile's `localStorage`.
- Browser extensions installed in the same profile can read it.

## Mitigation

- Point `DSH_SHELL_BROWSER` to a dedicated browser copy so DSH has its own isolated extensions, login state, and data environment.

## Port Fallback and Login State

- The kernel starts on its default port and increments if occupied. Changing the port changes the page's origin.
- Consequence: DSH login state stored per-origin in the browser becomes invalid, requiring you to log in again.

## WebView2 Process Model (Why `--app=`)

- WebView2 maintains its own process group (browser process + renderer processes + GPU/audio helpers) and does not reuse your everyday browser's running process.
- See "Three-Way Comparison" and "WebView2 Process Model and Convergence Conditions" in [../architecture/ARCHITECTURE.en.md](../architecture/ARCHITECTURE.en.md).
