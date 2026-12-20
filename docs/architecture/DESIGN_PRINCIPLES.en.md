# Design Principles

> **Language / 语言**: [简体中文](DESIGN_PRINCIPLES.md) | English

This page expands on the principles listed in Section 5 of [ARCHITECTURE.en.md](ARCHITECTURE.en.md) and explains why they were chosen.

## 1. Portable-First

- All user data defaults to `data/` inside the app directory (`DSH_HOME`); shared `AGENTS.md` and skills live in `data/agents/` (`DSH_AGENTS_HOME`).
- Relative paths always resolve against the **app directory**, never the current working directory—when launched from the Desktop or Start Menu, `cwd` is often `C:\Windows\System32`, causing `cwd`-relative paths to point to the wrong location.
- Users can override these via `DSH_LOCAL_SHELL_DATA_ROOT` and `DSH_LOCAL_SHELL_AGENTS_HOME` to use non-portable paths.

## 2. Never Fail Silently

- Critical failures must be logged (`runtime/debugger.log`, `runtime/health.log`) and surfaced in the UI.
- Never swallow errors with `let _ = ...` and pretend success; startup, update, and recovery failures must provide actionable information.

## 3. Never Alter the User's Environment Unasked

- Launching the app does not set system environment variables or modify PATH.
- The only feature that modifies user PATH is "Manage `dsh` Command → Install", which requires explicit user clicks and confirmation. If a registered path becomes stale, the app only prompts rather than removing it automatically.

## 4. Never Kill Processes That Aren't Ours

- Never kill an external process simply because a port is occupied; only stop processes whose command line confirms they are the DSH kernel.
- Only focus or close windows confirmed to be opened by this app (via recorded handle or matching browser `--app=` command line).
- Never touch unrelated `node` processes.

## 5. Never Hardcode Kernel Versions

- The kernel directory is determined by discovery logic (environment variable → app `kernels/` directory → auto-discovery).
- Node.js version checks read `engines.node` from the selected kernel's `package.json` rather than hardcoding version numbers.

## 6. Single Source of Truth, Minimal Disk Writes

- Writing `workspace.json` externally can easily drop fields and cause the workspace plugin to refuse loading, so the app treats it as **read-only**. Any user-confirmed mutation (such as migration or session repair) must back up first and remain rollback-capable.
- Exit, restart, and update flows follow explicit process lifecycle and Job Object constraints—never assume restarting the app preserves the kernel.

See [ARCHITECTURE.en.md](ARCHITECTURE.en.md) and [../lessons-learned/README.en.md](../lessons-learned/README.en.md) for more.
