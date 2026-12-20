# Non-Goals

> **Language / 语言**: [简体中文](NON_GOALS.md) | English

The following are explicitly **out of scope** for this project:

- **Not modifying the DSH kernel**: No bundled kernel source, no parsing/modifying the kernel config tree, and no altering kernel behavior.
- **Not replacing a web browser**: Not building a general-purpose browser with an address bar, tab bar, or extension manager.
- **Not a DSH plugin**: This is a standalone desktop application that does not hook into the DSH plugin system.
- **Not cross-platform**: Currently Windows-only (relies on Win32 system tray, single-instance Mutex, Job Objects, and other native APIs).
- **Not providing kernel content or model services**: The DSH kernel and model services are provided by the user or downloaded on demand.
- **Not managing system environment variables**: Never modifies PATH or system variables except via the user-confirmed "Manage `dsh` Command" action.
- **Not promising enterprise SLAs or indefinite maintenance**: This is a community-supported open-source project.
