# Data Files & Session Storage Pitfalls

> **Language / 语言**: [简体中文](data-and-sessions.md) | English

## Sessions Are Grouped by `cwd`

- The kernel groups sessions by their `cwd`; the session directory name is `projectKey(cwd)`, not the `sessionIds` list inside `workspace.json`.
- When moving a workspace path, you must also rename `sessions/<projectKey(oldPath)>`, otherwise sessions appear "lost"; the migration tool handles this automatically.

## Do Not Casually Rewrite `workspace.json`

- If an external tool rewrites `workspace.json` and omits fields, the workspace plugin's schema check fails and refuses to load, breaking workspace features.
- The app keeps it read-only; migration and repair tools back up first, update only required fields in-place, and support rollback.

## Archived Sessions

- Archiving does not move files—it simply records the session ID under `global.archivedSessionIds` in `storages/workspace.json`.
- Migrations must merge `archivedSessionIds` / `pinnedSessionIds`, or archive/pin flags will be lost.

## Session Logs

- Session logs are multi-frame zstd-concatenated JSONL files; the loader requires contiguous event `seq` numbers.
- Two concurrent writers cause `seq` collisions → load failures. The repair tool preserves the live chain, drops overlapping stale lines, and backs up automatically before repairing.

## Environment Variables and Data Roots

- Both `DSH_HOME` (data) and `DSH_AGENTS_HOME` (`AGENTS.md` + `skills`) are explicitly set by the sidecar when spawning the kernel to preserve portability.
- Relative paths resolve against the app directory, not the current working directory.
