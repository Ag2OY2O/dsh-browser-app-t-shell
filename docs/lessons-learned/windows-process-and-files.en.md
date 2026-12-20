# Windows Processes & Files: Platform Constraint Notes

> **Language / 语言**: [简体中文](windows-process-and-files.md) | English

Real-world constraints encountered when building Windows desktop apps and process managers, along with how this project handles them.

## Running `.exe` Cannot Be Overwritten (File Lock)

- **Symptom**: Running `cargo build` or replacing the `.exe` while the app is running fails with "Access Denied"; updates cannot overwrite in place.
- **Cause**: Windows disallows overwriting or deleting a running `.exe` (though renaming is allowed).
- **Mitigation**: The updater (`update.exe`) waits for the old process to exit before replacing files and restarting the app; stop running instances before building.

## Job Objects and Process Lifecycle

- The main app assigns `KILL_ON_JOB_CLOSE` to child processes: exiting the main app terminates the sidecar and kernel together.
- Detaching a child process via `CREATE_BREAKAWAY_FROM_JOB` requires `BREAKAWAY_OK` on the parent Job; otherwise `CreateProcess` fails with `ERROR_ACCESS_DENIED`. The code implements a **fallback** to standard spawning when denied.

## Window & Process Identification

- Never kill a process solely because a port is occupied; only stop processes whose command line confirms they are the DSH kernel.
- Verify process identity by **process name**, never by PID alone (Windows reuses PIDs).

## Single-Instance Protection

- Single-instance enforcement uses a named Mutex; launching a second time brings the existing window to the foreground instead of spawning a duplicate.

Related implementations: `src/tauri/src/main.rs`, `src/tauri/src/selfupdate.rs`, `src/updater/src/main.rs`.
