# Security Policy

> **Language / 语言**: [简体中文](SECURITY.md) | English

## Reporting a Vulnerability

If you discover an issue that could lead to data exposure, arbitrary code execution, privilege escalation, or other security impacts, **please do not open a public Issue**.

Instead, contact the maintainer privately using either method:

- GitHub [Private vulnerability reporting](https://github.com/Ag2OY2O/dsh-browser-app-t-shell/security/advisories/new)
- Or open an Issue stating only "Security issue—please provide a private contact channel" without posting any details.

Please include as much of the following as possible: impact scope, reproduction steps, your environment, and any suggested fix.

## What This Project Does and Does Not Do

**Does**:

- Binds the kernel port strictly to `127.0.0.1`, never exposing it to external networks.
- Rotates the kernel token on every launch and reads the URL from the state file rather than manual user input.
- Spawns all child processes with `CREATE_NO_WINDOW` to avoid flashing console windows.
- Publishes `SHA256SUMS` for post-download verification.

**Does Not**:

- Collect or upload any user data or telemetry.
- Modify system environment variables on your behalf (except "Manage `dsh` Command", which requires explicit click and confirmation).
- Read user files unrelated to DSH.
- Automatically delete user data (all cleanup actions require user confirmation).

## Local Data and Credentials

- All data lives under `data/` in the app directory (default portable mode).
- Credentials are managed solely by the DSH kernel; this project does not parse, copy, or upload them.
- Logs under `runtime/` may contain the kernel URL (including its token)—redact sensitive tokens before sharing logs.

## Known Security Boundaries

- This project is **not** a sandbox isolation solution: the kernel runs with the current user's privileges and can access anything that user can access.
- Opening the UI in the system browser means that browser's own extensions, accounts, and sync policies apply.
- When storing the portable build on removable media, keep in mind that `data/` may contain your session contents.

## Supported Versions

Security reports are handled for the latest stable release only. Pre-release (`-rc`) builds may contain known issues, which are documented in [CHANGELOG.en.md](CHANGELOG.en.md).
