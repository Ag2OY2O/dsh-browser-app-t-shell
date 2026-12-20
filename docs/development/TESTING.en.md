# Testing

> **Language / 语言**: [简体中文](TESTING.md) | English

## Running Tests

```powershell
# Rust: unit + integration
cd src/tauri
cargo test

# Node: orchestration unit tests
node --test src/shell/__tests__/*.test.js
```

## Coverage

| Suite | Location | Scope |
|---|---|---|
| Rust unit + integration | `#[cfg(test)]` in `src/tauri/src/*.rs`, `src/tauri/tests/` | Project path encoding, version comparison, concurrent locks, etc. |
| Node unit | `src/shell/__tests__/kernel-runner.test.js` | Port selection, health probing, state file reading, etc. |

CI (`.github/workflows/ci.yml`) runs builds, Rust tests, Node script syntax checks, and Node unit tests.
