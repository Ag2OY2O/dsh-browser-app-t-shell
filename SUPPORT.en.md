# Support

> **Language / 语言**: [简体中文](SUPPORT.md) | English

## Check the Documentation First

Most common questions are already covered in [README.md](README.md):

| I want to know… | Where to look |
|---|---|
| How to install or use the portable zip | README "Quick Start" |
| Where data (sessions / plugins / credentials) is stored | README "Where Data Lives" |
| Where global `AGENTS.md` goes and where skills load from | README "Where to Put `AGENTS.md`" & "Where Skills Are Loaded From" |
| How to install DSH plugins | README "Plugins" |
| Available optional environment variables | README "Configuration" |
| How to update | README "Updating" |
| How to build from source | README "Building from Source" |

## How to Ask for Help

Please open a question in [Issues](https://github.com/Ag2OY2O/dsh-browser-app-t-shell/issues) and include:

1. **Symptoms**: Screenshots or exact error text.
2. **Environment**: Windows version, Node.js version (`node -v`), and kernel version (folder name under `kernels/`).
3. **Steps to reproduce**.
4. **Logs**: `runtime/debugger.log` and `runtime/health.log` (redact tokens before sharing).

## Self-Troubleshooting Checklist

- **Window won't open**: Verify a Chromium-based browser (Chrome / Edge / Tabbit, etc.) is installed.
- **Kernel fails to start**: Open the debug console and check sidecar output on the Logs tab; common causes are an outdated Node.js version or a missing kernel directory.
- **Sessions show as "Ungrouped"**: Most likely the workspace path changed—check whether the path is still valid on the Workspaces tab of the debug console.
- **"Failed to load history"**: In the debug console, go to Actions → "Repair Session Logs…" to scan and repair corrupted session logs (backs up automatically before repair).

## Security Issues

**Do not** open a public Issue. Follow the private reporting process in [SECURITY.en.md](SECURITY.en.md).

## What This Project Does Not Provide

- Does not bundle or distribute the DSH kernel itself (users place it manually or let the app download it on demand).
- Does not provide kernel-internal customization or plugin development support (those belong to the upstream DSH project).
- Does not guarantee response SLAs—this is a solo-maintained project handled on a best-effort basis.
