# Release Process

> **Language / 语言**: [简体中文](RELEASE_PROCESS.md) | English

Release steps based on the current repository scripts (see inline comments in each script for full options).

## 1. Bump Version

The single source of truth for the version is `[package] version` in `src/tauri/Cargo.toml`; all other locations are synced by script:

```bash
node tools/bump-version.js <version>     # e.g., x.y.z or x.y.z-rcN
```

Synced files: `src/tauri/Cargo.toml`, `src/updater/Cargo.toml`, `npm/package.json` (including `dshShell.releaseTag`), `manifest.json` (if present), and the Unreleased section of `CHANGELOG.md`. `tauri.conf.json` intentionally omits `version` (Tauri 2 reads it from `Cargo.toml`).

## 2. Build

```bash
cd src/tauri && cargo build --release        # Main app
cd ../updater && cargo build --release       # Updater
```

## 3. Package

```bash
node tools/package-release.js --tag v<version>
```

Generates `dist/dsh-shell-<version>.zip` and installer artifacts; check script flags before releasing.

## 4. Publish to GitHub Releases

Upload the release assets as prompted by the script output, along with `SHA256SUMS` for download verification.

## 5. npm (Optional)

```bash
node tools/publish-npm.js --tag v<version> --dry    # Dry run first
node tools/publish-npm.js --tag v<version>          # Publish
```

Only publish the npm wrapper for versions already confirmed on GitHub Releases; `dshShell.releaseTag` in `npm/package.json` pins to that release.
